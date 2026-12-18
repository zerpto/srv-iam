pub use super::_entities::approvals::{ActiveModel, Column, Entity, Model};
use chrono::Utc;
use loco_rs::prelude::*;
use sea_orm::{
    prelude::Decimal, PaginatorTrait, QueryOrder, QuerySelect, SqlErr, TransactionTrait,
};
use uuid::Uuid;
use zerpto_core::http::ids::ApiIds;

use super::{approval_rules, document_type::DocumentType};
use crate::{
    events::approval_decided::{plain, ApprovalDecided},
    http::ids::APPROVAL,
};

#[async_trait::async_trait]
impl ActiveModelBehavior for ActiveModel {
    async fn before_save<C>(mut self, _db: &C, insert: bool) -> Result<Self, DbErr>
    where
        C: ConnectionTrait,
    {
        if insert && self.id.is_not_set() {
            self.id = ActiveValue::Set(Uuid::now_v7());
        }
        if !insert && self.updated_at.is_unchanged() {
            self.updated_at = ActiveValue::Set(chrono::Utc::now().into());
        }
        Ok(self)
    }
}

/// `approvals.status`: waits for an approver.
pub const PENDING: &str = "pending";
/// `approvals.status`: an approver approved.
pub const APPROVED: &str = "approved";
/// `approvals.status`: an approver rejected.
pub const REJECTED: &str = "rejected";

/// Longest `reason` or `comment` kept, in characters.
pub const NOTE_MAX_LENGTH: usize = 1000;

/// Why a decision was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum ApprovalError {
    NotFound,
    /// The request already left pending.
    AlreadyDecided,
    /// The requester cannot decide their own request.
    SelfApproval,
    /// The caller does not hold the request's approver role.
    NotAnApprover,
    /// A rejection needs a reason.
    ReasonRequired,
    /// The reason or comment is longer than [`NOTE_MAX_LENGTH`].
    NoteTooLong,
}

/// An approver's decision.
#[derive(Debug, Clone)]
pub enum Decision {
    Approve { comment: Option<String> },
    Reject { reason: String },
}

/// What `RequestApproval` asks.
#[derive(Debug)]
pub struct NewRequest {
    pub document_type: DocumentType,
    pub document_id: Uuid,
    pub document_number: Option<String>,
    pub amount: Decimal,
    pub currency: String,
    pub requested_by: Uuid,
}

/// The answer to a request for approval.
#[derive(Debug)]
pub enum Requested {
    /// No active rule covers the document.
    NotRequired,
    /// An approval request is open for the document.
    Pending(Box<Model>),
}

/// Filters of `GET /v1/iam/approvals`.
#[derive(Debug, Default)]
pub struct Filter {
    pub status: Option<String>,
    pub document_type: Option<DocumentType>,
    /// Only requests this user can approve: pending, for one of these roles,
    /// and not their own.
    pub approvable_by: Option<Approver>,
}

/// Who `mine=true` is about.
#[derive(Debug)]
pub struct Approver {
    pub user_id: Uuid,
    pub role_ids: Vec<Uuid>,
}

type Outcome<T> = ModelResult<Result<T, ApprovalError>>;

fn is_unique_violation(err: &DbErr) -> bool {
    matches!(err.sql_err(), Some(SqlErr::UniqueConstraintViolation(_)))
}

