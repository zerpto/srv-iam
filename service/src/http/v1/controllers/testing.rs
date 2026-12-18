use axum::{extract::Query, http::StatusCode};
use loco_rs::prelude::*;
use serde::Deserialize;
use zerpto_core::{helpers::json, http::problem::ApiResult};

use crate::{
    http::{
        testing_key::TestingOperator,
        v1::response::testing::{TestingUser, TestingUsersMeta},
    },
    models::users,
};

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 100;

#[derive(Debug, Deserialize)]
pub struct UsersQuery {
    pub limit: Option<u64>,
    pub offset: Option<u64>,
}

/// `GET /v1/testing/iam/users`: the end-to-end test users with a verified email.
///
/// Only emails like `e2e+<random>@zerpto.com` or `@zerpto.my.id` count
/// (`users::E2E_EMAIL_PATTERNS`). Needs `X-Testing-Key`; only mounted when
/// testing is enabled.
///
/// # Errors
///
/// `401` without the right key; a database failure is a `500`.
#[debug_handler]
pub async fn users(
    _operator: TestingOperator,
    State(ctx): State<AppContext>,
    Query(query): Query<UsersQuery>,
) -> ApiResult {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = query.offset.unwrap_or(0);
    let count = users::Model::count_e2e(&ctx.db).await?;
    let rows = users::Model::list_e2e(&ctx.db, limit, offset).await?;
    Ok(json(
        StatusCode::OK,
        rows.iter().map(TestingUser::from).collect::<Vec<_>>(),
        TestingUsersMeta {
            count,
            limit,
            offset,
        },
    ))
}
