use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use zerpto_core::http::ids::ApiIds;

use crate::{
    http::ids::{ROLE, USER},
    models::{amount, approval_rules, approvals},
};

/// An approval rule (`ApprovalRule` in the API contract).
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct ApprovalRule {
    pub id: String,
    pub document_type: String,
    pub threshold_amount: String,
    pub currency: String,
    pub approver_role_id: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

impl From<approval_rules::Model> for ApprovalRule {
    fn from(rule: approval_rules::Model) -> Self {
        Self {
            id: rule.api_id(),
            threshold_amount: amount::format(&rule.threshold_amount),
            approver_role_id: ApiIds::new(ROLE).encode(&rule.approver_role_id),
            document_type: rule.document_type,
            currency: rule.currency,
            is_active: rule.is_active,
            created_at: rule.created_at.with_timezone(&Utc),
        }
    }
}

/// An approval request (`Approval` in the API contract). `document_id` is the
/// plain UUID the owning service uses: IAM does not know that service's id
/// prefix, so the caller adds it from `document_type`.
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct Approval {
    pub id: String,
    pub document_type: String,
    pub document_id: String,
    pub document_number: Option<String>,
    pub amount: String,
    pub currency: String,
    pub status: String,
    pub requested_by: String,
    pub approver_role_id: String,
    pub decided_by: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl From<approvals::Model> for Approval {
    fn from(approval: approvals::Model) -> Self {
        let users = ApiIds::new(USER);
        Self {
            id: approval.api_id(),
            document_id: approval.document_id.hyphenated().to_string(),
            amount: amount::format(&approval.amount),
            requested_by: users.encode(&approval.requested_by),
            approver_role_id: ApiIds::new(ROLE).encode(&approval.approver_role_id),
            decided_by: approval.decided_by.map(|id| users.encode(&id)),
            decided_at: approval.decided_at.map(|at| at.with_timezone(&Utc)),
            created_at: approval.created_at.with_timezone(&Utc),
            document_type: approval.document_type,
            document_number: approval.document_number,
            currency: approval.currency,
            status: approval.status,
            reason: approval.reason,
        }
    }
}
