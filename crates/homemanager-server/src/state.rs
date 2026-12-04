use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use metrics_exporter_prometheus::PrometheusHandle;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use homemanager_bridges::BridgeManager;
use homemanager_core::automation::AutomationEngine;
use homemanager_core::config::ConfigStore;
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ConfigStore>,
    pub registry: Arc<StateRegistry>,
    pub store: Arc<dyn StateStore>,
    pub bridges: Arc<BridgeManager>,
    pub automation: Arc<AutomationEngine>,
    pub http_client: reqwest::Client,
    pub cookie_key: [u8; 32],
    pub login_limits: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
    pub prom_handle: Option<PrometheusHandle>,
    pub ready: Arc<AtomicBool>,
}

impl AppState {
    pub fn derive_cookie_key(jwt_secret: &str) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(b"homemanager-cookie-key-v1:");
        hasher.update(jwt_secret.as_bytes());
        hasher.finalize().into()
    }

    /// Sliding-window rate limit for password login attempts (10 per 60s per key)
    /// with opportunistic stale-key pruning.
    pub async fn check_login_rate_limit(&self, key: &str) -> bool {
        let now = Instant::now();
        let window = std::time::Duration::from_secs(60);
        let mut map = self.login_limits.lock().await;
        if map.len() > 1024 {
            map.retain(|_, hits| hits.iter().any(|t| now.duration_since(*t) < window));
        }
        let hits = map.entry(key.to_string()).or_default();
        hits.retain(|t| now.duration_since(*t) < window);
        if hits.len() >= 10 {
            return false;
        }
        hits.push(now);
        true
    }
}
