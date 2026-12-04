//! What this service publishes and consumes. Publishing, the outbox and the
//! relay are in `zerpto_core::events`.
//!
//! Published: `zerpto.iam.extension.enabled` (`extension_enabled`), through the
//! outbox, in the transaction that enables the extension.

pub mod extension_enabled;
pub mod extension_enabled_cause;
pub mod subscriptions;
