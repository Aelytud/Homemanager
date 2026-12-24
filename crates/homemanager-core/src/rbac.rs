use std::sync::Arc;

use kronos_rbac::{
    AccessLevel, PermissionCatalog, PermissionDef, RbacConfig, RbacService, RbacStore,
};

use crate::config::Config;

pub const PERM_HOME_READ: &str = "home.read";
pub const PERM_HOME_DASHBOARD_EDIT: &str = "home.dashboard.edit";
pub const PERM_DEVICES_READ: &str = "devices.read";
pub const PERM_DEVICES_CONTROL: &str = "devices.control";
pub const PERM_DEVICES_MANAGE: &str = "devices.manage";
pub const PERM_ENERGY_READ: &str = "energy.read";
pub const PERM_ENERGY_MANAGE: &str = "energy.manage";
pub const PERM_AUTOMATIONS_READ: &str = "automations.read";
pub const PERM_AUTOMATIONS_TRIGGER: &str = "automations.trigger";
pub const PERM_AUTOMATIONS_WRITE: &str = "automations.write";
pub const PERM_BRIDGES_READ: &str = "bridges.read";
pub const PERM_BRIDGES_MANAGE: &str = "bridges.manage";
pub const PERM_LOGS_READ: &str = "logs.read";
pub const PERM_TOKENS_MANAGE: &str = "tokens.manage";
pub const PERM_RBAC_READ: &str = "rbac.read";
pub const PERM_RBAC_MANAGE: &str = "rbac.manage";

pub const PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        key: PERM_HOME_READ,
        domain: "Home",
        label: "View home & dashboards",
        description: "Open the Home dashboard, overview metrics, and saved areas.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_HOME_DASHBOARD_EDIT,
        domain: "Home",
        label: "Customize Home dashboard",
        description: "Rearrange, add, resize, and reset personal Home widgets.",
        access: AccessLevel::Write,
    },
    PermissionDef {
        key: PERM_DEVICES_READ,
        domain: "Devices",
        label: "View devices & entities",
        description: "Browse devices, room assignments, entity states, and telemetry history.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_DEVICES_CONTROL,
        domain: "Devices",
        label: "Control devices",
        description: "Toggle switches and lights, adjust dimmers, blinds, climate, and locks.",
        access: AccessLevel::Write,
    },
    PermissionDef {
        key: PERM_DEVICES_MANAGE,
        domain: "Devices",
        label: "Manage areas & pairing",
        description: "Create or edit rooms and manage paired device metadata.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_ENERGY_READ,
        domain: "Energy",
        label: "View solar & energy",
        description: "View live solar/battery/grid energy flows and consumption charts.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_ENERGY_MANAGE,
        domain: "Energy",
        label: "Configure energy",
        description: "Configure energy tracking parameters and meter assignments.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_AUTOMATIONS_READ,
        domain: "Automations",
        label: "View automations & scenes",
        description: "Read configured automations, scenes, and recent execution runs.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_AUTOMATIONS_TRIGGER,
        domain: "Automations",
        label: "Run scenes & automations",
        description: "Activate scenes, toggle automation state, and trigger runs manually.",
        access: AccessLevel::Write,
    },
    PermissionDef {
        key: PERM_AUTOMATIONS_WRITE,
        domain: "Automations",
        label: "Create & edit automations",
        description: "Create, edit, and delete automations and scenes.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_BRIDGES_READ,
        domain: "Integrations",
        label: "View bridges & topology",
        description: "Inspect protocol bridge status and mesh topology maps.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_BRIDGES_MANAGE,
        domain: "Integrations",
        label: "Manage bridge pairing",
        description: "Enable permit-join and trigger protocol bridge pairing workflows.",
        access: AccessLevel::Manage,
    },
    PermissionDef {
        key: PERM_LOGS_READ,
        domain: "System",
        label: "View event logs",
        description: "Inspect the live backend EventBus and bridge log stream.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_TOKENS_MANAGE,
        domain: "System",
        label: "Manage personal API tokens",
        description: "Create and revoke personal Bearer API tokens.",
        access: AccessLevel::Write,
    },
    PermissionDef {
        key: PERM_RBAC_READ,
        domain: "Access",
        label: "View groups & permissions",
        description: "Inspect Authentik group mappings and their permission matrix.",
        access: AccessLevel::Read,
    },
    PermissionDef {
        key: PERM_RBAC_MANAGE,
        domain: "Access",
        label: "Manage groups & permissions",
        description: "Create, edit, and delete Authentik group permission assignments.",
        access: AccessLevel::Manage,
    },
];

pub const DEFAULT_ACCESS_PERMISSIONS: &[&str] = &[
    PERM_HOME_READ,
    PERM_HOME_DASHBOARD_EDIT,
    PERM_DEVICES_READ,
    PERM_DEVICES_CONTROL,
    PERM_ENERGY_READ,
    PERM_AUTOMATIONS_READ,
    PERM_AUTOMATIONS_TRIGGER,
    PERM_BRIDGES_READ,
    PERM_LOGS_READ,
    PERM_TOKENS_MANAGE,
];

pub fn catalog() -> PermissionCatalog {
    PermissionCatalog::new(PERMISSIONS)
}

pub fn default_rbac_config() -> RbacConfig {
    RbacConfig::for_app("homemanager")
}

pub fn build_rbac_service(store: Arc<dyn RbacStore>, cfg: &Config) -> RbacService {
    let mut bootstrap_admins = Vec::new();
    if let Some(groups) = cfg.auth.roles.get("admin") {
        bootstrap_admins.extend(groups.iter().cloned());
    }
    RbacService::new(
        store,
        catalog(),
        cfg.rbac.clone(),
        DEFAULT_ACCESS_PERMISSIONS.iter().copied(),
        bootstrap_admins,
    )
    .with_directory(kronos_rbac::Directory::new(
        &cfg.rbac.directory,
        &cfg.auth.oidc,
    ))
}
