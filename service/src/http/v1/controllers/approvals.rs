use axum::http::{StatusCode, Uri};
use loco_rs::{controller::views::pagination::PagerMeta, prelude::*};
use serde::Deserialize;
use zerpto_core::{
    helpers::json,
    http::{
        envelope::{EmptyMeta, PageListMeta, PagePagination},
        paging::Paging,
        problem::{ApiResult, Problem},
    },
    validation::ValidatedJson,
};

use crate::{
    http::{
        auth_session::{Access, AuthSession},
        v1::{
            requests::approvals::{document_type, ApproveRequest, RejectRequest},
            response::approvals::Approval,
        },
    },
    models::approvals::{
        self, ApprovalError, Approver, Decision, Filter, APPROVED, PENDING, REJECTED,
    },
};

fn approval_problem(err: &ApprovalError) -> Problem {
    match err {
        ApprovalError::NotFound => Problem::not_found("No such approval request."),
        ApprovalError::AlreadyDecided => Problem::conflict(
            "already_decided",
            "This request was already approved or rejected.",
        ),
        ApprovalError::SelfApproval => Problem::forbidden(
            "self_approval",
            "You cannot decide a request you made yourself.",
        ),
        ApprovalError::NotAnApprover => Problem::forbidden(
            "not_an_approver",
            "You do not hold the role that may decide this request.",
        ),
        ApprovalError::ReasonRequired => Problem::unprocessable(
            "reason_required",
            "Say why you reject the request in `reason`.",
        )
        .field("reason"),
        ApprovalError::NoteTooLong => Problem::unprocessable(
            "note_too_long",
            "`reason` and `comment` can be at most 1000 characters.",
        ),
    }
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    status: Option<String>,
    mine: Option<bool>,
    document_type: Option<String>,
}

fn bad_query(field: &'static str, message: &'static str) -> Problem {
    Problem::bad_request("invalid_query", message).field(field)
}

fn approver(access: &Access) -> Approver {
    Approver {
        user_id: access.user.id,
        role_ids: access.scope.roles.iter().map(|role| role.id).collect(),
    }
}

/// `GET /v1/iam/approvals`: the company's approval requests, newest first.
/// `mine=true` keeps the pending ones the caller can approve. Any member of
/// the company may list them.
///
/// # Errors
///
/// `400` for an unknown `status` or `document_type` or invalid paging.
#[debug_handler]
pub async fn list(
    State(ctx): State<AppContext>,
    session: AuthSession,
    uri: Uri,
    Query(query): Query<ListQuery>,
    Query(paging): Query<Paging>,
) -> ApiResult {
    let access = session.access(&ctx).await?;
    let pagination = paging.resolve()?;
    if let Some(status) = &query.status {
        if ![PENDING, APPROVED, REJECTED].contains(&status.as_str()) {
            return Err(bad_query(
                "status",
                "`status` must be `pending`, `approved` or `rejected`.",
            ));
        }
    }
    let document_type = query
        .document_type
        .as_deref()
        .map(|text| {
            document_type(text).map_err(|_| {
                bad_query(
                    "document_type",
                    "`document_type` must be `purchase_order`, `ap_invoice` or `ap_payment`.",
                )
            })
        })
        .transpose()?;
    let filter = Filter {
        status: query.status,
        document_type,
        approvable_by: query.mine.unwrap_or(false).then(|| approver(&access)),
    };
    let (page, total_items) =
        approvals::Model::list(&ctx.db, access.tenant_id(), &filter, &pagination).await?;
    let meta = PagerMeta {
        page: pagination.page,
        page_size: pagination.page_size,
        total_pages: total_items.div_ceil(pagination.page_size),
        total_items,
    };
    Ok(json(
        StatusCode::OK,
        page.into_iter().map(Approval::from).collect::<Vec<_>>(),
        PageListMeta {
            pagination: PagePagination::new(&meta, &uri),
        },
    ))
}

async fn decide(
    ctx: &AppContext,
    session: &AuthSession,
    id: &str,
    decision: Decision,
) -> ApiResult {
    let access = session.access(ctx).await?;
    let approval = approvals::Model::decide(
        &ctx.db,
        access.tenant_id(),
        id,
        access.user.id,
        &approver(&access).role_ids,
        decision,
    )
    .await?
    .map_err(|err| approval_problem(&err))?;
    Ok(json(
        StatusCode::OK,
        Approval::from(approval),
        EmptyMeta::default(),
    ))
}

/// `POST /v1/iam/approvals/{id}/approve`. Decided once, so a retry gets
/// `409 already_decided`.
///
/// # Errors
///
/// `404` for an unknown request, `403 self_approval` for the requester,
/// `403 not_an_approver` without the approver role, and `409 already_decided`.
#[debug_handler]
pub async fn approve(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
    ValidatedJson(req): ValidatedJson<ApproveRequest>,
) -> ApiResult {
    decide(
        &ctx,
        &session,
        &id,
        Decision::Approve {
            comment: req.comment,
        },
    )
    .await
}

/// `POST /v1/iam/approvals/{id}/reject`. The reason is required.
///
/// # Errors
///
/// As [`approve`], and `422` without a `reason`.
#[debug_handler]
pub async fn reject(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
    ValidatedJson(req): ValidatedJson<RejectRequest>,
) -> ApiResult {
    decide(&ctx, &session, &id, Decision::Reject { reason: req.reason }).await
}
