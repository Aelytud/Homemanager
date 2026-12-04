use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use ipnet::IpNet;
use metrics_exporter_prometheus::PrometheusBuilder;
use tokio::sync::Mutex;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use homemanager_bridges::BridgeManager;
use homemanager_core::automation::AutomationEngine;
use homemanager_core::bus::EventBus;
use homemanager_core::config::{AuthMode, ConfigStore, HomemanagerBundleSchema, LoggingConfig};
use homemanager_core::registry::StateRegistry;
use homemanager_db::StateStore;
use homemanager_db::memory::MemoryStore;
use homemanager_db::postgres::PostgresStore;
use homemanager_server::auth::{self, resolve_jwt_secret};
use homemanager_server::build_router;
use homemanager_server::state::AppState;

#[derive(Parser)]
#[command(
    name = "homemanager",
    version,
    about = "Homemanager smart-home & telemetry control plane"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the Homemanager HTTP + WebSocket API server and protocol bridges
    Serve {
        #[arg(long, env = "HOMEMANAGER_CONFIG_DIR", default_value = "./config")]
        config_dir: PathBuf,
    },
    /// Validate YAML configuration files (homemanager, areas, automations, scenes)
    ValidateConfig {
        #[arg(long, env = "HOMEMANAGER_CONFIG_DIR", default_value = "./config")]
        config_dir: PathBuf,
    },
    /// Export the JSON Schema for Homemanager YAML configuration files
    Schema {
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
}

fn init_tracing(logging: &LoggingConfig) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("{},homemanager=debug", logging.level)));
    let format = std::env::var("HOMEMANAGER_LOG_FORMAT").unwrap_or_else(|_| logging.format.clone());
    if format.eq_ignore_ascii_case("json") {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .try_init();
    } else {
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    }
}

