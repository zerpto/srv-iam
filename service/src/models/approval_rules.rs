pub use super::_entities::approval_rules::{ActiveModel, Column, Entity, Model};
use loco_rs::prelude::*;
use sea_orm::{prelude::Decimal, PaginatorTrait, QueryOrder, SqlErr};
use uuid::Uuid;
use zerpto_core::http::ids::ApiIds;

use super::{document_type::DocumentType, roles};
use crate::http::ids::APPROVAL_RULE;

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

/// Why a rule could not be created, changed or removed.
#[derive(Debug, PartialEq, Eq)]
pub enum ApprovalRuleError {
    NotFound,
    /// The tenant already has an active rule for the document type.
    RuleExists,
    /// The approver role is not one the tenant can see.
    UnknownRole,
}

/// What `POST /v1/iam/approval-rules` creates.
#[derive(Debug)]
pub struct NewRule {
    pub document_type: DocumentType,
    pub threshold_amount: Decimal,
    /// The tenant's base currency.
    pub currency: String,
    /// API id (`rol-...`).
    pub approver_role_id: String,
    pub is_active: bool,
}

/// What `PATCH /v1/iam/approval-rules/{id}` changes; `None` leaves it alone.
#[derive(Debug, Default)]
pub struct RuleChanges {
    pub threshold_amount: Option<Decimal>,
    /// API id (`rol-...`).
    pub approver_role_id: Option<String>,
    pub is_active: Option<bool>,
}

type Outcome<T> = ModelResult<Result<T, ApprovalRuleError>>;

fn is_unique_violation(err: &DbErr) -> bool {
    matches!(err.sql_err(), Some(SqlErr::UniqueConstraintViolation(_)))
}

impl Model {
    /// The API id: `arl-<uuid>`.
    #[must_use]
    pub fn api_id(&self) -> String {
        ApiIds::new(APPROVAL_RULE).encode(&self.id)
    }

    /// The stored document type, when it is a known one.
    #[must_use]
    pub fn kind(&self) -> Option<DocumentType> {
        DocumentType::parse(&self.document_type)
    }

    /// Whether a document of `amount` in `currency` needs approval under this
    /// rule: at or above the threshold. A document in another currency cannot
    /// be compared, so it needs approval as the safe answer.
    #[must_use]
    pub fn requires(&self, amount: &Decimal, currency: &str) -> bool {
        self.currency != currency || *amount >= self.threshold_amount
    }

    /// A rule of the tenant by API id.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn find_in_tenant<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        api_id: &str,
    ) -> ModelResult<Option<Self>> {
        let Some(id) = ApiIds::new(APPROVAL_RULE).parse(api_id) else {
            return Ok(None);
        };
        Ok(Entity::find()
            .filter(Column::Id.eq(id))
            .filter(Column::TenantId.eq(tenant_id))
            .one(db)
            .await?)
    }

    /// The active rule of a document type, if the tenant has one.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn active_for<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        document_type: DocumentType,
    ) -> ModelResult<Option<Self>> {
        Ok(Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::DocumentType.eq(document_type.as_str()))
            .filter(Column::IsActive.eq(true))
            .one(db)
            .await?)
    }

    /// The tenant's rules, newest first, and the total. `document_type` keeps
    /// only that type.
    ///
    /// # Errors
    ///
    /// When a query fails.
    pub async fn list<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        document_type: Option<DocumentType>,
        paging: &loco_rs::model::query::PaginationQuery,
    ) -> ModelResult<(Vec<Self>, u64)> {
        let mut query = Entity::find().filter(Column::TenantId.eq(tenant_id));
        if let Some(kind) = document_type {
            query = query.filter(Column::DocumentType.eq(kind.as_str()));
        }
        let paginator = query
            .order_by_desc(Column::Id)
            .paginate(db, paging.page_size);
        let total = paginator.num_items().await?;
        let page = paginator.fetch_page(paging.page.saturating_sub(1)).await?;
        Ok((page, total))
    }

    /// Makes a rule.
    ///
    /// # Errors
    ///
    /// `Ok(Err(..))` says why it was refused; the outer error is a failed query.
    pub async fn create<C: ConnectionTrait>(
        db: &C,
        tenant_id: Uuid,
        new: NewRule,
    ) -> Outcome<Self> {
        let Some(role) = roles::Model::find_visible(db, tenant_id, &new.approver_role_id).await?
        else {
            return Ok(Err(ApprovalRuleError::UnknownRole));
        };
        if new.is_active
            && Self::active_for(db, tenant_id, new.document_type)
                .await?
                .is_some()
        {
            return Ok(Err(ApprovalRuleError::RuleExists));
        }
        let inserted = ActiveModel {
            tenant_id: ActiveValue::Set(tenant_id),
            document_type: ActiveValue::Set(new.document_type.as_str().to_string()),
            threshold_amount: ActiveValue::Set(new.threshold_amount),
            currency: ActiveValue::Set(new.currency),
            approver_role_id: ActiveValue::Set(role.id),
            is_active: ActiveValue::Set(new.is_active),
            ..Default::default()
        }
        .insert(db)
        .await;
        match inserted {
            Ok(created) => Ok(Ok(created)),
            Err(err) if is_unique_violation(&err) => Ok(Err(ApprovalRuleError::RuleExists)),
            Err(err) => Err(err.into()),
        }
    }

    /// Changes the fields in `changes`.
    ///
    /// # Errors
    ///
    /// `Ok(Err(..))` says why it was refused; the outer error is a failed query.
    pub async fn change<C: ConnectionTrait>(self, db: &C, changes: RuleChanges) -> Outcome<Self> {
        let mut active = self.clone().into_active_model();
        if let Some(threshold) = changes.threshold_amount {
            active.threshold_amount = ActiveValue::Set(threshold);
        }
        if let Some(api_id) = &changes.approver_role_id {
            let Some(role) = roles::Model::find_visible(db, self.tenant_id, api_id).await? else {
                return Ok(Err(ApprovalRuleError::UnknownRole));
            };
            active.approver_role_id = ActiveValue::Set(role.id);
        }
        if let Some(is_active) = changes.is_active {
            if is_active && !self.is_active {
                if let Some(kind) = self.kind() {
                    let other = Self::active_for(db, self.tenant_id, kind).await?;
                    if other.is_some_and(|rule| rule.id != self.id) {
                        return Ok(Err(ApprovalRuleError::RuleExists));
                    }
                }
            }
            active.is_active = ActiveValue::Set(is_active);
        }
        match active.update(db).await {
            Ok(rule) => Ok(Ok(rule)),
            Err(err) if is_unique_violation(&err) => Ok(Err(ApprovalRuleError::RuleExists)),
            Err(err) => Err(err.into()),
        }
    }

    /// Removes the rule. Pending requests made under it stay open.
    ///
    /// # Errors
    ///
    /// When the delete fails.
    pub async fn remove<C: ConnectionTrait>(self, db: &C) -> ModelResult<()> {
        self.delete(db).await?;
        Ok(())
    }

    /// Whether any rule of the tenant names the role as its approver.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub async fn role_in_use<C: ConnectionTrait>(db: &C, role_id: Uuid) -> ModelResult<bool> {
        Ok(Entity::find()
            .filter(Column::ApproverRoleId.eq(role_id))
            .count(db)
            .await?
            > 0)
    }
}
