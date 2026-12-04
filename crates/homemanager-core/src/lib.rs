pub mod automation;
pub mod bus;
pub mod config;
pub mod model;
pub mod registry;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use anyhow::Result;
    use async_trait::async_trait;
    use chrono::Utc;
    use serde_json::json;

    use crate::automation::{AutomationEngine, CommandExecutor};
    use crate::bus::EventBus;
    use crate::config::{ConfigStore, LoadedConfigBundle};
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
        assert!(ConfigStore::validate_yaml("automations", valid_auto).is_ok());
        assert!(ConfigStore::validate_yaml("automations", "not: [valid").is_err());
    }

    #[tokio::test]
    async fn automation_triggers_when_condition_matches() {
        let bus = EventBus::new(64);
        let bundle = LoadedConfigBundle {
            main: serde_yaml_ng::from_str(
                r#"
instance:
  name: homemanager
server:
  host: 127.0.0.1
  port: 8123
storage:
  mode: memory
auth: {}
bridges: {}
"#,
            )
            .unwrap(),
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
        let engine = AutomationEngine::new(Arc::clone(&registry), exec);
        engine.spawn();

        registry
            .update_entity_state("binary_sensor.motion", "on".into(), Some(1.0), None, "sim")
            .await;

        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        let light = registry.get_entity("light.main").await.unwrap();
        assert_eq!(light.state, "on");
        let runs = registry.list_automation_runs(5).await;
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].automation_id, "auto_motion");
    }

    #[test]
    fn parses_event_trigger_match_field_and_redacts_secrets() {
        let yaml = r#"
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
"#;
        let parsed: crate::config::AutomationsFile = serde_yaml_ng::from_str(yaml).unwrap();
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

        let cfg: crate::config::HomemanagerConfig = serde_yaml_ng::from_str(
            r#"
instance:
  name: homemanager
server: {}
storage: {}
auth:
  bootstrap_admin_password: super-secret-password
  jwt_secret: super-secret-jwt
bridges: {}
"#,
        )
        .unwrap();
        let redacted = cfg.redacted();
        assert_eq!(
            redacted.auth.bootstrap_admin_password,
            crate::config::REDACTED_SECRET
        );
        assert_eq!(redacted.auth.jwt_secret, crate::config::REDACTED_SECRET);

        let mut incoming = redacted.clone();
        incoming.instance.subtitle = "updated".into();
        cfg.merge_redacted(&mut incoming);
        assert_eq!(
            incoming.auth.bootstrap_admin_password,
            "super-secret-password"
        );
        assert_eq!(incoming.auth.jwt_secret, "super-secret-jwt");
        assert_eq!(incoming.instance.subtitle, "updated");
    }
}
