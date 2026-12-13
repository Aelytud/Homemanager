use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use async_trait::async_trait;
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, Offset as _, Timelike, Utc};
use serde_json::{Value, json};
use tokio::sync::RwLock;
use tracing::warn;
use uuid::Uuid;

use crate::CancellationToken;
use crate::model::{
    ActionDef, AutomationDef, AutomationRun, ConditionDef, Entity, EntityCommand, HomemanagerEvent,
    TriggerDef,
};
use crate::registry::StateRegistry;

const EVENT_COOLDOWN_SECS: i64 = 2;
const MAX_DELAY_SECS: u64 = 86_400;

#[async_trait]
pub trait CommandExecutor: Send + Sync {
    async fn execute_command(&self, cmd: EntityCommand) -> Result<Entity>;
}

pub type RunHook = Arc<dyn Fn(AutomationRun) + Send + Sync>;

pub struct AutomationEngine {
    registry: Arc<StateRegistry>,
    executor: Arc<dyn CommandExecutor>,
    utc_offset: FixedOffset,
    on_run: RwLock<Option<RunHook>>,
    last_numeric: RwLock<HashMap<String, f64>>,
    last_fired: RwLock<HashMap<String, DateTime<Utc>>>,
    in_flight: RwLock<HashSet<String>>,
    last_time_minute: RwLock<HashMap<String, (NaiveDate, u32)>>,
}

impl AutomationEngine {
    pub fn new(registry: Arc<StateRegistry>, executor: Arc<dyn CommandExecutor>) -> Arc<Self> {
        let utc = FixedOffset::east_opt(0)
            .unwrap_or_else(|| FixedOffset::west_opt(0).unwrap_or(Utc.fix()));
        Self::with_utc_offset(registry, executor, utc)
    }

    pub fn with_utc_offset(
        registry: Arc<StateRegistry>,
        executor: Arc<dyn CommandExecutor>,
        utc_offset: FixedOffset,
    ) -> Arc<Self> {
        Arc::new(Self {
            registry,
            executor,
            utc_offset,
            on_run: RwLock::new(None),
            last_numeric: RwLock::new(HashMap::new()),
            last_fired: RwLock::new(HashMap::new()),
            in_flight: RwLock::new(HashSet::new()),
            last_time_minute: RwLock::new(HashMap::new()),
        })
    }

    pub async fn set_run_hook(&self, hook: RunHook) {
        *self.on_run.write().await = Some(hook);
    }