fn note(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

impl Model {
    /// The API id: `apr-<uuid>`.
    #[must_use]
    pub fn api_id(&self) -> String {
        ApiIds::new(APPROVAL).encode(&self.id)
    }

    /// The stored document type, when it is a known one.
    #[must_use]
    pub fn kind(&self) -> Option<DocumentType> {
        DocumentType::parse(&self.document_type)
    }

    /// A request of the tenant by API id.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn find_in_tenant<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        api_id: &str,
    ) -> ModelResult<Option<Self>> {
        let Some(id) = ApiIds::new(APPROVAL).parse(api_id) else {
            return Ok(None);
        };
        Ok(Entity::find()
            .filter(Column::Id.eq(id))
            .filter(Column::TenantId.eq(tenant_id))
            .one(db)
            .await?)
    }

    /// The tenant's requests, newest first, and the total.
    ///
    /// # Errors
    ///
    /// When a query fails.
    pub async fn list<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        filter: &Filter,
        paging: &loco_rs::model::query::PaginationQuery,
    ) -> ModelResult<(Vec<Self>, u64)> {
        let mut query = Entity::find().filter(Column::TenantId.eq(tenant_id));
        if let Some(status) = &filter.status {
            query = query.filter(Column::Status.eq(status.as_str()));
        }
        if let Some(kind) = filter.document_type {
            query = query.filter(Column::DocumentType.eq(kind.as_str()));
        }
        if let Some(approver) = &filter.approvable_by {
            query = query
                .filter(Column::Status.eq(PENDING))
                .filter(Column::ApproverRoleId.is_in(approver.role_ids.iter().copied()))
                .filter(Column::RequestedBy.ne(approver.user_id));
        }
        let paginator = query
            .order_by_desc(Column::Id)
            .paginate(db, paging.page_size);
        let total = paginator.num_items().await?;
        let page = paginator.fetch_page(paging.page.saturating_sub(1)).await?;
        Ok((page, total))
    }

    async fn pending_for<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        kind: DocumentType,
        document_id: Uuid,
    ) -> ModelResult<Option<Self>> {
        Ok(Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::DocumentType.eq(kind.as_str()))
            .filter(Column::DocumentId.eq(document_id))
            .filter(Column::Status.eq(PENDING))
            .one(db)
            .await?)
    }

    /// Opens an approval request when the tenant's active rule of the document
    /// type covers the document. Idempotent per tenant, document type and
    /// document: while a request is pending, it is returned again and no
    /// second one is made. A document that was decided and comes back (a
    /// rejected one sent again, say) opens a new request.
    ///
    /// # Errors
    ///
    /// When a query fails.
    pub async fn request<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        new: NewRequest,
    ) -> ModelResult<Requested> {
        if let Some(open) =
            Self::pending_for(db, tenant_id, new.document_type, new.document_id).await?
        {
            return Ok(Requested::Pending(Box::new(open)));
        }
        let Some(rule) =
            approval_rules::Model::active_for(db, tenant_id, new.document_type).await?
        else {
            return Ok(Requested::NotRequired);
        };
        if !rule.requires(&new.amount, &new.currency) {
            return Ok(Requested::NotRequired);
        }
        let inserted = ActiveModel {
            tenant_id: ActiveValue::Set(tenant_id),
            rule_id: ActiveValue::Set(Some(rule.id)),
            document_type: ActiveValue::Set(new.document_type.as_str().to_string()),
            document_id: ActiveValue::Set(new.document_id),
            document_number: ActiveValue::Set(new.document_number.as_deref().and_then(note)),
            amount: ActiveValue::Set(new.amount),
            currency: ActiveValue::Set(new.currency),
            status: ActiveValue::Set(PENDING.to_string()),
            requested_by: ActiveValue::Set(new.requested_by),
            approver_role_id: ActiveValue::Set(rule.approver_role_id),
            ..Default::default()
        }
        .insert(db)
        .await;
        match inserted {
            Ok(created) => Ok(Requested::Pending(Box::new(created))),
            // A concurrent call opened it first.
            Err(err) if is_unique_violation(&err) => {
                Self::pending_for(db, tenant_id, new.document_type, new.document_id)
                    .await?
                    .map(|row| Requested::Pending(Box::new(row)))
                    .ok_or_else(|| ModelError::Any(err.into()))
            }
            Err(err) => Err(err.into()),
        }
    }

    /// The latest approval request of each of the documents, newest first. A
    /// document that never needed approval has none, so it is left out.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn latest_for_documents<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        document_type: DocumentType,
        document_ids: Vec<Uuid>,
    ) -> ModelResult<Vec<Self>> {
        if document_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::DocumentType.eq(document_type.as_str()))
            .filter(Column::DocumentId.is_in(document_ids))
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .all(db)
            .await?;
        // Newest first, so the first row seen for a document is its latest.
        let mut seen = std::collections::HashSet::new();
        Ok(rows
            .into_iter()
            .filter(|row| seen.insert(row.document_id))
            .collect())
    }

    /// Records an approver's decision on a pending request and queues
    /// `zerpto.iam.approval.decided`, in one transaction. The row is locked, so
    /// two approvers cannot both decide, and the event is published once.
    ///
    /// `actor_role_ids` are the roles the caller holds in the tenant.
    ///
    /// # Errors
    ///
    /// `Ok(Err(..))` says why it was refused; the outer error is a failed query.
    pub async fn decide(
        db: &DatabaseConnection,
        tenant_id: Uuid,
        api_id: &str,
        actor_id: Uuid,
        actor_role_ids: &[Uuid],
        decision: Decision,
    ) -> Outcome<Self> {
        let (status, reason, comment) = match decision {
            Decision::Approve { comment } => {
                let comment = comment.as_deref().and_then(note);
                if comment
                    .as_ref()
                    .is_some_and(|text| text.chars().count() > NOTE_MAX_LENGTH)
                {
                    return Ok(Err(ApprovalError::NoteTooLong));
                }
                (APPROVED, None, comment)
            }
            Decision::Reject { reason } => {
                let Some(reason) = note(&reason) else {
                    return Ok(Err(ApprovalError::ReasonRequired));
                };
                if reason.chars().count() > NOTE_MAX_LENGTH {
                    return Ok(Err(ApprovalError::NoteTooLong));
                }
                (REJECTED, Some(reason), None)
            }
        };
        let Some(id) = ApiIds::new(APPROVAL).parse(api_id) else {
            return Ok(Err(ApprovalError::NotFound));
        };
        let txn = db.begin().await?;
        let Some(request) = Entity::find()
            .filter(Column::Id.eq(id))
            .filter(Column::TenantId.eq(tenant_id))
            .lock_exclusive()
            .one(&txn)
            .await?
        else {
            return Ok(Err(ApprovalError::NotFound));
        };
        if request.status != PENDING {
            return Ok(Err(ApprovalError::AlreadyDecided));
        }
        if request.requested_by == actor_id {
            return Ok(Err(ApprovalError::SelfApproval));
        }
        if !actor_role_ids.contains(&request.approver_role_id) {
            return Ok(Err(ApprovalError::NotAnApprover));
        }
        let decided_at = Utc::now();
        let mut active = request.clone().into_active_model();
        active.status = ActiveValue::Set(status.to_string());
        active.decided_by = ActiveValue::Set(Some(actor_id));
        active.decided_at = ActiveValue::Set(Some(decided_at.into()));
        active.reason = ActiveValue::Set(reason.clone());
        active.comment = ActiveValue::Set(comment);
        let decided = active.update(&txn).await?;
        ApprovalDecided {
            tenant_id: plain(tenant_id),
            approval_id: plain(decided.id),
            document_type: decided.document_type.clone(),
            document_id: plain(decided.document_id),
            status: status.to_string(),
            decided_by: plain(actor_id),
            decided_at,
            reason,
        }
        .enqueue(&txn)
        .await?;
        txn.commit().await?;
        Ok(Ok(decided))
    }
}
