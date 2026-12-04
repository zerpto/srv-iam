use serde::{Deserialize, Serialize};

/// Why an extension became enabled for a tenant (`data.cause` of
/// `extension.enabled`). Values are a contract: add variants, never rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionEnabledCause {
    /// The tenant switched it on.
    Enabled,
    /// Switched on because another enabled extension depends on it.
    Dependency,
    /// Enabled while the tenant was being created.
    TenantCreated,
}