fn validate_bundle(bundle: &homemanager_core::config::LoadedConfigBundle) -> Result<()> {
    let auth = &bundle.main.auth;
    if auth.oidc.enabled
        && (auth.oidc.issuer_url.trim().is_empty()
            || auth.oidc.client_id.trim().is_empty()
            || auth.oidc.redirect_uri.trim().is_empty())
    {
        bail!("auth.oidc.enabled=true requires issuer_url, client_id, and redirect_uri");
    }
    if auth.mode == AuthMode::TrustedProxy || auth.trusted_proxy.enabled {
        if auth.trusted_proxy.cidrs.is_empty() {
            bail!("trusted_proxy enabled without any CIDRs configured");
        }
        for cidr in &auth.trusted_proxy.cidrs {
            if cidr.parse::<IpNet>().is_err() {
                bail!("invalid CIDR in auth.trusted_proxy.cidrs: {cidr}");
            }
        }
    }
    if resolve_jwt_secret(auth).trim().is_empty() {
        bail!("auth.jwt_secret (or HOMEMANAGER_JWT_SECRET) must not be empty");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cmd = cli.command.unwrap_or(Commands::Serve {
        config_dir: std::env::var("HOMEMANAGER_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("./config")),
    });

    match cmd {
        Commands::Schema { output } => {
            let schema = schemars::schema_for!(HomemanagerBundleSchema);
            let json = serde_json::to_string_pretty(&schema)?;
            if let Some(path) = output {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&path, format!("{json}\n"))?;
                println!("Wrote JSON Schema to {}", path.display());
            } else {
                println!("{json}");
            }
            return Ok(());
        }
        Commands::ValidateConfig { config_dir } => {
            let bundle = ConfigStore::read_bundle(&config_dir)?;
            validate_bundle(&bundle)?;
            println!(
                "Configuration valid ({} areas, {} automations, {} scenes)",
                bundle.areas.len(),
                bundle.automations.len(),
                bundle.scenes.len()
            );
            return Ok(());
        }
        Commands::Serve { config_dir } => {
            run_server(config_dir).await?;
        }
    }

    Ok(())
}

async fn run_server(config_dir: PathBuf) -> Result<()> {
    let config_store = ConfigStore::load_from_dir(&config_dir)?;
    let bundle = config_store.snapshot().await;
    init_tracing(&bundle.main.logging);
    validate_bundle(&bundle)?;

    let main_cfg = bundle.main.clone();
    let jwt_secret = resolve_jwt_secret(&main_cfg.auth);
    if jwt_secret == "homemanager-dev-secret-change-in-production"
        && main_cfg.auth.mode != AuthMode::Dev
    {
        warn!(
            "using default dev jwt_secret; set HOMEMANAGER_JWT_SECRET or auth.jwt_secret in production"
        );
    }
    if main_cfg.auth.mode == AuthMode::Dev {
        warn!("auth.mode=dev active: unauthenticated requests fall back to bootstrap admin user");
    }

    let prom_handle = PrometheusBuilder::new().install_recorder().ok();

    let db_url = std::env::var("DATABASE_URL").ok();
    let store: Arc<dyn StateStore> = match (main_cfg.storage.mode.as_str(), db_url) {
        ("memory", _) => {
            info!("using in-memory state & telemetry store");
            Arc::new(MemoryStore::new())
        }
        ("postgres" | "auto", Some(url)) if !url.trim().is_empty() => {
            match PostgresStore::connect(&url).await {
                Ok(pg) => {
                    info!(backend = pg.backend_name(), "connected to PostgreSQL store");
                    Arc::new(pg)
                }
                Err(err) => {
                    warn!(error = %err, "PostgreSQL unavailable, falling back to in-memory store");
                    Arc::new(MemoryStore::new())
                }
            }
        }
        _ => {
            info!("DATABASE_URL not set, using in-memory store with seeded telemetry");
            Arc::new(MemoryStore::new())
        }
    };

    store.sync_areas(&bundle.areas).await?;
    auth::bootstrap_admin(store.as_ref(), &main_cfg.auth).await?;

    let bus = EventBus::new(1024);
    let registry = StateRegistry::new(bus.clone(), bundle);
    let bridges =
        BridgeManager::from_config(&main_cfg.bridges, Arc::clone(&registry), Arc::clone(&store));
    let automation = AutomationEngine::new(Arc::clone(&registry), bridges.clone());

    let store_for_runs = Arc::clone(&store);
    automation
        .set_run_hook(Arc::new(move |run| {
            let store = Arc::clone(&store_for_runs);
            tokio::spawn(async move {
                if let Err(err) = store.record_automation_run(&run).await {
                    warn!(error = %err, automation = %run.automation_id, "failed to persist automation run");
                }
            });
        }))
        .await;

    automation.spawn();
    bridges.start_all();

    let reg_for_reload = Arc::clone(&registry);
    let store_for_reload = Arc::clone(&store);
    if let Err(err) = config_store.spawn_watcher(
        bus,
        Arc::new(move |next_bundle| {
            let r = Arc::clone(&reg_for_reload);
            let s = Arc::clone(&store_for_reload);
            tokio::spawn(async move {
                if let Err(err) = s.sync_areas(&next_bundle.areas).await {
                    warn!(error = %err, "failed to sync areas on config reload");
                }
                r.apply_config_bundle(next_bundle).await;
            });
        }),
    ) {
        warn!(error = %err, "YAML config file watcher could not start");
    }

    let ready = Arc::new(AtomicBool::new(true));
    let session_secret = std::env::var("HOMEMANAGER_SESSION_SECRET")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(jwt_secret);

    let app_state = AppState {
        config: config_store,
        registry,
        store,
        bridges,
        automation,
        http_client: reqwest::Client::new(),
        cookie_key: AppState::derive_cookie_key(&session_secret),
        login_limits: Arc::new(Mutex::new(HashMap::new())),
        prom_handle,
        ready: Arc::clone(&ready),
    };

    let app = build_router(app_state, &main_cfg.server.cors_origins);

    let host = std::env::var("HOMEMANAGER_HOST").unwrap_or(main_cfg.server.host);
    let port: u16 = std::env::var("HOMEMANAGER_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(main_cfg.server.port);
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!(address = %addr, "homemanager server listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    ready.store(false, Ordering::Relaxed);
    Ok(())
}
