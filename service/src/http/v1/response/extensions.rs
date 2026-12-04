use chrono::{DateTime, Utc};
use loco_rs::model::ModelResult;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use zerpto_core::http::ids::ApiIds;

use crate::{
    extensions::manifest::{LocalizedText, Manifest, MenuItem, SettingsMenuItem},
    http::ids::USER,
    models::{extensions, menu, tenants},
};

/// A tenant named by another record (`TenantRef`).
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct TenantRef {
    pub id: String,
    pub key: String,
    pub name: String,
}

/// An extension (`Extension` in the API contract).
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct Extension {
    pub id: String,
    pub key: String,
    /// `@{tenant}/{key}`.
    pub full_key: String,
    pub owner: TenantRef,
    /// Who sent the latest manifest (`usr-…`).
    pub uploader_id: Option<String>,
    pub name: String,
    pub description: String,
    pub version: String,
    pub party: String,
    pub core: bool,
    /// `pending_review`, `approved` or `rejected`.
    pub status: String,
    /// Whether the signed-in user's tenant uses it; `null` for the operator.
    pub enabled: Option<bool>,
    pub manifest_url: Option<String>,
    pub manifest: Option<Manifest>,
    pub pending_manifest: Option<Manifest>,
    pub rejection_reason: Option<String>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Extension {
    /// `enabled` is `None` for the platform operator. `private` shows what only
    /// the owner tenant and the operator see: the uploader, the manifest
    /// address, a waiting manifest and the last rejection.
    ///
    /// # Errors
    ///
    /// When a stored manifest cannot be read.
    pub fn new(
        row: &extensions::Model,
        owner: &tenants::Model,
        enabled: Option<bool>,
        private: bool,
    ) -> ModelResult<Self> {
        let pending_manifest = if private {
            row.waiting_manifest()?
        } else {
            None
        };
        Ok(Self {
            id: row.api_id(),
            key: row.key.clone(),
            full_key: row.full_key(),
            owner: TenantRef {
                id: owner.api_id(),
                key: owner.key.clone(),
                name: owner.name.clone(),
            },
            uploader_id: row
                .uploader_id
                .filter(|_| private)
                .map(|id| ApiIds::new(USER).encode(&id)),
            name: row.name.clone(),
            description: row.description.clone(),
            version: row.version.clone(),
            party: extensions::FIRST_PARTY.to_string(),
            core: row.core,
            status: row.status.clone(),
            enabled,
            manifest_url: row.manifest_url.clone().filter(|_| private),
            manifest: row.live_manifest()?,
            pending_manifest,
            rejection_reason: row.rejection_reason.clone().filter(|_| private),
            reviewed_at: row.reviewed_at.map(|at| at.with_timezone(&Utc)),
            created_at: row.created_at.with_timezone(&Utc),
            updated_at: row.updated_at.with_timezone(&Utc),
        })
    }
}

/// `meta` of enabling an extension.
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct ExtensionEnableMeta {
    /// Full keys of the dependencies the call switched on.
    pub also_enabled: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, TS)]
pub struct MenuGroup {
    pub key: String,
    #[ts(type = "number")]
    pub order: i64,
    pub label: LocalizedText,
    pub items: Vec<MenuItem>,
}

#[derive(Debug, Serialize, Deserialize, TS)]
pub struct SettingsGroup {
    pub key: String,
    #[ts(type = "number")]
    pub order: i64,
    pub label: LocalizedText,
    pub items: Vec<SettingsMenuItem>,
}

/// The tenant settings menu (`SettingsMenu`).
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct SettingsMenu {
    pub items: Vec<SettingsMenuItem>,
    pub groups: Vec<SettingsGroup>,
}

impl From<menu::SettingsMenu> for SettingsMenu {
    fn from(menu: menu::SettingsMenu) -> Self {
        Self {
            items: menu.items,
            groups: menu
                .groups
                .into_iter()
                .map(|group| SettingsGroup {
                    key: group.key.to_string(),
                    order: group.order,
                    label: group.label,
                    items: group.items,
                })
                .collect(),
        }
    }
}

/// The sidebar and the settings menu (`Menu` in the API contract).
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct Menu {
    pub items: Vec<MenuItem>,
    pub groups: Vec<MenuGroup>,
    pub settings: SettingsMenu,
}

impl From<menu::Menu> for Menu {
    fn from(menu: menu::Menu) -> Self {
        Self {
            settings: menu.settings.into(),
            items: menu.items,
            groups: menu
                .groups
                .into_iter()
                .map(|group| MenuGroup {
                    key: group.key.to_string(),
                    order: group.order,
                    label: group.label,
                    items: group.items,
                })
                .collect(),
        }
    }
}
