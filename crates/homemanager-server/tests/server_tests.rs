use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use serde_json::Value;
use tokio::sync::Mutex;
use tower::ServiceExt;

use homemanager_bridges::BridgeManager;
use homemanager_core::automation::AutomationEngine;
use homemanager_core::bus::EventBus;
use homemanager_core::config::{ConfigStore, REDACTED_SECRET};
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;
use homemanager_db::memory::MemoryStore;
use homemanager_server::auth::{self, map_role_from_groups};
use homemanager_server::build_router;
use homemanager_server::state::AppState;

fn write_test_config(dir: &std::path::Path, extra_auth: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("homemanager.yaml"),
        format!(
            r#"
instance:
  name: homemanager-test
server:
  host: 127.0.0.1
  port: 8123
storage:
  mode: memory
auth:
  bootstrap_admin_username: admin
  bootstrap_admin_password: secret-test-password
  jwt_secret: test-jwt-secret-key
{extra_auth}
bridges:
  simulator:
    enabled: false
"#
        ),
    )
    .unwrap();
    fs::write(dir.join("areas.yaml"), "areas: []\n").unwrap();
    fs::write(dir.join("automations.yaml"), "automations: []\n").unwrap();
    fs::write(dir.join("scenes.yaml"), "scenes: []\n").unwrap();
}

struct TestDir(std::path::PathBuf);

impl TestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("homemanager-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn test_state(extra_auth: &str) -> (axum::Router, TestDir) {
    let dir = TestDir::new();
    write_test_config(dir.path(), extra_auth);
    let config_store = ConfigStore::load_from_dir(dir.path()).unwrap();
    let bundle = config_store.snapshot().await;
    let store: Arc<dyn StateStore> = Arc::new(MemoryStore::new());
    auth::bootstrap_admin(store.as_ref(), &bundle.main.auth)
        .await
        .unwrap();
    let bus = EventBus::new(64);
    let registry = StateRegistry::new(bus, bundle.clone());
    let bridges = BridgeManager::from_config(
        &bundle.main.bridges,
        Arc::clone(&registry),
        Arc::clone(&store),
    );
    let automation = AutomationEngine::new(Arc::clone(&registry), bridges.clone());
    let state = AppState {
        config: config_store,
        registry,
        store,
        bridges,
        automation,
        http_client: reqwest::Client::new(),
        cookie_key: AppState::derive_cookie_key("test-jwt-secret-key"),
        login_limits: Arc::new(Mutex::new(HashMap::new())),
        prom_handle: None,
        ready: Arc::new(AtomicBool::new(true)),
    };
    let router = build_router(state, &["https://homemanager.example.com".to_string()]);
    (router, dir)
}

#[tokio::test]
async fn ws_and_protected_routes_require_auth_with_flat_error_json() {
    let (app, _dir) = test_state("").await;

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/ws")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let body = to_bytes(res.into_body(), 1024 * 16).await.unwrap();
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"], "unauthorized");
    assert!(v["message"].is_string());

    let healthz = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(healthz.status(), StatusCode::OK);
    assert_eq!(
        healthz
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .unwrap(),
        "nosniff"
    );
    assert_eq!(
        healthz.headers().get(header::X_FRAME_OPTIONS).unwrap(),
        "DENY"
    );
}

#[tokio::test]
async fn config_yaml_endpoint_redacts_secrets() {
    let (app, _dir) = test_state("").await;
    let login_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"username":"admin","password":"secret-test-password"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_res.status(), StatusCode::OK);
    let login_json: Value =
        serde_json::from_slice(&to_bytes(login_res.into_body(), 1024 * 16).await.unwrap()).unwrap();
    let token = login_json["token"].as_str().unwrap();

    let cfg_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/config/homemanager")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cfg_res.status(), StatusCode::OK);
    let cfg_json: Value =
        serde_json::from_slice(&to_bytes(cfg_res.into_body(), 1024 * 64).await.unwrap()).unwrap();
    let yaml = cfg_json["yaml"].as_str().unwrap();
    assert!(!yaml.contains("secret-test-password"));
    assert!(!yaml.contains("test-jwt-secret-key"));
    assert!(yaml.contains(REDACTED_SECRET));
}

#[tokio::test]
async fn trusted_proxy_fails_closed_outside_cidr_and_validates_secret() {
    let (app, _dir) = test_state(
        r#"
  mode: trusted-proxy
  admin_groups:
    - homemanager-admins
  trusted_proxy:
    enabled: true
    cidrs:
      - 10.0.0.0/8
    shared_secret: proxy-top-secret
"#,
    )
    .await;

    // Outside trusted CIDR -> forbidden
    let mut untrusted_req = Request::builder()
        .uri("/api/v1/auth/me")
        .header("x-authentik-username", "elia")
        .header("x-homemanager-proxy-secret", "proxy-top-secret")
        .body(Body::empty())
        .unwrap();
    untrusted_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 10)),
            4444,
        )));
    let res = app.clone().oneshot(untrusted_req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // Inside trusted CIDR + valid secret -> accepted with mapped admin role
    let mut trusted_req = Request::builder()
        .uri("/api/v1/auth/me")
        .header("x-authentik-username", "elia")
        .header("x-authentik-groups", "users,homemanager-admins")
        .header("x-homemanager-proxy-secret", "proxy-top-secret")
        .body(Body::empty())
        .unwrap();
    trusted_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(10, 42, 0, 9)),
            4444,
        )));
    let res_ok = app.clone().oneshot(trusted_req).await.unwrap();
    assert_eq!(res_ok.status(), StatusCode::OK);
    let me: Value =
        serde_json::from_slice(&to_bytes(res_ok.into_body(), 1024 * 16).await.unwrap()).unwrap();
    assert_eq!(me["user"]["username"], "elia");
    assert_eq!(me["user"]["role"], "admin");

    assert_eq!(
        map_role_from_groups(&["viewers".into()], &["homemanager-admins".into()]),
        "viewer"
    );
}
