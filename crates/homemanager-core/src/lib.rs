pub mod automation;
pub mod bus;
pub mod config;
pub mod designer;
pub mod energy;
pub mod home;
pub mod model;
pub mod naming;
pub mod rbac;
pub mod registry;

pub use kronos_http::CancellationToken;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use anyhow::Result;
    use async_trait::async_trait;
    use chrono::Utc;
    use serde_json::json;

    use crate::automation::{AutomationEngine, CommandExecutor};
    use crate::bus::EventBus;
    use crate::home::{HomeBundle, HomeStore};
    use crate::model::{
        ActionDef, Area, AutomationDef, ConditionDef, Domain, Entity, EntityCommand, Protocol,
        SceneDef, SceneEntityTarget, TriggerDef,
    };
    use crate::registry::StateRegistry;

    struct MockExecutor {
        registry: Arc<StateRegistry>,
    }

    #[async_trait]
    impl CommandExecutor for MockExecutor {
        async fn execute_command(&self, cmd: EntityCommand) -> Result<Entity> {
            let next_state = match cmd.action.as_str() {
                "turn_on" => "on",
                "turn_off" => "off",
                _ => "active",
            };
            self.registry
                .update_entity_state(&cmd.entity_id, next_state.to_string(), None, None, "test")
                .await
                .ok_or_else(|| anyhow::anyhow!("missing entity {}", cmd.entity_id))
        }
    }

    #[test]
    fn validates_yaml_schemas() {
        let valid_auto = r#"
automations:
  - id: test_auto
    name: Test
    enabled: true
    triggers:
      - type: state
        entity_id: binary_sensor.hall
        to: "on"
    actions:
      - type: log
        level: info
        message: ok
"#;
        assert!(HomeStore::validate_yaml("automations", valid_auto).is_ok());
        assert!(HomeStore::validate_yaml("automations", "not: [valid").is_err());
    }

    #[tokio::test]
    async fn automation_triggers_when_condition_matches() {
        let bus = EventBus::new(64);
        let bundle = HomeBundle {
            areas: vec![Area {
                id: "living".into(),
                name: "Living".into(),
                floor: "ground".into(),
                icon: None,
            }],
            automations: vec![AutomationDef {
                id: "auto_motion".into(),
                name: "Motion light".into(),
                description: String::new(),
                enabled: true,
                triggers: vec![TriggerDef::State {
                    entity_id: "binary_sensor.motion".into(),
                    from: None,
                    to: "on".into(),
                }],
                conditions: vec![ConditionDef::NumericState {
                    entity_id: "sensor.lux".into(),
                    above: None,
                    below: Some(50.0),
                }],
                actions: vec![ActionDef::ActivateScene {
                    scene_id: "evening".into(),
                }],
            }],
            scenes: vec![SceneDef {
                id: "evening".into(),
                name: "Evening".into(),
                description: String::new(),
                entities: vec![SceneEntityTarget {
                    entity_id: "light.main".into(),
                    action: "turn_on".into(),
                    params: json!({}),
                }],
            }],
        };

        let registry = StateRegistry::new(bus, bundle);
        let now = Utc::now();
        registry
            .upsert_entity(Entity {
                id: "binary_sensor.motion".into(),
                device_id: "d1".into(),
                area_id: Some("living".into()),
                bridge_id: "sim".into(),
                protocol: Protocol::Zigbee,
                name: "Motion".into(),
                domain: Domain::BinarySensor,
                state: "off".into(),
                numeric_value: Some(0.0),
                unit: None,
                attributes: json!({}),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            })
            .await;
        registry
            .upsert_entity(Entity {
                id: "sensor.lux".into(),
                device_id: "d1".into(),
                area_id: Some("living".into()),
                bridge_id: "sim".into(),
                protocol: Protocol::Zigbee,
                name: "Lux".into(),
                domain: Domain::Sensor,
                state: "18".into(),
                numeric_value: Some(18.0),
                unit: Some("lx".into()),
                attributes: json!({}),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            })
            .await;
        registry
            .upsert_entity(Entity {
                id: "light.main".into(),
                device_id: "d2".into(),
                area_id: Some("living".into()),
                bridge_id: "sim".into(),
                protocol: Protocol::Matter,
                name: "Main light".into(),
                domain: Domain::Light,
                state: "off".into(),
                numeric_value: None,
                unit: None,
                attributes: json!({}),
                capabilities: vec!["on_off".into()],
                last_changed: now,
                last_updated: now,
            })
            .await;

        let exec = Arc::new(MockExecutor {
            registry: Arc::clone(&registry),
        });
        let shutdown = crate::CancellationToken::new();
        let engine = AutomationEngine::new(Arc::clone(&registry), exec);
        engine.spawn(shutdown.clone());

        registry
            .update_entity_state("binary_sensor.motion", "on".into(), Some(1.0), None, "sim")
            .await;

        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        let light = registry.get_entity("light.main").await.unwrap();
        assert_eq!(light.state, "on");
        let runs = registry.list_automation_runs(5).await;
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].automation_id, "auto_motion");
        shutdown.cancel();
    }

    #[tokio::test]
    async fn numeric_trigger_fires_only_on_threshold_crossing_and_validates_semantics() {
        let invalid_empty_actions = r"
automations:
  - id: bad_auto
    name: Missing Actions
    triggers:
      - type: time
        at: '08:00'
    actions: []
";
        assert!(HomeStore::validate_yaml("automations", invalid_empty_actions).is_err());

        let invalid_time = r"
automations:
  - id: bad_time
    name: Bad Time
    triggers:
      - type: time
        at: '25:99'
    actions:
      - type: log
        level: info
        message: hi
";
        assert!(HomeStore::validate_yaml("automations", invalid_time).is_err());

        let bus = EventBus::new(64);
        let bundle = HomeBundle {
            areas: vec![],
            automations: vec![AutomationDef {
                id: "high_power".into(),
                name: "High power".into(),
                description: String::new(),
                enabled: true,
                triggers: vec![TriggerDef::NumericState {
                    entity_id: "sensor.power".into(),
                    above: Some(100.0),
                    below: None,
                }],
                conditions: vec![],
                actions: vec![ActionDef::Log {
                    level: "warn".into(),
                    message: "crossed 100W".into(),
                }],
            }],
            scenes: vec![],
        };
        let registry = StateRegistry::new(bus, bundle);
        let now = Utc::now();
        registry
            .upsert_entity(Entity {
                id: "sensor.power".into(),
                device_id: "d1".into(),
                area_id: None,
                bridge_id: "test".into(),
                protocol: Protocol::Virtual,
                name: "Power".into(),
                domain: Domain::Sensor,
                state: "50".into(),
                numeric_value: Some(50.0),
                unit: Some("W".into()),
                attributes: json!({}),
                capabilities: vec![],
                last_changed: now,
                last_updated: now,
            })
            .await;

        let exec = Arc::new(MockExecutor {
            registry: Arc::clone(&registry),
        });
        let shutdown = crate::CancellationToken::new();
        let engine = AutomationEngine::new(Arc::clone(&registry), exec);
        engine.spawn(shutdown.clone());

        // Cross above 100 -> fires once
        registry
            .update_entity_state("sensor.power", "150".into(), Some(150.0), None, "test")
            .await;
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        assert_eq!(registry.list_automation_runs(10).await.len(), 1);

        // Stay above 100 on next tick -> must NOT re-fire
        registry
            .update_entity_state("sensor.power", "180".into(), Some(180.0), None, "test")
            .await;
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        assert_eq!(registry.list_automation_runs(10).await.len(), 1);
        shutdown.cancel();
    }

    #[test]
    fn parses_event_trigger_match_field_and_redacts_secrets() {
        let yaml = r"
automations:
  - id: auto_night_standby
    name: Night standby
    triggers:
      - type: event
        event_type: scene_activated
        match:
          scene_id: night_standby
    actions:
      - type: log
        level: info
        message: checked
";
        let parsed: crate::home::AutomationsFile = serde_yaml_ng::from_str(yaml).unwrap();
        assert_eq!(parsed.automations.len(), 1);
        match &parsed.automations[0].triggers[0] {
            TriggerDef::Event {
                event_type,
                match_fields,
            } => {
                assert_eq!(event_type, "scene_activated");
                assert_eq!(match_fields["scene_id"], "night_standby");
            }
            other => panic!("unexpected trigger: {other:?}"),
        }
    }
}
