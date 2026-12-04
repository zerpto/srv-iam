use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, DbErr};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zerpto_core::events::{envelope::EventEnvelope, outbox};

use super::extension_enabled_cause::ExtensionEnabledCause;
/// The subject, in IAM's own stream (`IAM`, `zerpto.iam.>`).
pub const SUBJECT: &str = "zerpto.iam.extension.enabled";
/// The envelope's `type`.
pub const EVENT_TYPE: &str = "extension.enabled";

/// `EventEnvelope.data` of `extension.enabled`.
///
/// An extension became enabled for the tenant named by the envelope's
/// `tenant_id`. Published once per extension newly enabled; re-enabling an
/// enabled one publishes nothing. Delivery is at-least-once: consumers key on
/// the envelope `id`. Fields are additive-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionEnabled {
    /// The full key, as `extensions::Model::full_key` returns it.
    pub extension_key: String,
    /// Plain lowercase UUID, no prefix.
    pub extension_id: String,
    /// RFC 3339, UTC.
    pub enabled_at: DateTime<Utc>,
    pub cause: ExtensionEnabledCause,
}

impl ExtensionEnabled {
    #[must_use]
    pub fn new(
        extension_key: String,
        extension_id: Uuid,
        enabled_at: DateTime<Utc>,
        cause: ExtensionEnabledCause,
    ) -> Self {
        Self {
            extension_key,
            extension_id: extension_id.hyphenated().to_string(),
            enabled_at,
            cause,
        }
    }

    /// The envelope for `tenant_id` (a plain UUID).
    ///
    /// # Panics
    ///
    /// Never: the struct always serializes.
    #[must_use]
    pub fn envelope(&self, tenant_id: Uuid) -> EventEnvelope {
        EventEnvelope::new(
            EVENT_TYPE,
            Some(tenant_id.hyphenated().to_string()),
            serde_json::to_value(self).expect("ExtensionEnabled serializes"),
        )
    }

    /// Records the event in the outbox. Pass the transaction that enables the
    /// extension.
    ///
    /// # Errors
    ///
    /// When the insert fails.
    pub async fn enqueue<C: ConnectionTrait>(&self, db: &C, tenant_id: Uuid) -> Result<(), DbErr> {
        outbox::Model::enqueue(db, SUBJECT, &self.envelope(tenant_id)).await?;
        Ok(())
    }
}
