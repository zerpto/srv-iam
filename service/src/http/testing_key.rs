//! The testing key (`X-Testing-Key`) that guards the test-only `/v1/testing`
//! endpoints. They are only mounted when `settings.testing.enabled` is true.

use std::future::{self, Future};

use axum::{extract::FromRequestParts, http::request::Parts};
use loco_rs::app::AppContext;
use sha2::{Digest, Sha256};
use zerpto_core::http::problem::Problem;

use crate::settings::Settings;

const HEADER: &str = "x-testing-key";

fn unauthorized() -> Problem {
    Problem::unauthorized("invalid_testing_key", "Missing or invalid testing key.")
}

/// A request that carries the configured testing key.
#[derive(Debug)]
pub struct TestingOperator;

fn check(parts: &Parts, ctx: &AppContext) -> Result<TestingOperator, Problem> {
    let sent = parts.headers.get(HEADER).ok_or_else(unauthorized)?;
    let expected = Settings::load(ctx)?.testing.api_key;
    // An installation without a key refuses everyone. Digests are compared so
    // the time taken says nothing about the key.
    if expected.is_empty() || Sha256::digest(sent.as_bytes()) != Sha256::digest(expected.as_bytes())
    {
        return Err(unauthorized());
    }
    Ok(TestingOperator)
}

impl FromRequestParts<AppContext> for TestingOperator {
    type Rejection = Problem;

    fn from_request_parts(
        parts: &mut Parts,
        ctx: &AppContext,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        future::ready(check(parts, ctx))
    }
}
