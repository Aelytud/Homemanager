#![allow(clippy::unwrap_used)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Method, Request, StatusCode, header};
use homemanager_bridges::BridgeManager;
use homemanager_core::automation::AutomationEngine;
use homemanager_core::bus::EventBus;
use homemanager_core::config::Config;
use homemanager_core::home::HomeStore;
use homemanager_core::rbac::build_rbac_service;
use homemanager_core::registry::StateRegistry;
use homemanager_db::memory::MemoryStore;
use homemanager_db::{StateStore, StoreTokenVerifier};
use homemanager_server::{AppState, router};
use kronos_rbac::MemoryRbacStore;
use serde_json::{Value, json};
use tower::ServiceExt as _;

/// A copy of `examples/home` that tests may write to.
struct TempHome(PathBuf);

impl TempHome {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("homemanager-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/home");
        for f in ["areas.yaml", "automations.yaml", "scenes.yaml"] {
            std::fs::copy(src.join(f), dir.join(f)).unwrap();
        }
        Self(dir)
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The production stack (Kronos middleware + auth + routes) on a memory store, forward auth
/// trusted from 10.0.0.0/8, `admin` granted by group `homemanager-admins`.
async fn app_with_state(home: &TempHome) -> (axum::Router, AppState) {
    let mut cfg = Config::default();
    cfg.auth.forward_auth.enabled = true;
    cfg.auth.forward_auth.trusted_proxies = vec!["10.0.0.0/8".parse().unwrap()];
    cfg.auth
        .roles
        .insert("admin".into(), vec!["homemanager-admins".into()]);
    cfg.home.dir.clone_from(&home.0);

    let store: Arc<dyn StateStore> = Arc::new(MemoryStore::new());
    let rbac = build_rbac_service(Arc::new(MemoryRbacStore::new()), &cfg);
    rbac.ensure_defaults().await.unwrap();
    let home = HomeStore::load_from_dir(&cfg.home.dir).unwrap();
    let registry = StateRegistry::new(EventBus::new(64), home.snapshot().await);
    let bridges =
        BridgeManager::from_config(&cfg.bridges, Arc::clone(&registry), Arc::clone(&store));
    let automation = AutomationEngine::new(Arc::clone(&registry), bridges.clone());
    let auth = kronos_auth::Auth::builder(cfg.auth.clone(), &cfg.server)
        .api_tokens(Arc::new(StoreTokenVerifier(Arc::clone(&store))))
        .permission_resolver(Arc::new(rbac.clone()))
        .build()
        .unwrap();
    let server = kronos_http::Server::new(cfg.server.clone());
    let state = AppState {
        config: Arc::new(cfg),
        home,
        registry,
        store,
        bridges,
        automation,
        rbac,
    };
    (server.app(auth.install(router(state.clone()))), state)
}

async fn app(home: &TempHome) -> axum::Router {
    app_with_state(home).await.0
}

enum As<'a> {
    Anonymous,
    User(&'a str),
    Guest(&'a str),
    Admin,
    Untrusted,
    Token(&'a str),
}

fn request(method: Method, uri: &str, who: &As<'_>, body: Option<Value>) -> Request<Body> {
    let mut b = Request::builder().method(method).uri(uri);
    let mut peer = [10, 0, 0, 5];
    match who {
        As::Anonymous => {}
        As::User(name) => {
            b = b
                .header("x-authentik-uid", format!("uid-{name}"))
                .header("x-authentik-username", *name)
                .header("x-authentik-groups", "grp-homemanager-access");
        }
        As::Guest(name) => {
            b = b
                .header("x-authentik-uid", format!("uid-{name}"))
                .header("x-authentik-username", *name)
                .header("x-authentik-groups", "grp-homemanager-guest");
        }
        As::Admin => {
            b = b
                .header("x-authentik-uid", "uid-root")
                .header("x-authentik-username", "root")
                .header("x-authentik-groups", "grp-homemanager-admin");
        }
        As::Untrusted => {
            peer = [192, 168, 1, 50];
            b = b
                .header("x-authentik-uid", "uid-root")
                .header("x-authentik-username", "root")
                .header("x-authentik-groups", "grp-homemanager-admin");
        }
        As::Token(t) => b = b.header(header::AUTHORIZATION, format!("Bearer {t}")),
    }
    let mut req = match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string())),
        None => b.body(Body::empty()),
    }
    .unwrap();
    req.extensions_mut()
        .insert(ConnectInfo(SocketAddr::from((peer, 4000))));
    req
}

