//! What this service publishes and consumes. Publishing, the outbox and the
//! relay are in `zerpto_core::events`.
//!
//! Published through the outbox, in the transaction of the change:
//! `zerpto.iam.extension.enabled` (`extension_enabled`) when an extension is
//! enabled, and `zerpto.iam.approval.decided` (`approval_decided`) when an
//! approver approves or rejects a request.

pub mod approval_decided;
pub mod extension_enabled;
pub mod extension_enabled_cause;
pub mod subscriptions;
