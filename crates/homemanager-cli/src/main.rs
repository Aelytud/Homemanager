use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use clap::{Parser, Subcommand};
use homemanager_bridges::BridgeManager;
use homemanager_core::automation::AutomationEngine;
use homemanager_core::bus::EventBus;
use homemanager_core::config::Config;
use homemanager_core::home::{HomeSchema, HomeStore};
use homemanager_core::rbac::build_rbac_service;
use homemanager_core::registry::StateRegistry;
use homemanager_db::memory::MemoryStore;
use homemanager_db::postgres::PostgresStore;
use homemanager_db::{PostgresRbacStore, StateStore, StoreTokenVerifier};
use homemanager_server::AppState;
use kronos_config::{AppConfig as _, Source};
use kronos_rbac::{FileRbacStore, RbacStore};
use tracing::{info, warn};

#[derive(Debug, Parser)]
#[command(
    name = "homemanager",
    version,
    about = "Homemanager – smart-home & telemetry control plane"
)]
struct Cli {
    /// Path to `homemanager.yaml` (default: `./homemanager.yaml` if present).
    #[arg(long, short, env = "HOMEMANAGER_CONFIG", global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Run the API server and the protocol bridges (API on `server.bind`, health + metrics on
    /// `server.admin_bind`).
    Serve,
    /// Validate the configuration and the home files in `home.dir`.
    ValidateConfig,
    /// Print or write the JSON Schema of `homemanager.yaml`.
    Schema {
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Print or write the JSON Schema of the home files (`areas`, `automations`, `scenes`).
    HomeSchema {
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Print or write the `OpenAPI` 3.1 specification of the HTTP API.
    Openapi {
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Read a password from stdin and print its argon2id hash for `auth.local.users`.
    HashPassword,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let source = Source {
        path: cli.config.clone(),
    };

    match cli.command {
        Commands::Schema { output } => {
            kronos_config::write_schema::<Config>(output.as_deref())?;
            Ok(())
        }
        Commands::HomeSchema { output } => write_home_schema(output.as_deref()),
        Commands::Openapi { output } => write_openapi(output.as_deref()),
        Commands::HashPassword => {
            let mut line = String::new();
            std::io::stdin().lock().read_line(&mut line)?;
            let password = line.trim_end_matches(['\r', '\n']);
            anyhow::ensure!(!password.is_empty(), "empty password");
            println!("{}", kronos_auth::hash_password(password)?);
            Ok(())
        }
        Commands::ValidateConfig => {
            let cfg: Config = kronos_config::load(&source)?;
            let home = HomeStore::read_bundle(&cfg.home.dir)
                .with_context(|| format!("invalid home files in {}", cfg.home.dir.display()))?;
            println!(
                "home files valid in {} ({} areas, {} automations, {} scenes)",
                cfg.home.dir.display(),
                home.areas.len(),
                home.automations.len(),
                home.scenes.len()
            );
            println!("configuration is valid");
            Ok(())
        }
        Commands::Serve => serve(source).await,
    }
}

async fn serve(source: Source) -> anyhow::Result<()> {
    let cfg: Config = kronos_config::load(&source)?;
    kronos_telemetry::init_tracing(Config::APP, &cfg.telemetry)?;
    let metrics = kronos_telemetry::init_metrics()?;
    let shutdown = kronos_http::shutdown_token();
    let server = kronos_http::Server::new(cfg.server.clone()).with_metrics(metrics);

    let (store, rbac_store): (Arc<dyn StateStore>, Arc<dyn RbacStore>) =
        if cfg.database.is_configured() {
            let pool = kronos_db::connect(&cfg.database).await?;
            kronos_db::migrate(&pool, &sqlx::migrate!("../../migrations"), &cfg.database).await?;
            kronos_db::register_health(server.health(), pool.clone());
            let pg = PostgresStore::new(pool.clone()).await?;
            info!(backend = pg.backend_name(), "using PostgreSQL store");
            (Arc::new(pg), Arc::new(PostgresRbacStore::new(pool)))
        } else {
            warn!("no database.url configured: state and telemetry are kept in memory only");
            (
                Arc::new(MemoryStore::new()),
                Arc::new(FileRbacStore::open_or_fallback(
                    cfg.home.dir.join("rbac-groups.json"),
                )),
            )
        };

    let rbac = build_rbac_service(rbac_store, &cfg);
    rbac.ensure_defaults()
        .await
        .context("failed to initialize RBAC groups")?;

    let home = HomeStore::load_from_dir(&cfg.home.dir)
        .with_context(|| format!("cannot load home files from {}", cfg.home.dir.display()))?;
    let bundle = home.snapshot().await;
    store.sync_areas(&bundle.areas).await?;

    let bus = EventBus::new(1024);
    let registry = StateRegistry::new(bus.clone(), bundle);
    match (store.list_devices().await, store.list_entities().await) {
        (Ok(devs), Ok(ents)) if !devs.is_empty() || !ents.is_empty() => {
            info!(
                devices = devs.len(),
                entities = ents.len(),
                "hydrated registry from persisted store"
            );
            registry.hydrate_from_store(devs, ents).await;
        }
        (Err(err), _) | (_, Err(err)) => {
            warn!(error = %err, "failed to hydrate registry from store");
        }
        _ => {}
    }

    let utc_offset = cfg.instance.utc_offset()?;
    let bridges = BridgeManager::from_config_and_store(
        &cfg.bridges,
        Arc::clone(&registry),
        Arc::clone(&store),
    )
    .await;
    let automation =
        AutomationEngine::with_utc_offset(Arc::clone(&registry), bridges.clone(), utc_offset);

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
    automation.spawn(shutdown.clone());
    bridges.start_all(shutdown.clone()).await;
    bridges.spawn_energy_sampler(shutdown.clone());

    let retention_days = cfg.instance.history_retention_days.max(1);
    let retention_store = Arc::clone(&store);
    let retention_shutdown = shutdown.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            tokio::select! {
                () = retention_shutdown.cancelled() => break,
                _ = tick.tick() => {}
            }
            if let Err(err) =
                homemanager_db::prune_retention(&*retention_store, retention_days).await
            {
                warn!(error = %err, "retention prune failed");
            }
        }
    });

