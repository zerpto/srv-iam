use loco_rs::testing::prelude::*;
use serde_json::Value;
use serial_test::serial;
use zerpto_iam::{
    app::App,
    models::users::{self, NewUser},
};

/// The key of `config/test.yaml`.
const KEY: &str = "test-testing-key";
const PATH: &str = "/v1/testing/iam/users";

async fn add_user(ctx: &loco_rs::app::AppContext, email: &str, verified: bool) {
    users::Model::create_with_password(
        &ctx.db,
        &NewUser {
            email,
            name: "Test User",
            password: "correct-horse-battery",
            email_verified: verified,
        },
    )
    .await
    .unwrap();
}

fn emails(body: &Value) -> Vec<&str> {
    body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["email"].as_str().unwrap())
        .collect()
}

#[tokio::test]
#[serial]
async fn a_missing_or_wrong_key_is_refused() {
    request::<App, _, _>(|request, _ctx| async move {
        assert_eq!(request.get(PATH).await.status_code(), 401);
        let wrong = request.get(PATH).add_header("x-testing-key", "wrong").await;
        assert_eq!(wrong.status_code(), 401);
        let empty = request.get(PATH).add_header("x-testing-key", "").await;
        assert_eq!(empty.status_code(), 401);
    })
    .await;
}

#[tokio::test]
#[serial]
async fn the_right_key_lists_only_verified_e2e_users() {
    request::<App, _, _>(|request, ctx| async move {
        add_user(&ctx, "e2e+verified1@zerpto.com", true).await;
        add_user(&ctx, "e2e+verified2@zerpto.my.id", true).await;
        add_user(&ctx, "e2e+unverified@zerpto.com", false).await;
        add_user(&ctx, "testing-verified@example.com", true).await;
        add_user(&ctx, "e2e+other@example.com", true).await;
        add_user(&ctx, "e2e+@zerpto.com", true).await;
        add_user(&ctx, "someone@zerpto.com", true).await;

        let response = request.get(PATH).add_header("x-testing-key", KEY).await;
        assert_eq!(response.status_code(), 200);
        let body: Value = response.json();

        let listed = emails(&body);
        assert!(listed.contains(&"e2e+verified1@zerpto.com"));
        assert!(listed.contains(&"e2e+verified2@zerpto.my.id"));
        for hidden in [
            "e2e+unverified@zerpto.com",
            "testing-verified@example.com",
            "e2e+other@example.com",
            "e2e+@zerpto.com",
            "someone@zerpto.com",
        ] {
            assert!(!listed.contains(&hidden), "{hidden} must not be listed");
        }

        let first = &body["data"][0];
        let mut keys: Vec<&str> = first
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["email", "email_verified_at", "name"]);

        assert_eq!(body["meta"]["limit"], 50);
        assert_eq!(body["meta"]["offset"], 0);
        assert_eq!(
            body["meta"]["count"].as_u64().unwrap(),
            body["data"].as_array().unwrap().len() as u64
        );
    })
    .await;
}

#[tokio::test]
#[serial]
async fn limit_and_offset_page_the_list() {
    request::<App, _, _>(|request, ctx| async move {
        for n in 0..3 {
            add_user(&ctx, &format!("e2e+page{n}@zerpto.com"), true).await;
        }

        let all: Value = request
            .get(PATH)
            .add_header("x-testing-key", KEY)
            .await
            .json();
        let total = all["meta"]["count"].as_u64().unwrap();
        assert!(total >= 3);

        let page = request
            .get(&format!("{PATH}?limit=1&offset=1"))
            .add_header("x-testing-key", KEY)
            .await;
        assert_eq!(page.status_code(), 200);
        let page: Value = page.json();
        assert_eq!(page["data"].as_array().unwrap().len(), 1);
        assert_eq!(page["data"][0]["email"], all["data"][1]["email"]);
        assert_eq!(page["meta"]["count"].as_u64().unwrap(), total);
        assert_eq!(page["meta"]["limit"], 1);
        assert_eq!(page["meta"]["offset"], 1);

        // The limit is held between 1 and 100.
        let high: Value = request
            .get(&format!("{PATH}?limit=1000"))
            .add_header("x-testing-key", KEY)
            .await
            .json();
        assert_eq!(high["meta"]["limit"], 100);
        let low: Value = request
            .get(&format!("{PATH}?limit=0"))
            .add_header("x-testing-key", KEY)
            .await
            .json();
        assert_eq!(low["meta"]["limit"], 1);
    })
    .await;
}

/// Puts an environment variable back when dropped, even if the test panics.
struct Restore(&'static str, Option<String>);

impl Drop for Restore {
    fn drop(&mut self) {
        match &self.1 {
            Some(value) => std::env::set_var(self.0, value),
            None => std::env::remove_var(self.0),
        }
    }
}

/// With `TESTING_ENABLED=false` the route group is not mounted at all, even
/// for the right key. Config reads the variable when the app boots, so the
/// test sets it before `request`.
///
/// Not yet run: it relies on `config/test.yaml` taking `TESTING_ENABLED` from
/// the process environment.
#[tokio::test]
#[serial]
async fn a_disabled_install_answers_404() {
    let _restore = Restore("TESTING_ENABLED", std::env::var("TESTING_ENABLED").ok());
    std::env::set_var("TESTING_ENABLED", "false");

    request::<App, _, _>(|request, _ctx| async move {
        let response = request.get(PATH).add_header("x-testing-key", KEY).await;
        assert_eq!(response.status_code(), 404);
        assert_eq!(request.get(PATH).await.status_code(), 404);
    })
    .await;
}
