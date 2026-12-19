use chrono::{DateTime, Utc};
use sea_orm::{ConnectionTrait, DbErr};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zerpto_core::events::{envelope::EventEnvelope, outbox};

/// The subject, in IAM's own stream (`IAM`, `zerpto.iam.>`).
pub const SUBJECT: &str = "zerpto.iam.approval.decided";
/// The envelope's `type`.
pub const EVENT_TYPE: &str = "approval.decided";

/// `EventEnvelope.data` of `approval.decided`.
///
/// An approver approved or rejected a request. Published once, when the
/// request leaves pending, in the transaction that records the decision.
/// Delivery is at-least-once: consumers key on the envelope `id`. Fields are
/// additive-only. Contract: `contract.event/events/iam/approval.decided`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalDecided {
    /// Plain lowercase UUID, no prefix.
    pub tenant_id: String,
    pub approval_id: String,
    /// `purchase_order`, `ap_invoice` or `ap_payment`.
    pub document_type: String,
    pub document_id: String,
    /// `approved` or `rejected`.
    pub status: String,
    pub decided_by: String,
    /// RFC 3339, UTC.
    pub decided_at: DateTime<Utc>,
    /// Always set for a rejection; `null` for an approval.
    pub reason: Option<String>,
}

impl ApprovalDecided {
    /// The envelope for the tenant named in the data.
    ///
    /// # Panics
    ///
    /// Never: the struct always serializes.
    #[must_use]
    pub fn envelope(&self) -> EventEnvelope {
        EventEnvelope::new(
            EVENT_TYPE,
            Some(self.tenant_id.clone()),
            serde_json::to_value(self).expect("ApprovalDecided serializes"),
        )
    }

    /// Records the event in the outbox. Pass the transaction that records the
    /// decision.
    ///
    /// # Errors
    ///
    /// When the insert fails.
    pub async fn enqueue<C: ConnectionTrait>(&self, db: &C) -> Result<(), DbErr> {
        outbox::Model::enqueue(db, SUBJECT, &self.envelope()).await?;
        Ok(())
    }
}

/// A plain lowercase UUID as the events write it.
#[must_use]
pub fn plain(id: Uuid) -> String {
    id.hyphenated().to_string()
}
