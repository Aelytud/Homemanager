use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use async_trait::async_trait;
use chrono::{NaiveTime, Utc};
use serde_json::json;
use tokio::sync::RwLock;
use tracing::warn;
use uuid::Uuid;

use crate::model::{
    ActionDef, AutomationDef, AutomationRun, ConditionDef, Entity, EntityCommand, HomemanagerEvent,
    TriggerDef,
};
use crate::registry::StateRegistry;

#[async_trait]
pub trait CommandExecutor: Send + Sync {
    async fn execute_command(&self, cmd: EntityCommand) -> Result<Entity>;
}

pub type RunHook = Arc<dyn Fn(AutomationRun) + Send + Sync>;

pub struct AutomationEngine {
    registry: Arc<StateRegistry>,
    executor: Arc<dyn CommandExecutor>,
    on_run: RwLock<Option<RunHook>>,
}

impl AutomationEngine {
    pub fn new(registry: Arc<StateRegistry>, executor: Arc<dyn CommandExecutor>) -> Arc<Self> {
        Arc::new(Self {
            registry,
            executor,
            on_run: RwLock::new(None),
        })
    }

    pub async fn set_run_hook(&self, hook: RunHook) {
        *self.on_run.write().await = Some(hook);
    }

    pub fn spawn(self: &Arc<Self>) {
        let engine = Arc::clone(self);
        let mut rx = engine.registry.bus().subscribe();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(event) => {
                        if let Err(err) = engine.handle_event(&event).await {
                            warn!(error = %err, "automation evaluation error");
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                        warn!(skipped = n, "automation engine lagged on event bus");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    pub async fn handle_event(&self, event: &HomemanagerEvent) -> Result<()> {
        let automations = self.registry.list_automations().await;
        for auto in automations {
            if !auto.enabled {
                continue;
            }
            if let Some(source) = self.matches_any_trigger(&auto, event)
                && self.check_conditions(&auto.conditions).await
            {
                self.execute_automation(&auto, &source).await?;
            }
        }
        Ok(())
    }

    pub async fn trigger_by_id(&self, id: &str, source: &str) -> Result<AutomationRun> {
        let automations = self.registry.list_automations().await;
        let auto = automations
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| anyhow::anyhow!("automation not found: {id}"))?;
        self.execute_automation(&auto, source).await
    }

    pub async fn activate_scene(&self, scene_id: &str) -> Result<()> {
        let scene = self
            .registry
            .get_scene(scene_id)
            .await
            .ok_or_else(|| anyhow::anyhow!("scene not found: {scene_id}"))?;

        self.registry
            .append_log(
                "info",
                "scenes",
                format!("Activating scene '{}'", scene.name),
            )
            .await;

        for target in &scene.entities {
            let cmd = EntityCommand {
                entity_id: target.entity_id.clone(),
                action: target.action.clone(),
                params: target.params.clone(),
            };
            if let Err(err) = self.executor.execute_command(cmd).await {
                warn!(scene = %scene.id, entity = %target.entity_id, error = %err, "scene target failed");
            }
        }

        self.registry
            .bus()
            .publish(HomemanagerEvent::SceneActivated {
                scene_id: scene.id,
                scene_name: scene.name,
            });
        Ok(())
    }

    fn matches_any_trigger(
        &self,
        auto: &AutomationDef,
        event: &HomemanagerEvent,
    ) -> Option<String> {
        for trigger in &auto.triggers {
            match (trigger, event) {
                (
                    TriggerDef::State {
                        entity_id,
                        from,
                        to,
                    },
                    HomemanagerEvent::StateChanged {
                        entity,
                        previous_state,
                    },
                ) => {
                    if entity.id == *entity_id
                        && entity.state == *to
                        && previous_state.as_deref() != Some(entity.state.as_str())
                        && from
                            .as_ref()
                            .is_none_or(|f| previous_state.as_deref() == Some(f.as_str()))
                    {
                        return Some(format!("state:{entity_id}={to}"));
                    }
                }
                (
                    TriggerDef::NumericState {
                        entity_id,
                        above,
                        below,
                    },
                    HomemanagerEvent::StateChanged { entity, .. },
                ) => {
                    if entity.id == *entity_id
                        && let Some(val) = entity.numeric_value
                    {
                        let above_ok = above.is_none_or(|a| val > a);
                        let below_ok = below.is_none_or(|b| val < b);
                        if (above.is_some() || below.is_some()) && above_ok && below_ok {
                            return Some(format!("numeric:{entity_id}={val}"));
                        }
                    }
                }
                (
                    TriggerDef::Event {
                        event_type,
                        match_fields,
                    },
                    HomemanagerEvent::SceneActivated { scene_id, .. },
                ) if event_type == "scene_activated" => {
                    let expected = match_fields.get("scene_id").and_then(|v| v.as_str());
                    if expected.is_none_or(|s| s == scene_id) {
                        return Some(format!("event:scene_activated:{scene_id}"));
                    }
                }
                _ => {}
            }
        }
        None
    }

    async fn check_conditions(&self, conditions: &[ConditionDef]) -> bool {
        for cond in conditions {
            match cond {
                ConditionDef::State { entity_id, is } => {
                    let Some(entity) = self.registry.get_entity(entity_id).await else {
                        return false;
                    };
                    if entity.state != *is {
                        return false;
                    }
                }
                ConditionDef::NumericState {
                    entity_id,
                    above,
                    below,
                } => {
                    let Some(entity) = self.registry.get_entity(entity_id).await else {
                        return false;
                    };
                    let Some(val) = entity.numeric_value else {
                        return false;
                    };
                    if above.is_some_and(|a| val <= a) || below.is_some_and(|b| val >= b) {
                        return false;
                    }
                }
                ConditionDef::TimeRange { after, before } => {
                    let Ok(after_t) = NaiveTime::parse_from_str(after, "%H:%M") else {
                        return false;
                    };
                    let Ok(before_t) = NaiveTime::parse_from_str(before, "%H:%M") else {
                        return false;
                    };
                    let now_t = Utc::now().time();
                    let in_range = if after_t <= before_t {
                        now_t >= after_t && now_t <= before_t
                    } else {
                        now_t >= after_t || now_t <= before_t
                    };
                    if !in_range {
                        return false;
                    }
                }
            }
        }
        true
    }

    async fn execute_automation(
        &self,
        auto: &AutomationDef,
        trigger_source: &str,
    ) -> Result<AutomationRun> {
        let mut executed_steps = Vec::new();
        let mut status = "ok".to_string();

        for action in &auto.actions {
            match action {
                ActionDef::CallService {
                    entity_id,
                    action,
                    params,
                } => {
                    let cmd = EntityCommand {
                        entity_id: entity_id.clone(),
                        action: action.clone(),
                        params: params.clone(),
                    };
                    if let Err(err) = self.executor.execute_command(cmd).await {
                        status = "partial_error".to_string();
                        executed_steps.push(format!("err:{entity_id} ({err})"));
                    } else {
                        executed_steps.push(format!("{entity_id}.{action}"));
                    }
                }
                ActionDef::ActivateScene { scene_id } => {
                    if let Err(err) = self.activate_scene(scene_id).await {
                        status = "partial_error".to_string();
                        executed_steps.push(format!("err:scene:{scene_id} ({err})"));
                    } else {
                        executed_steps.push(format!("scene:{scene_id}"));
                    }
                }
                ActionDef::Delay { seconds } => {
                    tokio::time::sleep(Duration::from_secs((*seconds).min(30))).await;
                    executed_steps.push(format!("delay:{seconds}s"));
                }
                ActionDef::Log { level, message } => {
                    self.registry.append_log(level, &auto.id, message).await;
                    executed_steps.push("log".to_string());
                }
            }
        }

        if executed_steps.is_empty() {
            bail!("automation {} has no actions", auto.id);
        }

        let run = AutomationRun {
            id: Uuid::new_v4(),
            automation_id: auto.id.clone(),
            automation_name: auto.name.clone(),
            trigger_source: trigger_source.to_string(),
            status,
            detail: json!(executed_steps).to_string(),
            executed_at: Utc::now(),
        };

        self.registry.record_automation_run(run.clone()).await;
        if let Some(hook) = self.on_run.read().await.as_ref() {
            hook(run.clone());
        }
        Ok(run)
    }
}
