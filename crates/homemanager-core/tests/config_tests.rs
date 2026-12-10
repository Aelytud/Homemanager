#![allow(clippy::unwrap_used)]

use homemanager_core::config::Config;
use homemanager_core::home::HomeStore;
use kronos_config::{ConfigError, load_str};

fn examples() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn errors(yaml: &str) -> Vec<String> {
    match load_str::<Config>(yaml) {
        Err(ConfigError::Invalid(errs)) => errs,
        other => panic!("expected validation errors, got {other:?}"),
    }
}

#[test]
fn examples_are_valid() {
    let secret = "auth:\n  session:\n    secret: \"0123456789abcdef0123456789abcdef\"\n";
    for name in [
        "homemanager.yaml",
        "homemanager.forward-auth.yaml",
        "homemanager.dev.yaml",
    ] {
        let yaml = std::fs::read_to_string(examples().join(name))
            .unwrap()
            .replace("\r\n", "\n");
        let yaml = yaml.replacen("auth:\n", secret, 1);
        load_str::<Config>(&yaml).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn example_home_is_valid() {
    let bundle = HomeStore::read_bundle(&examples().join("home")).unwrap();
    assert!(!bundle.areas.is_empty());
    assert!(!bundle.automations.is_empty());
    assert!(!bundle.scenes.is_empty());
}

#[test]
fn minimal_config_is_valid_and_auth_is_required() {
    load_str::<Config>(
        "auth:\n  forward_auth:\n    enabled: true\n    trusted_proxies: [10.0.0.0/8]\n",
    )
    .unwrap();
    assert!(errors("{}").iter().any(|e| e.starts_with("auth:")));
}

#[test]
fn rejects_unknown_fields() {
    assert!(matches!(
        load_str::<Config>("storage:\n  mode: memory\n"),
        Err(ConfigError::Parse(_))
    ));
}

#[test]
fn validates_bridges() {
    let errs = errors(
        "bridges:\n  matter:\n    enabled: true\n    ws_url: http://matter:5580\n  esphome:\n    nodes:\n      - { id: a, name: A, host: h }\n      - { id: a, name: B, host: h }\n",
    );
    assert!(
        errs.iter().any(|e| e.contains("bridges.matter.ws_url")),
        "{errs:?}"
    );
    assert!(
        errs.iter().any(|e| e.contains("duplicate node id")),
        "{errs:?}"
    );
}

#[tokio::test]
async fn first_start_creates_empty_home_files() {
    let dir = std::env::temp_dir().join(format!("hm-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = HomeStore::load_from_dir(dir.join("home")).unwrap();
    let bundle = store.snapshot().await;
    assert!(bundle.areas.is_empty() && bundle.automations.is_empty() && bundle.scenes.is_empty());
    for f in ["areas.yaml", "automations.yaml", "scenes.yaml"] {
        assert!(dir.join("home").join(f).is_file(), "{f}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
