use serde::{Deserialize, Serialize};
use ts_rs::TS;
use validator::Validate;
use zerpto_core::http::problem::Problem;

use crate::models::{
    amount,
    approval_rules::{NewRule, RuleChanges},
    document_type::DocumentType,
};

fn threshold(text: &str) -> Result<sea_orm::prelude::Decimal, Problem> {
    amount::parse(text).ok_or_else(|| {
        Problem::unprocessable(
            "invalid_threshold_amount",
            "`threshold_amount` must be a decimal string such as `\"5000000.00\"`.",
        )
        .field("threshold_amount")
    })
}

/// Reads a `document_type` from a body or query.
///
/// # Errors
///
/// `422` for an unknown type.
pub fn document_type(text: &str) -> Result<DocumentType, Problem> {
    DocumentType::parse(text).ok_or_else(|| {
        Problem::unprocessable(
            "invalid_document_type",
            "`document_type` must be `purchase_order`, `ap_invoice` or `ap_payment`.",
        )
        .field("document_type")
    })
}

/// `POST /v1/iam/approval-rules` (`ApprovalRuleInput` in the API contract).
#[derive(Debug, Deserialize, Serialize, Validate, TS)]
pub struct CreateApprovalRuleRequest {
    pub document_type: String,
    pub threshold_amount: String,
    pub approver_role_id: String,
    #[serde(default)]
    pub is_active: Option<bool>,
}

impl CreateApprovalRuleRequest {
    /// Checks the body into what the model takes. `currency` is the tenant's
    /// base currency.
    ///
    /// # Errors
    ///
    /// `422` for an unknown document type or a threshold that is not a decimal.
    pub fn into_domain(self, currency: String) -> Result<NewRule, Problem> {
        Ok(NewRule {
            document_type: document_type(&self.document_type)?,
            threshold_amount: threshold(&self.threshold_amount)?,
            currency,
            approver_role_id: self.approver_role_id.trim().to_string(),
            is_active: self.is_active.unwrap_or(true),
        })
    }
}

/// `PATCH /v1/iam/approval-rules/{id}` (`ApprovalRuleUpdate`): only the fields
/// sent change.
#[derive(Debug, Deserialize, Serialize, Validate, TS)]
pub struct UpdateApprovalRuleRequest {
    pub threshold_amount: Option<String>,
    pub approver_role_id: Option<String>,
    pub is_active: Option<bool>,
}

impl UpdateApprovalRuleRequest {
    /// # Errors
    ///
    /// `422` for a threshold that is not a decimal.
    pub fn into_changes(self) -> Result<RuleChanges, Problem> {
        Ok(RuleChanges {
            threshold_amount: self
                .threshold_amount
                .as_deref()
                .map(threshold)
                .transpose()?,
            approver_role_id: self.approver_role_id.map(|id| id.trim().to_string()),
            is_active: self.is_active,
        })
    }
}

/// `POST /v1/iam/approvals/{id}/approve` (`ApprovalDecisionInput`).
#[derive(Debug, Default, Deserialize, Serialize, Validate, TS)]
pub struct ApproveRequest {
    #[validate(length(
        max = 1000,
        code = "invalid_comment",
        message = "`comment` can be at most 1000 characters."
    ))]
    #[serde(default)]
    pub comment: Option<String>,
}

/// `POST /v1/iam/approvals/{id}/reject` (`ApprovalRejectInput`).
#[derive(Debug, Deserialize, Serialize, Validate, TS)]
pub struct RejectRequest {
    #[validate(length(
        min = 1,
        max = 1000,
        code = "invalid_reason",
        message = "`reason` is required and can be at most 1000 characters."
    ))]
    pub reason: String,
}
