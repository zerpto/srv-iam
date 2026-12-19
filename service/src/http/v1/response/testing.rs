use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::models::users;

/// A verified end-to-end test user as the test-only endpoint shows it: no id, no password.
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct TestingUser {
    pub email: String,
    pub name: String,
    /// RFC 3339.
    pub email_verified_at: String,
}

impl From<&users::Model> for TestingUser {
    fn from(user: &users::Model) -> Self {
        Self {
            email: user.email.clone(),
            name: user.name.clone(),
            email_verified_at: user
                .email_verified_at
                .map(|at| at.to_rfc3339())
                .unwrap_or_default(),
        }
    }
}

/// `meta` of the testing users list: the total of verified end-to-end test users and the
/// window that was applied.
#[derive(Debug, Serialize, Deserialize, TS)]
pub struct TestingUsersMeta {
    pub count: u64,
    pub limit: u64,
    pub offset: u64,
}
