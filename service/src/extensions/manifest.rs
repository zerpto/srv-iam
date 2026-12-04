//! The `manifest.yaml` an extension serves (`ExtensionManifest` in the API
//! contract). The same shape is stored as JSON and sent in responses.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(rename = "ExtensionManifest")]
pub struct Manifest {
    pub key: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub core_api: String,
    pub requires: Requires,
    pub backend: Backend,
    /// `None` when the extension has no screens.
    #[serde(default)]
    pub frontend: Option<Frontend>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(rename = "ManifestRequires")]
pub struct Requires {
    /// Non-core extensions, each as `@{tenant}/{key} <version range>`.
    pub services: Vec<String>,
    pub grpc: Vec<String>,
    pub topics: Vec<String>,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(rename = "ManifestBackend")]
pub struct Backend {
    /// Events as `{entity}.{event}`.
    pub publishes: Vec<String>,
    pub permissions: Vec<ManifestPermission>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ManifestPermission {
    /// `{resource}.{action}`.
    pub key: String,
    pub kind: Kind,
    pub minimum_plan: MinimumPlan,
    pub description: String,
}

/// `read` only views data; `write` creates or changes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum MinimumPlan {
    Free,
    Paid,
}

/// The web part of an extension.
///
/// `mode`, `remote`, `expose` and `shared` describe the app the web app loads: a
/// registered extension needs all four, while a core one without an app leaves them
/// all out and only adds entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(rename = "ManifestFrontend")]
pub struct Frontend {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mode: Option<Mode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub remote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub expose: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub shared: Option<BTreeMap<String, String>>,
    /// Entries of the sidebar groups.
    #[serde(default)]
    pub menu: Vec<MenuItem>,
    /// Entries of the tenant settings menu.
    #[serde(default)]
    pub settings_menu: Vec<SettingsMenuItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    ModuleFederation,
}

/// One sidebar entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct MenuItem {
    pub key: String,
    /// A shared group; `None` only for the core's top-level entries.
    #[serde(default)]
    pub group: Option<String>,
    #[ts(type = "number")]
    pub order: i64,
    pub icon: String,
    pub label: LocalizedText,
    pub route: String,
    /// `None` only for a core entry every signed-in user sees.
    #[serde(default)]
    pub permission: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub create_route: Option<String>,
}

/// One entry of the tenant settings menu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SettingsMenuItem {
    pub key: String,
    /// A settings group of the core; `None` for an entry outside any group.
    #[serde(default)]
    pub group: Option<String>,
    #[ts(type = "number")]
    pub order: i64,
    pub icon: String,
    pub label: LocalizedText,
    pub route: String,
    pub permission: String,
}

/// A label in English (`en`) and Bahasa Indonesia (`id`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LocalizedText {
    pub en: String,
    pub id: String,
}

/// `@{tenant}/{key}`, which names an extension on the whole platform.
#[must_use]
pub fn full_key(owner: &str, key: &str) -> String {
    format!("@{owner}/{key}")
}

/// The tenant key and the extension key of `@{tenant}/{key}`.
#[must_use]
pub fn split_full_key(full_key: &str) -> Option<(&str, &str)> {
    full_key.strip_prefix('@')?.split_once('/')
}

/// The four-part form of a permission named in the manifest of `owner`'s
/// extension `key`: its own `{resource}.{action}` gets `{owner}.{key}.`, and a
/// four-part key stays as it is.
#[must_use]
pub fn qualify_permission(owner: &str, key: &str, permission: &str) -> String {
    if permission.split('.').count() == 2 {
        format!("{owner}.{key}.{permission}")
    } else {
        permission.to_string()
    }
}

impl Frontend {
    /// Both menus as they are shown for `owner`'s extension `key`: entry keys
    /// become `{owner}.{key}.{name}` and permissions four-part.
    #[must_use]
    pub fn qualified(mut self, owner: &str, key: &str) -> Self {
        for item in &mut self.menu {
            item.key = format!("{owner}.{key}.{}", item.key);
            item.permission = item
                .permission
                .take()
                .map(|permission| qualify_permission(owner, key, &permission));
        }
        for item in &mut self.settings_menu {
            item.key = format!("{owner}.{key}.{}", item.key);
            item.permission = qualify_permission(owner, key, &item.permission);
        }
        self
    }
}

impl Requires {
    /// The full keys of the extensions this one depends on.
    #[must_use]
    pub fn service_keys(&self) -> Vec<&str> {
        self.services
            .iter()
            .filter_map(|service| service.split_whitespace().next())
            .collect()
    }
}
