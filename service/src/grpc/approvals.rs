//! Whether a document needs approval (`zerpto.iam.v1.Approvals`).
//!
//! The service that owns the document asks. The approvers decide over REST; the
//! outcome reaches the document's service as the `approval.decided` event.

use std::collections::HashSet;

use prost_types::Timestamp;
use sea_orm::DatabaseConnection;
use tonic::{Request, Response, Status};
use zerpto_proto::iam::v1::{
    approvals_server::Approvals, ApprovalStatus, BatchGetApprovalsByDocumentRequest,
    BatchGetApprovalsByDocumentResponse, DocumentApproval, Outcome, RequestApprovalRequest,
    RequestApprovalResponse,
};

use super::parse_id::parse_id;
use crate::models::{
    amount,
    approvals::{self, NewRequest, Requested},
    document_type::DocumentType,
};

/// Most documents one `BatchGetApprovalsByDocument` call may ask for.
const MAX_BATCH: usize = 100;

/// Answers `Approvals` from this service's database.
pub struct ApprovalsService {
    pub db: DatabaseConnection,
}

fn currency(value: &str) -> Result<String, Status> {
    let value = value.trim();
    if value.len() == 3 && value.chars().all(|c| c.is_ascii_uppercase()) {
        Ok(value.to_string())
    } else {
        Err(Status::invalid_argument(
            "currency must be an ISO 4217 code in upper case",
        ))
    }
}

fn timestamp(at: chrono::DateTime<chrono::FixedOffset>) -> Timestamp {
    Timestamp {
        seconds: at.timestamp(),
        nanos: i32::try_from(at.timestamp_subsec_nanos()).unwrap_or(0),
    }
}

/// The stored status as the gRPC enum. An unknown value is a corrupt row, not
/// something the caller did.
fn status(stored: &str) -> Result<ApprovalStatus, Status> {
    match stored {
        approvals::PENDING => Ok(ApprovalStatus::Pending),
        approvals::APPROVED => Ok(ApprovalStatus::Approved),
        approvals::REJECTED => Ok(ApprovalStatus::Rejected),
        other => {
            tracing::error!(status = other, "approval has an unknown status");
            Err(Status::internal("could not read the approvals"))
        }
    }
}

#[tonic::async_trait]
impl Approvals for ApprovalsService {
    /// `NOT_REQUIRED` when no active rule covers the document, else `PENDING`
    /// with the id of the (new or already open) request.
    async fn request_approval(
        &self,
        request: Request<RequestApprovalRequest>,
    ) -> Result<Response<RequestApprovalResponse>, Status> {
        let request = request.into_inner();
        let tenant_id = parse_id("tenant_id", &request.tenant_id)?;
        let document_id = parse_id("document_id", &request.document_id)?;
        let requested_by = parse_id("requested_by", &request.requested_by)?;
        let document_type = DocumentType::from_proto(request.document_type)
            .ok_or_else(|| Status::invalid_argument("document_type is unknown or not set"))?;
        let amount = amount::parse(&request.amount)
            .ok_or_else(|| Status::invalid_argument("amount must be a decimal string"))?;
        let currency = currency(&request.currency)?;

        let requested = crate::models::approvals::Model::request(
            &self.db,
            tenant_id,
            NewRequest {
                document_type,
                document_id,
                document_number: Some(request.document_number),
                amount,
                currency,
                requested_by,
            },
        )
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "request_approval failed");
            Status::internal("could not request the approval")
        })?;
        Ok(Response::new(match requested {
            Requested::NotRequired => RequestApprovalResponse {
                outcome: Outcome::NotRequired as i32,
                approval_id: None,
            },
            Requested::Pending(approval) => RequestApprovalResponse {
                outcome: Outcome::Pending as i32,
                approval_id: Some(approval.id.hyphenated().to_string()),
            },
        }))
    }

    /// The latest approval request of each document asked for. A document that
    /// never needed approval is left out. Changes nothing.
    async fn batch_get_approvals_by_document(
        &self,
        request: Request<BatchGetApprovalsByDocumentRequest>,
    ) -> Result<Response<BatchGetApprovalsByDocumentResponse>, Status> {
        let request = request.into_inner();
        let tenant_id = parse_id("tenant_id", &request.tenant_id)?;
        let document_type = DocumentType::from_proto(request.document_type)
            .ok_or_else(|| Status::invalid_argument("document_type is unknown or not set"))?;
        if request.document_ids.len() > MAX_BATCH {
            return Err(Status::invalid_argument(format!(
                "document_ids holds at most {MAX_BATCH} ids"
            )));
        }
        let mut seen = HashSet::new();
        let mut document_ids = Vec::with_capacity(request.document_ids.len());
        for value in &request.document_ids {
            let id = parse_id("document_ids", value)?;
            if seen.insert(id) {
                document_ids.push(id);
            }
        }

        let rows = crate::models::approvals::Model::latest_for_documents(
            &self.db,
            tenant_id,
            document_type,
            document_ids,
        )
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "batch_get_approvals_by_document failed");
            Status::internal("could not read the approvals")
        })?;

        let approvals = rows
            .into_iter()
            .map(|row| {
                Ok(DocumentApproval {
                    document_id: row.document_id.hyphenated().to_string(),
                    approval_id: row.id.hyphenated().to_string(),
                    status: status(&row.status)? as i32,
                    requested_by: row.requested_by.hyphenated().to_string(),
                    requested_at: Some(timestamp(row.created_at)),
                    decided_by: row.decided_by.map(|id| id.hyphenated().to_string()),
                    decided_at: row.decided_at.map(timestamp),
                })
            })
            .collect::<Result<Vec<_>, Status>>()?;
        Ok(Response::new(BatchGetApprovalsByDocumentResponse {
            approvals,
        }))
    }
}