async fn call(app: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn every_route_requires_authentication() {
    let home = TempHome::new();
    let app = app(&home).await;
    for uri in [
        "/api/v1/instance",
        "/api/v1/overview",
        "/api/v1/devices",
        "/api/v1/entities",
        "/api/v1/automations",
        "/api/v1/home/areas",
        "/api/v1/tokens",
        "/api/v1/ws",
    ] {
        let resp = app
            .clone()
            .oneshot(request(Method::GET, uri, &As::Anonymous, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(
            resp.headers()[header::CONTENT_TYPE],
            "application/problem+json",
            "{uri}"
        );
    }
}

#[tokio::test]
async fn identity_headers_from_untrusted_peer_are_rejected() {
    let home = TempHome::new();
    let (status, body) = call(
        &app(&home).await,
        request(Method::GET, "/api/v1/devices", &As::Untrusted, None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthenticated");
}

#[tokio::test]
async fn editing_home_files_requires_admin_and_validates() {
    let home = TempHome::new();
    let app = app(&home).await;

    let (status, body) = call(
        &app,
        request(Method::GET, "/api/v1/home/areas", &As::User("alex"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let yaml = body["yaml"].as_str().unwrap().to_string();

    let put = |who: As<'static>, yaml: &str| {
        request(
            Method::PUT,
            "/api/v1/home/areas",
            &who,
            Some(json!({ "yaml": yaml })),
        )
    };
    let (status, _) = call(&app, put(As::User("alex"), &yaml)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = call(&app, put(As::Admin, "areas: [oops")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(&app, put(As::Admin, &yaml)).await;
    assert_eq!(status, StatusCode::OK);

    for name in ["homemanager", "..%2Fsecrets", "areas.yaml.tmp"] {
        let (status, _) = call(
            &app,
            request(
                Method::GET,
                &format!("/api/v1/home/{name}"),
                &As::Admin,
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{name}");
    }
}

#[tokio::test]
async fn api_tokens_authenticate_and_are_scoped_to_their_owner() {
    let home = TempHome::new();
    let app = app(&home).await;

    let (status, body) = call(
        &app,
        request(
            Method::POST,
            "/api/v1/tokens",
            &As::User("alex"),
            Some(json!({ "name": "cli" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let token = body["token"].as_str().unwrap().to_string();
    let id = body["record"]["id"].as_str().unwrap().to_string();
    assert!(token.starts_with("kt_"));
    assert!(body["record"].get("tokenHash").is_none());

    let (status, _) = call(
        &app,
        request(Method::GET, "/api/v1/devices", &As::Token(&token), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A token cannot mint tokens; another user cannot see or revoke it.
    let (status, _) = call(
        &app,
        request(
            Method::POST,
            "/api/v1/tokens",
            &As::Token(&token),
            Some(json!({ "name": "x" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, body) = call(
        &app,
        request(Method::GET, "/api/v1/tokens", &As::User("sam"), None),
    )
    .await;
    assert_eq!(body["tokens"], json!([]));
    let uri = format!("/api/v1/tokens/{id}");
    let (status, _) = call(&app, request(Method::DELETE, &uri, &As::User("sam"), None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = call(&app, request(Method::DELETE, &uri, &As::User("alex"), None)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        &app,
        request(Method::GET, "/api/v1/devices", &As::Token(&token), None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn api_json_is_camel_case() {
    let home = TempHome::new();
    let (status, body) = call(
        &app(&home).await,
        request(Method::GET, "/api/v1/overview", &As::User("alex"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.get("keyMetrics").is_some(), "{body}");
    assert!(body["summary"].get("activeLights").is_some());
}

#[tokio::test]
async fn granular_rbac_auto_discovers_and_enforces_permissions() {
    let home = TempHome::new();
    let app = app(&home).await;

    // Guest signs in with grp-homemanager-guest -> auto-discovered with 0 permissions.
    let (status, _) = call(
        &app,
        request(Method::GET, "/api/v1/devices", &As::Guest("bob"), None),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &app,
        request(Method::GET, "/api/v1/energy", &As::Guest("bob"), None),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Standard access user can read energy & customize personal dashboard, not manage RBAC.
    let (status, energy) = call(
        &app,
        request(
            Method::GET,
            "/api/v1/energy?range=day",
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{energy}");
    assert!(energy["flow"].get("solarW").is_some());
    let (status, _) = call(
        &app,
        request(Method::GET, "/api/v1/rbac/groups", &As::User("alex"), None),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Admin sees auto-discovered group and grants devices.read to grp-homemanager-guest.
    let (status, groups) = call(
        &app,
        request(Method::GET, "/api/v1/rbac/groups", &As::Admin, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let names: Vec<&str> = groups["groups"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| g["name"].as_str())
        .collect();
    assert!(names.contains(&"grp-homemanager-guest"), "{names:?}");

    let (status, _) = call(
        &app,
        request(
            Method::PUT,
            "/api/v1/rbac/groups/grp-homemanager-guest",
            &As::Admin,
            Some(json!({ "description": "Read-only guests", "permissions": ["devices.read"] })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = call(
        &app,
        request(Method::GET, "/api/v1/devices", &As::Guest("bob"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        request(Method::GET, "/api/v1/energy", &As::Guest("bob"), None),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn structured_automations_and_dashboards_persist() {
    let home = TempHome::new();
    let app = app(&home).await;

    let (status, dash) = call(
        &app,
        request(
            Method::GET,
            "/api/v1/dashboards/home",
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(dash["widgets"].as_array().unwrap().len(), 6);

    let (status, saved) = call(
        &app,
        request(
            Method::PUT,
            "/api/v1/dashboards/home",
            &As::User("alex"),
            Some(json!({
                "widgets": [
                    { "id": "w_custom_1", "kind": "energy_flow", "title": "Solar Flow", "span": 12, "config": {} }
                ]
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["widgets"].as_array().unwrap().len(), 1);

    // Dashboard tabs: create one, see it listed after Home, rename it, delete it.
    let (status, tab) = call(
        &app,
        request(
            Method::POST,
            "/api/v1/dashboards",
            &As::User("alex"),
            Some(json!({ "title": "Upstairs" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tab}");
    let tab_id = tab["dashboardId"].as_str().unwrap().to_string();
    assert_eq!(tab["widgets"].as_array().unwrap().len(), 0);

    let (status, list) = call(
        &app,
        request(Method::GET, "/api/v1/dashboards", &As::User("alex"), None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let ids: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["dashboardId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["home", tab_id.as_str()]);
    assert_eq!(list[0]["title"], "Home");

    let (status, renamed) = call(
        &app,
        request(
            Method::PUT,
            &format!("/api/v1/dashboards/{tab_id}"),
            &As::User("alex"),
            Some(json!({ "title": "Upper floor", "widgets": [] })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["title"], "Upper floor");

    // Home cannot go away: deleting it brings back the default cards.
    let (status, reset) = call(
        &app,
        request(
            Method::DELETE,
            "/api/v1/dashboards/home",
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    assert_eq!(reset["dashboardId"], "home");
    assert_ne!(reset["widgets"].as_array().map(Vec::len), Some(0));
    let (status, _) = call(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/dashboards/{tab_id}"),
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        &app,
        request(
            Method::GET,
            &format!("/api/v1/dashboards/{tab_id}"),
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, created) = call(
        &app,
        request(
            Method::POST,
            "/api/v1/automations",
            &As::Admin,
            Some(json!({
                "id": "",
                "name": "Solar Surplus Alert",
                "description": "Log when solar generation is high",
                "enabled": true,
                "triggers": [{ "type": "numeric_state", "entity_id": "sensor.solar_power", "above": 2500.0 }],
                "conditions": [],
                "actions": [{ "type": "log", "level": "info", "message": "High solar output" }]
            })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["automation"]["id"].as_str().unwrap().to_string();

    let (status, _) = call(
        &app,
        request(
            Method::DELETE,
            &format!("/api/v1/automations/{id}"),
            &As::Admin,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn zero_synthetic_telemetry_and_new_crud_endpoints() {
    use chrono::Utc;
    use homemanager_core::model::{Device, DeviceStatus, Domain, Entity, Protocol};

    let home = TempHome::new();
    let (app, state) = app_with_state(&home).await;

    // 1. Empty energy returns 0.0 totals and 0.0% selfSufficiencyPct (never 280 W or 100%)
    let (status, energy) = call(
        &app,
        request(
            Method::GET,
            "/api/v1/energy?range=day",
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{energy}");
    assert_eq!(energy["flow"]["homeW"].as_f64(), Some(0.0));
    assert_eq!(energy["totals"]["homeKwh"].as_f64(), Some(0.0));
    assert_eq!(energy["totals"]["selfSufficiencyPct"].as_f64(), Some(0.0));
    assert_eq!(energy["byDevice"], json!([]));

    // 2. Empty overview has null env stats rather than fake 21.2 C / 680 ppm
    let (status, ov) = call(
        &app,
        request(
            Method::GET,
            "/api/v1/overview?range=24h",
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ov["keyMetrics"][2]["value"], Value::Null);
    assert_eq!(ov["keyMetrics"][3]["value"], Value::Null);

    // 3. Record energy sample requires energy.manage and reflects in /energy
    let (status, _) = call(
        &app,
        request(
            Method::POST,
            "/api/v1/energy/samples",
            &As::User("alex"),
            Some(json!({ "solarW": 1500.0, "homeW": 500.0, "gridExportW": 1000.0 })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = call(
        &app,
        request(
            Method::POST,
            "/api/v1/energy/samples",
            &As::Admin,
            Some(json!({ "solarW": 1500.0, "homeW": 500.0, "gridExportW": 1000.0 })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 4. Device/Entity PATCH + DELETE & energy_role update
    let now = Utc::now();
    let dev = Device {
        id: "dev_meter_1".into(),
        name: "Meter 1".into(),
        area_id: None,
        protocol: Protocol::Zigbee,
        bridge_id: "zigbee_mqtt".into(),
        manufacturer: "Test".into(),
        model: "M1".into(),
        sw_version: "1".into(),
        ieee_or_node_id: "0x1234".into(),
        status: DeviceStatus::Online,
        lqi: None,
        battery_pct: None,
        last_seen: now,
        metadata: json!({}),
    };
    let ent = Entity {
        id: "sensor.meter_1_power".into(),
        device_id: "dev_meter_1".into(),
        area_id: None,
        bridge_id: "zigbee_mqtt".into(),
        protocol: Protocol::Zigbee,
        name: "Meter Power".into(),
        domain: Domain::Sensor,
        state: "450".into(),
        numeric_value: Some(450.0),
        unit: Some("W".into()),
        attributes: json!({}),
        capabilities: vec![],
        last_changed: now,
        last_updated: now,
    };
    state.store.upsert_device(&dev).await.unwrap();
    state.registry.upsert_device(dev).await;
    state.store.upsert_entity(&ent).await.unwrap();
    state.registry.upsert_entity(ent).await;

    let (status, patched_dev) = call(
        &app,
        request(
            Method::PATCH,
            "/api/v1/devices/dev_meter_1",
            &As::Admin,
            Some(json!({ "name": "Rack Meter", "areaId": "office" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched_dev}");
    assert_eq!(patched_dev["device"]["name"], "Rack Meter");
    assert_eq!(patched_dev["device"]["areaId"], "office");

    let (status, patched_ent) = call(
        &app,
        request(
            Method::PATCH,
            "/api/v1/entities/sensor.meter_1_power",
            &As::Admin,
            Some(json!({ "energyRole": "home" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched_ent}");
    assert_eq!(patched_ent["entity"]["attributes"]["energy_role"], "home");

    let (status, _) = call(
        &app,
        request(
            Method::DELETE,
            "/api/v1/devices/dev_meter_1",
            &As::Admin,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 5. Dynamic bridge config PUT + GET
    let (status, cfg_resp) = call(
        &app,
        request(
            Method::PUT,
            "/api/v1/bridges/zigbee_mqtt/config",
            &As::Admin,
            Some(json!({ "enabled": false, "endpoint": "mqtt://mosquitto:1883", "config": { "broker_host": "mosquitto", "broker_port": 1883 } })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cfg_resp}");

    let (status, cfgs) = call(
        &app,
        request(
            Method::GET,
            "/api/v1/bridges/configs",
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{cfgs}");

    // 6. Reset dashboard deletes layout & returns generic defaults without climate.office_thermostat
    let (status, reset_dash) = call(
        &app,
        request(
            Method::DELETE,
            "/api/v1/dashboards/home",
            &As::User("alex"),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let dumped = reset_dash.to_string();
    assert!(!dumped.contains("climate.office_thermostat"), "{dumped}");
}
