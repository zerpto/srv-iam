use loco_rs::testing::prelude::*;
use serde_json::json;
use serial_test::serial;
use zerpto_iam::app::App;

const RULE: &str = "arl-0191a8c2-7b3e-7c1d-9a52-4f6e8d2b1c07";
const APPROVAL: &str = "apr-0191a8c2-7b3e-7c1d-9a52-4f6e8d2b1c07";

#[tokio::test]
#[serial]
async fn approval_endpoints_need_a_token() {
    request::<App, _, _>(|request, _ctx| async move {
        assert_eq!(
            request.get("/v1/iam/approval-rules").await.status_code(),
            401
        );
        let create = request
            .post("/v1/iam/approval-rules")
            .json(&json!({
                "document_type": "purchase_order",
                "threshold_amount": "1000000.00",
                "approver_role_id": "rol-0191a8c2-7b3e-7c1d-9a52-4f6e8d2b1c07"
            }))
            .await;
        assert_eq!(create.status_code(), 401);
        assert_eq!(
            request
                .get(&format!("/v1/iam/approval-rules/{RULE}"))
                .await
                .status_code(),
            401
        );
        let update = request
            .patch(&format!("/v1/iam/approval-rules/{RULE}"))
            .json(&json!({"is_active": false}))
            .await;
        assert_eq!(update.status_code(), 401);
        assert_eq!(
            request
                .delete(&format!("/v1/iam/approval-rules/{RULE}"))
                .await
                .status_code(),
            401
        );
        assert_eq!(request.get("/v1/iam/approvals").await.status_code(), 401);
        let approve = request
            .post(&format!("/v1/iam/approvals/{APPROVAL}/approve"))
            .json(&json!({}))
            .await;
        assert_eq!(approve.status_code(), 401);
        let reject = request
            .post(&format!("/v1/iam/approvals/{APPROVAL}/reject"))
            .json(&json!({"reason": "No."}))
            .await;
        assert_eq!(reject.status_code(), 401);
    })
    .await;
}
