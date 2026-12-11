//! The home definition (`areas.yaml`, `automations.yaml`, `scenes.yaml` in `home.dir`):
//! loaded on startup, hot-reloaded on change, editable through the API.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use chrono::NaiveTime;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt as _;
use tokio::sync::{Mutex, RwLock};
use tracing::{info, warn};
use uuid::Uuid;

use crate::CancellationToken;
use crate::bus::EventBus;
use crate::model::{Area, AutomationDef, ConditionDef, HomemanagerEvent, SceneDef, TriggerDef};

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AreasFile {
    #[serde(default)]
    pub areas: Vec<Area>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomationsFile {
    #[serde(default)]
    pub automations: Vec<AutomationDef>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScenesFile {
    #[serde(default)]
    pub scenes: Vec<SceneDef>,
}

/// JSON Schema of the home files (`homemanager home-schema`): one schema for all three, each file
/// uses one of the top-level keys.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct HomeSchema {
    pub areas: Vec<Area>,
    pub automations: Vec<AutomationDef>,
    pub scenes: Vec<SceneDef>,
}

#[derive(Debug, Clone)]
pub struct HomeBundle {
    pub areas: Vec<Area>,
    pub automations: Vec<AutomationDef>,
    pub scenes: Vec<SceneDef>,
}

/// The three files with the document a missing file starts as.
const FILES: [(&str, &str); 3] = [
    ("areas.yaml", "areas: []\n"),
    ("automations.yaml", "automations: []\n"),
    ("scenes.yaml", "scenes: []\n"),
];

fn read_doc<T: serde::de::DeserializeOwned + Default>(dir: &Path, name: &str) -> Result<T> {
    let path = dir.join(name);
    match std::fs::read_to_string(&path) {
        Ok(raw) => serde_yaml_ng::from_str(&raw).with_context(|| format!("parsing {name}")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(err).with_context(|| format!("reading {}", path.display())),
    }
}

pub struct HomeStore {
    dir: PathBuf,
    bundle: RwLock<HomeBundle>,
    write_lock: Mutex<()>,
}

impl HomeStore {
    /// Loads the home files, creating `dir` and empty files on first start.
    pub fn load_from_dir(dir: impl AsRef<Path>) -> Result<Arc<Self>> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        for (name, empty) in FILES {
            let path = dir.join(name);
            if !path.exists() {
                std::fs::write(&path, empty)
                    .with_context(|| format!("creating {}", path.display()))?;
                info!(file = %path.display(), "created empty home file");
            }
        }
        let bundle = Self::read_bundle(&dir)?;
        Ok(Arc::new(Self {
            dir,
            bundle: RwLock::new(bundle),
            write_lock: Mutex::new(()),
        }))
    }

    /// Reads and parses the home files; a missing file counts as empty.
    pub fn read_bundle(dir: &Path) -> Result<HomeBundle> {
        let areas_file: AreasFile = read_doc(dir, "areas.yaml")?;
        let auto_file: AutomationsFile = read_doc(dir, "automations.yaml")?;
        let scenes_file: ScenesFile = read_doc(dir, "scenes.yaml")?;

        Ok(HomeBundle {
            areas: areas_file.areas,
            automations: auto_file.automations,
            scenes: scenes_file.scenes,
        })
    }

    pub async fn snapshot(&self) -> HomeBundle {
        self.bundle.read().await.clone()
    }

    pub fn config_dir(&self) -> &Path {
        &self.dir
    }

    pub fn resolve_file(&self, name: &str) -> Result<PathBuf> {
        let filename = match name {
            "areas" | "areas.yaml" => "areas.yaml",
            "automations" | "automations.yaml" => "automations.yaml",
            "scenes" | "scenes.yaml" => "scenes.yaml",
            _ => bail!("unknown config file: {name}"),
        };
        Ok(self.dir.join(filename))
    }

    pub async fn read_raw_yaml(&self, name: &str) -> Result<String> {
        let path = self.resolve_file(name)?;
        let content = tokio::fs::read_to_string(&path).await?;
        Ok(content)
    }

    pub fn validate_areas(areas: &[Area]) -> Result<()> {
        let mut seen = HashSet::new();
        for area in areas {
            if area.id.trim().is_empty() {
                bail!("area id must not be empty");
            }
            if area.name.trim().is_empty() {
                bail!("area '{}' name must not be empty", area.id);
            }
            if !seen.insert(area.id.as_str()) {
                bail!("duplicate area id '{}'", area.id);
            }
        }
        Ok(())
    }

    pub fn validate_automations(automations: &[AutomationDef]) -> Result<()> {
        let mut seen = HashSet::new();
        for auto in automations {
            if auto.id.trim().is_empty() {
                bail!("automation id must not be empty");
            }
            if auto.name.trim().is_empty() {
                bail!("automation '{}' name must not be empty", auto.id);
            }
            if !seen.insert(auto.id.as_str()) {
                bail!("duplicate automation id '{}'", auto.id);
            }
            if auto.actions.is_empty() {
                bail!("automation '{}' must define at least one action", auto.id);
            }
            for trig in &auto.triggers {
                match trig {
                    TriggerDef::Time { at } => {
                        NaiveTime::parse_from_str(at.trim(), "%H:%M").with_context(|| {
                            format!(
                                "automation '{}': invalid trigger time '{at}' (expected HH:MM)",
                                auto.id
                            )
                        })?;
                    }
                    TriggerDef::NumericState {
                        entity_id,
                        above,
                        below,
                    } => {
                        if entity_id.trim().is_empty() {
                            bail!("automation '{}': numeric_state entity_id required", auto.id);
                        }
                        if let (Some(a), Some(b)) = (above, below)
                            && a >= b
                        {
                            bail!(
                                "automation '{}': trigger above ({a}) must be < below ({b})",
                                auto.id
                            );
                        }
                    }
                    TriggerDef::State { entity_id, .. } if entity_id.trim().is_empty() => {
                        bail!("automation '{}': state trigger entity_id required", auto.id);
                    }
                    TriggerDef::Event { event_type, .. } if event_type.trim().is_empty() => {
                        bail!("automation '{}': event_type required", auto.id);
                    }
                    _ => {}
                }
            }
            for cond in &auto.conditions {
                match cond {
                    ConditionDef::TimeRange { after, before } => {
                        NaiveTime::parse_from_str(after.trim(), "%H:%M").with_context(|| {
                            format!("automation '{}': invalid after time '{after}'", auto.id)
                        })?;
                        NaiveTime::parse_from_str(before.trim(), "%H:%M").with_context(|| {
                            format!("automation '{}': invalid before time '{before}'", auto.id)
                        })?;
                    }
                    ConditionDef::NumericState { above, below, .. } => {
                        if let (Some(a), Some(b)) = (above, below)
                            && a >= b
                        {
                            bail!(
                                "automation '{}': condition above ({a}) must be < below ({b})",
                                auto.id
                            );
                        }
                    }
                    ConditionDef::State { .. } => {}
                }
            }
        }
        Ok(())
    }

    pub fn validate_scenes(scenes: &[SceneDef]) -> Result<()> {
        let mut seen = HashSet::new();
        for scene in scenes {
            if scene.id.trim().is_empty() {
                bail!("scene id must not be empty");
            }
            if scene.name.trim().is_empty() {
                bail!("scene '{}' name must not be empty", scene.id);
            }
            if !seen.insert(scene.id.as_str()) {
                bail!("duplicate scene id '{}'", scene.id);
            }
            for t in &scene.entities {
                if t.entity_id.trim().is_empty() || t.action.trim().is_empty() {
                    bail!(
                        "scene '{}': target entity_id and action are required",
                        scene.id
                    );
                }
            }
        }
        Ok(())
    }

    pub fn validate_yaml(name: &str, raw: &str) -> Result<()> {
        match name {
            "areas" | "areas.yaml" => {
                let parsed: AreasFile =
                    serde_yaml_ng::from_str(raw).context("invalid areas.yaml")?;
                Self::validate_areas(&parsed.areas)?;
            }
            "automations" | "automations.yaml" => {
                let parsed: AutomationsFile =
                    serde_yaml_ng::from_str(raw).context("invalid automations.yaml")?;
                Self::validate_automations(&parsed.automations)?;
            }
            "scenes" | "scenes.yaml" => {
                let parsed: ScenesFile =
                    serde_yaml_ng::from_str(raw).context("invalid scenes.yaml")?;
                Self::validate_scenes(&parsed.scenes)?;
            }
            _ => bail!("unknown config file: {name}"),
        }
        Ok(())
    }

    async fn write_raw_yaml_unlocked(&self, name: &str, raw: &str) -> Result<HomeBundle> {
        Self::validate_yaml(name, raw)?;
        let path = self.resolve_file(name)?;
        let filename = path.file_name().map_or_else(
            || "home.yaml".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let tmp_path = path.with_file_name(format!(".{filename}.{}.tmp", Uuid::new_v4().simple()));
        let write_res = async {
            let mut f = tokio::fs::File::create(&tmp_path).await?;
            f.write_all(raw.as_bytes()).await?;
            f.sync_all().await?;
            drop(f);
            tokio::fs::rename(&tmp_path, &path).await?;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(err) = write_res {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(err);
        }
        self.reload().await
    }

    pub async fn write_raw_yaml(&self, name: &str, raw: &str) -> Result<HomeBundle> {
        let _guard = self.write_lock.lock().await;
        self.write_raw_yaml_unlocked(name, raw).await
    }

    pub async fn write_automations(&self, automations: &[AutomationDef]) -> Result<HomeBundle> {
        Self::validate_automations(automations)?;
        let doc = AutomationsFile {
            automations: automations.to_vec(),
        };
        let raw = serde_yaml_ng::to_string(&doc)?;
        self.write_raw_yaml("automations", &raw).await
    }

    pub async fn write_scenes(&self, scenes: &[SceneDef]) -> Result<HomeBundle> {
        Self::validate_scenes(scenes)?;
        let doc = ScenesFile {
            scenes: scenes.to_vec(),
        };
        let raw = serde_yaml_ng::to_string(&doc)?;
        self.write_raw_yaml("scenes", &raw).await
    }

    pub async fn write_areas(&self, areas: &[Area]) -> Result<HomeBundle> {
        Self::validate_areas(areas)?;
        let doc = AreasFile {
            areas: areas.to_vec(),
        };
        let raw = serde_yaml_ng::to_string(&doc)?;
        self.write_raw_yaml("areas", &raw).await
    }

    pub async fn mutate_areas<F, T>(&self, f: F) -> Result<(HomeBundle, T)>
    where
        F: FnOnce(&mut Vec<Area>) -> Result<T>,
    {
        let _guard = self.write_lock.lock().await;
        let mut bundle = Self::read_bundle(&self.dir)?;
        let out = f(&mut bundle.areas)?;
        Self::validate_areas(&bundle.areas)?;
        let raw = serde_yaml_ng::to_string(&AreasFile {
            areas: bundle.areas,
        })?;
        let next = self.write_raw_yaml_unlocked("areas", &raw).await?;
        Ok((next, out))
    }

    pub async fn mutate_automations<F, T>(&self, f: F) -> Result<(HomeBundle, T)>
    where
        F: FnOnce(&mut Vec<AutomationDef>) -> Result<T>,
    {
        let _guard = self.write_lock.lock().await;
        let mut bundle = Self::read_bundle(&self.dir)?;
        let out = f(&mut bundle.automations)?;
        Self::validate_automations(&bundle.automations)?;
        let raw = serde_yaml_ng::to_string(&AutomationsFile {
            automations: bundle.automations,
        })?;
        let next = self.write_raw_yaml_unlocked("automations", &raw).await?;
        Ok((next, out))
    }

    pub async fn mutate_scenes<F, T>(&self, f: F) -> Result<(HomeBundle, T)>
    where
        F: FnOnce(&mut Vec<SceneDef>) -> Result<T>,
    {
        let _guard = self.write_lock.lock().await;
        let mut bundle = Self::read_bundle(&self.dir)?;
        let out = f(&mut bundle.scenes)?;
        Self::validate_scenes(&bundle.scenes)?;
        let raw = serde_yaml_ng::to_string(&ScenesFile {
            scenes: bundle.scenes,
        })?;
        let next = self.write_raw_yaml_unlocked("scenes", &raw).await?;
        Ok((next, out))
    }

    pub async fn reload(&self) -> Result<HomeBundle> {
        let next = Self::read_bundle(&self.dir)?;
        *self.bundle.write().await = next.clone();
        Ok(next)
    }

    pub fn spawn_watcher(
        self: &Arc<Self>,
        bus: EventBus,
        shutdown: CancellationToken,
        on_reload: Arc<dyn Fn(HomeBundle) + Send + Sync>,
    ) -> Result<()> {
        let dir = self.dir.clone();
        let store = Arc::clone(self);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                if let Ok(event) = res
                    && matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
                {
                    for p in event.paths {
                        if let Some(ext) = p.extension().and_then(|s| s.to_str())
                            && ext == "yaml"
                            && let Some(name) = p.file_name().and_then(|s| s.to_str())
                        {
                            let _ = tx.send(name.to_string());
                        }
                    }
                }
            })?;

        watcher.watch(&dir, RecursiveMode::NonRecursive)?;

        tokio::spawn(async move {
            let _keep_watcher = watcher;
            loop {
                let maybe_file = tokio::select! {
                    () = shutdown.cancelled() => break,
                    f = rx.recv() => f,
                };
                let Some(file) = maybe_file else {
                    break;
                };
                tokio::select! {
                    () = shutdown.cancelled() => break,
                    () = tokio::time::sleep(std::time::Duration::from_millis(120)) => {}
                }
                while rx.try_recv().is_ok() {}
                match store.reload().await {
                    Ok(bundle) => {
                        info!(file = %file, "hot-reloaded YAML config");
                        on_reload(bundle);
                        bus.publish(HomemanagerEvent::ConfigReloaded { file });
                    }
                    Err(err) => {
                        warn!(file = %file, error = %err, "failed to reload YAML config");
                    }
                }
            }
        });

        Ok(())
    }
}
