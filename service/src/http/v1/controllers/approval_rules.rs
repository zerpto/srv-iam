use axum::http::{HeaderMap, StatusCode, Uri};
use loco_rs::{controller::views::pagination::PagerMeta, prelude::*};
use serde::Deserialize;
use uuid::Uuid;
use zerpto_core::{
    helpers::json,
    http::{
        envelope::{EmptyMeta, PageListMeta, PagePagination},
        idempotency::IdempotencyKey,
        paging::Paging,
        problem::{ApiResult, Problem},
    },
    validation::ValidatedJson,
};

use crate::{
    http::{
        auth_session::AuthSession,
        v1::{
            requests::approvals::{
                document_type, CreateApprovalRuleRequest, UpdateApprovalRuleRequest,
            },
            response::approvals::ApprovalRule,
        },
    },
    models::approval_rules::{self, ApprovalRuleError},
};

const READ: [&str; 2] = [
    "zerpto.iam.approval-rules.read",
    "zerpto.iam.approval-rules.manage",
];
const MANAGE: [&str; 1] = ["zerpto.iam.approval-rules.manage"];

fn rule_problem(err: &ApprovalRuleError) -> Problem {
    match err {
        ApprovalRuleError::NotFound => Problem::not_found("No such approval rule."),
        ApprovalRuleError::RuleExists => Problem::conflict(
            "rule_exists",
            "This document type already has an active approval rule. Change or deactivate it first.",
        )
        .field("document_type"),
        ApprovalRuleError::UnknownRole => Problem::unprocessable(
            "unknown_role",
            "`approver_role_id` is not a role of this company. See GET /v1/iam/roles.",
        )
        .field("approver_role_id"),
    }
}

async fn find(
    ctx: &AppContext,
    tenant_id: Uuid,
    id: &str,
) -> Result<approval_rules::Model, Problem> {
    approval_rules::Model::find_in_tenant(&ctx.db, tenant_id, id)
        .await?
        .ok_or_else(|| rule_problem(&ApprovalRuleError::NotFound))
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    document_type: Option<String>,
}

/// `GET /v1/iam/approval-rules`
///
/// # Errors
///
/// `400` for an unknown `document_type` or invalid paging, and `403` without
/// the permission to read approval rules.
#[debug_handler]
pub async fn list(
    State(ctx): State<AppContext>,
    session: AuthSession,
    uri: Uri,
    Query(query): Query<ListQuery>,
    Query(paging): Query<Paging>,
) -> ApiResult {
    let access = session.authorize(&ctx, &READ).await?;
    let pagination = paging.resolve()?;
    let kind = query
        .document_type
        .as_deref()
        .map(|text| {
            document_type(text).map_err(|_| {
                Problem::bad_request(
                    "invalid_document_type",
                    "`document_type` must be `purchase_order`, `ap_invoice` or `ap_payment`.",
                )
                .field("document_type")
            })
        })
        .transpose()?;
    let (page, total_items) =
        approval_rules::Model::list(&ctx.db, access.tenant_id(), kind, &pagination).await?;
    let meta = PagerMeta {
        page: pagination.page,
        page_size: pagination.page_size,
        total_pages: total_items.div_ceil(pagination.page_size),
        total_items,
    };
    Ok(json(
        StatusCode::OK,
        page.into_iter().map(ApprovalRule::from).collect::<Vec<_>>(),
        PageListMeta {
            pagination: PagePagination::new(&meta, &uri),
        },
    ))
}

/// `POST /v1/iam/approval-rules`. With an `Idempotency-Key`, a retry returns
/// the same rule.
///
/// # Errors
///
/// `403` without the permission to manage approval rules, `409 rule_exists`
/// when the document type has an active rule, and `422` for an unknown role,
/// document type or threshold.
#[debug_handler]
pub async fn create(
    State(ctx): State<AppContext>,
    session: AuthSession,
    headers: HeaderMap,
    ValidatedJson(req): ValidatedJson<CreateApprovalRuleRequest>,
) -> ApiResult {
    let access = session.authorize(&ctx, &MANAGE).await?;
    let new = req.into_domain(access.scope.tenant.base_currency_or_default())?;

    let key = IdempotencyKey::from_headers(
        &headers,
        "iam.approval-rules",
        &access.tenant_id().to_string(),
    )?;
    if let Some(key) = &key {
        if let Some(id) = key.recall(&ctx).await? {
            if let Ok(rule) = find(&ctx, access.tenant_id(), &id).await {
                return Ok(json(
                    StatusCode::CREATED,
                    ApprovalRule::from(rule),
                    EmptyMeta::default(),
                ));
            }
        }
    }
    let rule = approval_rules::Model::create(&ctx.db, access.tenant_id(), new)
        .await?
        .map_err(|err| rule_problem(&err))?;
    if let Some(key) = &key {
        key.remember(&ctx, &rule.api_id()).await?;
    }
    Ok(json(
        StatusCode::CREATED,
        ApprovalRule::from(rule),
        EmptyMeta::default(),
    ))
}

/// `GET /v1/iam/approval-rules/{id}`
///
/// # Errors
///
/// `403` without the permission to read approval rules, and `404` for an
/// unknown rule.
#[debug_handler]
pub async fn show(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
) -> ApiResult {
    let access = session.authorize(&ctx, &READ).await?;
    let rule = find(&ctx, access.tenant_id(), &id).await?;
    Ok(json(
        StatusCode::OK,
        ApprovalRule::from(rule),
        EmptyMeta::default(),
    ))
}

/// `PATCH /v1/iam/approval-rules/{id}`
///
/// # Errors
///
/// `403` without the permission to manage approval rules, `404` for an unknown
/// rule, `409 rule_exists` when activating one beside another active rule, and
/// `422` for an unknown role or a bad threshold.
#[debug_handler]
pub async fn update(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
    ValidatedJson(req): ValidatedJson<UpdateApprovalRuleRequest>,
) -> ApiResult {
    let access = session.authorize(&ctx, &MANAGE).await?;
    let changes = req.into_changes()?;
    let rule = find(&ctx, access.tenant_id(), &id).await?;
    let rule = rule
        .change(&ctx.db, changes)
        .await?
        .map_err(|err| rule_problem(&err))?;
    Ok(json(
        StatusCode::OK,
        ApprovalRule::from(rule),
        EmptyMeta::default(),
    ))
}

/// `DELETE /v1/iam/approval-rules/{id}`. Requests already open stay open.
///
/// # Errors
///
/// `403` without the permission to manage approval rules, and `404` for an
/// unknown rule.
#[debug_handler]
pub async fn remove(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
) -> ApiResult {
    let access = session.authorize(&ctx, &MANAGE).await?;
    find(&ctx, access.tenant_id(), &id)
        .await?
        .remove(&ctx.db)
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