    let reg_for_reload = Arc::clone(&registry);
    let store_for_reload = Arc::clone(&store);
    if let Err(err) = home.spawn_watcher(
        bus,
        shutdown.clone(),
        Arc::new(move |next| {
            let registry = Arc::clone(&reg_for_reload);
            let store = Arc::clone(&store_for_reload);
            tokio::spawn(async move {
                if let Err(err) = store.sync_areas(&next.areas).await {
                    warn!(error = %err, "failed to sync areas on reload");
                }
                registry.apply_home(next).await;
            });
        }),
    ) {
        warn!(error = %err, "home file watcher could not start; changes need a restart");
    }

    let auth = kronos_auth::Auth::builder(cfg.auth.clone(), &cfg.server)
        .api_tokens(Arc::new(StoreTokenVerifier(Arc::clone(&store))))
        .permission_resolver(Arc::new(rbac.clone()))
        .build()
        .context("failed to initialize authentication")?;
    let state = AppState {
        config: Arc::new(cfg),
        home,
        registry,
        store,
        bridges,
        automation,
        rbac,
    };

    server
        .serve(auth.install(homemanager_server::router(state)), shutdown)
        .await
}

fn write_home_schema(output: Option<&Path>) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(&schemars::schema_for!(HomeSchema))? + "\n";
    if let Some(path) = output {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, json).with_context(|| format!("cannot write {}", path.display()))
    } else {
        print!("{json}");
        Ok(())
    }
}

fn write_openapi(output: Option<&Path>) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(&homemanager_server::openapi_document(None))? + "\n";
    if let Some(path) = output {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, json).with_context(|| format!("cannot write {}", path.display()))
    } else {
        print!("{json}");
        Ok(())
    }
}