    pub fn spawn(self: &Arc<Self>, shutdown: CancellationToken) {
        let engine = Arc::clone(self);
        let event_shutdown = shutdown.clone();
        let mut rx = engine.registry.bus().subscribe();
        tokio::spawn(async move {
            loop {
                let recv = tokio::select! {
                    () = event_shutdown.cancelled() => break,
                    res = rx.recv() => res,
                };
                match recv {
                    Ok(event) => {
                        engine.dispatch_event(&event, &event_shutdown).await;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                        warn!(skipped = n, "automation engine lagged on event bus");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        let sched = Arc::clone(self);
        let sched_shutdown = shutdown;
        tokio::spawn(async move {
            sched.run_time_scheduler(sched_shutdown).await;
        });
    }

    async fn run_time_scheduler(self: &Arc<Self>, shutdown: CancellationToken) {
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                _ = tick.tick() => {}
            }
            self.evaluate_time_triggers(&shutdown).await;
        }
    }

    /// Evaluates `TriggerDef::Time` automations against the current local minute.
    pub async fn evaluate_time_triggers(self: &Arc<Self>, shutdown: &CancellationToken) {
        let local_now = Utc::now() + self.utc_offset;
        let date = local_now.date_naive();
        let minute_of_day = local_now.hour() * 60 + local_now.minute();
        let hhmm = format!("{:02}:{:02}", local_now.hour(), local_now.minute());

        let automations = self.registry.list_automations().await;
        for auto in automations {
            if !auto.enabled {
                continue;
            }
            let matches = auto
                .triggers
                .iter()
                .any(|t| matches!(t, TriggerDef::Time { at } if at.trim() == hhmm));
            if !matches {
                continue;
            }
            {
                let mut seen = self.last_time_minute.write().await;
                if seen.get(&auto.id) == Some(&(date, minute_of_day)) {
                    continue;
                }
                seen.insert(auto.id.clone(), (date, minute_of_day));
            }
            if !self.check_conditions(&auto.conditions).await {
                continue;
            }
            let eng = Arc::clone(self);
            let sd = shutdown.clone();
            let src = format!("time:{hhmm}");
            tokio::spawn(async move {
                if let Err(err) = eng
                    .execute_automation_with_shutdown(&auto, &src, Some(&sd))
                    .await
                {
                    warn!(automation = %auto.id, error = %err, "scheduled automation failed");
                }
            });
        }
    }

    async fn dispatch_event(
        self: &Arc<Self>,
        event: &HomemanagerEvent,
        shutdown: &CancellationToken,
    ) {
        let prev_numeric = if let HomemanagerEvent::StateChanged { entity, .. } = event {
            self.last_numeric.read().await.get(&entity.id).copied()
        } else {
            None
        };

        let automations = self.registry.list_automations().await;
        for auto in automations {
            if !auto.enabled {
                continue;
            }
            let Some(source) = Self::matches_any_trigger(&auto, event, prev_numeric) else {
                continue;
            };
            if !self.check_conditions(&auto.conditions).await {
                continue;
            }
            if !self.try_acquire_run_slot(&auto.id).await {
                continue;
            }
            let eng = Arc::clone(self);
            let sd = shutdown.clone();
            tokio::spawn(async move {
                let res = eng
                    .execute_automation_with_shutdown(&auto, &source, Some(&sd))
                    .await;
                eng.release_run_slot(&auto.id).await;
                if let Err(err) = res {
                    warn!(automation = %auto.id, error = %err, "automation execution failed");
                }
            });
        }

        if let HomemanagerEvent::StateChanged { entity, .. } = event
            && let Some(val) = entity.numeric_value
        {
            self.last_numeric
                .write()
                .await
                .insert(entity.id.clone(), val);
        }
    }

    async fn try_acquire_run_slot(&self, id: &str) -> bool {
        let now = Utc::now();
        {
            let guard = self.in_flight.read().await;
            if guard.contains(id) {
                return false;
            }
        }
        {
            let fired = self.last_fired.read().await;
            if let Some(last) = fired.get(id)
                && (now - *last).num_seconds() < EVENT_COOLDOWN_SECS
            {
                return false;
            }
        }
        self.in_flight.write().await.insert(id.to_string());
        self.last_fired.write().await.insert(id.to_string(), now);
        true
    }

    async fn release_run_slot(&self, id: &str) {
        self.in_flight.write().await.remove(id);
    }

    pub async fn handle_event(&self, event: &HomemanagerEvent) -> Result<()> {
        let prev_numeric = if let HomemanagerEvent::StateChanged { entity, .. } = event {
            self.last_numeric.read().await.get(&entity.id).copied()
        } else {
            None
        };
        let automations = self.registry.list_automations().await;
        for auto in automations {
            if !auto.enabled {
                continue;
            }
            if let Some(source) = Self::matches_any_trigger(&auto, event, prev_numeric)
                && self.check_conditions(&auto.conditions).await
                && self.try_acquire_run_slot(&auto.id).await
            {
                let res = self
                    .execute_automation_with_shutdown(&auto, &source, None)
                    .await;
                self.release_run_slot(&auto.id).await;
                if let Err(err) = res {
                    warn!(automation = %auto.id, error = %err, "automation execution error");
                }
            }
        }
        if let HomemanagerEvent::StateChanged { entity, .. } = event
            && let Some(val) = entity.numeric_value
        {
            self.last_numeric
                .write()
                .await
                .insert(entity.id.clone(), val);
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
        auto: &AutomationDef,
        event: &HomemanagerEvent,
        prev_numeric: Option<f64>,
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
                        && (above.is_some() || below.is_some())
                        && let Some(val) = entity.numeric_value
                    {
                        let matches_now =
                            above.is_none_or(|a| val > a) && below.is_none_or(|b| val < b);
                        let matched_prev = prev_numeric.is_some_and(|p| {
                            above.is_none_or(|a| p > a) && below.is_none_or(|b| p < b)
                        });
                        if matches_now && !matched_prev {
                            return Some(format!("numeric:{entity_id}={val}"));
                        }
                    }
                }
                (
                    TriggerDef::Event {
                        event_type,
                        match_fields,
                    },
                    other_event,
                ) => {
                    if let Ok(Value::Object(map)) = serde_json::to_value(other_event)
                        && map.get("type").and_then(Value::as_str) == Some(event_type.as_str())
                    {
                        let all_match = match_fields.as_object().is_none_or(|fields| {
                            fields.iter().all(|(k, expected)| {
                                let camel = snake_to_camel(k);
                                map.get(k).or_else(|| map.get(&camel)) == Some(expected)
                            })
                        });
                        if all_match {
                            return Some(format!("event:{event_type}"));
                        }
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
                    let now_t = (Utc::now() + self.utc_offset).time();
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
        self.execute_automation_with_shutdown(auto, trigger_source, None)
            .await
    }

    async fn execute_automation_with_shutdown(
        &self,
        auto: &AutomationDef,
        trigger_source: &str,
        shutdown: Option<&CancellationToken>,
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
                    let dur = Duration::from_secs((*seconds).min(MAX_DELAY_SECS));
                    if let Some(tok) = shutdown {
                        tokio::select! {
                            () = tok.cancelled() => {
                                status = "cancelled".to_string();
                                executed_steps.push("cancelled".to_string());
                                break;
                            }
                            () = tokio::time::sleep(dur) => {}
                        }
                    } else {
                        tokio::time::sleep(dur).await;
                    }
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

fn snake_to_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut cap = false;
    for ch in s.chars() {
        if ch == '_' {
            cap = true;
        } else if cap {
            out.push(ch.to_ascii_uppercase());
            cap = false;
        } else {
            out.push(ch);
        }
    }
    out
}
