use loco_rs::{app::AppContext, testing::prelude::*};
use sea_orm::{prelude::Decimal, ActiveModelTrait, ActiveValue};
use serde_json::json;
use serial_test::serial;
use tonic::{Code, Request};
use uuid::Uuid;
use zerpto_iam::{
    app::App,
    grpc::approvals::ApprovalsService,
    models::{
        approval_rules::{self, NewRule},
        approvals::{self, Decision},
        document_type::DocumentType,
        roles, tenants,
    },
};
use zerpto_proto::iam::v1::{
    approvals_server::Approvals, DocumentType as ProtoDocumentType, Outcome,
    RequestApprovalRequest, RequestApprovalResponse,
};

/// A tenant with an active purchase-order rule at `threshold`.
async fn tenant_with_rule(ctx: &AppContext, threshold: &str) -> Uuid {
    tenant_and_role(ctx, threshold).await.0
}

/// As [`tenant_with_rule`], with the approver role's id too.
async fn tenant_and_role(ctx: &AppContext, threshold: &str) -> (Uuid, Uuid) {
    let tenant = tenants::ActiveModel {
        key: ActiveValue::set("acme".to_string()),
        name: ActiveValue::set("Acme".to_string()),
        base_currency: ActiveValue::set(Some("IDR".to_string())),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await
    .unwrap();
    let role = roles::ActiveModel {
        tenant_id: ActiveValue::set(Some(tenant.id)),
        name: ActiveValue::set("Approver".to_string()),
        role_type: ActiveValue::set(roles::CUSTOM.to_string()),
        permissions: ActiveValue::set(json!([])),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await
    .unwrap();
    approval_rules::Model::create(
        &ctx.db,
        tenant.id,
        NewRule {
            document_type: DocumentType::PurchaseOrder,
            threshold_amount: threshold.parse::<Decimal>().unwrap(),
            currency: "IDR".to_string(),
            approver_role_id: role.api_id(),
            is_active: true,
        },
    )
    .await
    .unwrap()
    .unwrap();
    (tenant.id, role.id)
}

fn ask(tenant_id: Uuid, document_id: Uuid, amount: &str) -> RequestApprovalRequest {
    RequestApprovalRequest {
        tenant_id: tenant_id.to_string(),
        document_type: ProtoDocumentType::PurchaseOrder as i32,
        document_id: document_id.to_string(),
        document_number: "PO-000123".to_string(),
        amount: amount.to_string(),
        currency: "IDR".to_string(),
        requested_by: Uuid::now_v7().to_string(),
    }
}

async fn call(
    ctx: &AppContext,
    request: RequestApprovalRequest,
) -> Result<RequestApprovalResponse, tonic::Status> {
    ApprovalsService { db: ctx.db.clone() }
        .request_approval(Request::new(request))
        .await
        .map(tonic::Response::into_inner)
}

#[tokio::test]
#[serial]
async fn a_tenant_without_a_rule_needs_no_approval() {
    let boot = boot_test::<App>().await.unwrap();
    let response = call(
        &boot.app_context,
        ask(Uuid::now_v7(), Uuid::now_v7(), "9999999"),
    )
    .await
    .unwrap();
    assert_eq!(response.outcome, Outcome::NotRequired as i32);
    assert_eq!(response.approval_id, None);
}

#[tokio::test]
#[serial]
async fn below_the_threshold_needs_no_approval() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let tenant_id = tenant_with_rule(ctx, "1000000").await;
    let response = call(ctx, ask(tenant_id, Uuid::now_v7(), "999999.99"))
        .await
        .unwrap();
    assert_eq!(response.outcome, Outcome::NotRequired as i32);
    assert_eq!(response.approval_id, None);
}

#[tokio::test]
#[serial]
async fn at_the_threshold_is_pending_and_idempotent() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let tenant_id = tenant_with_rule(ctx, "1000000").await;
    let document_id = Uuid::now_v7();
    let first = call(ctx, ask(tenant_id, document_id, "1000000.00"))
        .await
        .unwrap();
    assert_eq!(first.outcome, Outcome::Pending as i32);
    let approval_id = first.approval_id.expect("an approval id");
    assert!(Uuid::parse_str(&approval_id).is_ok());

    let second = call(ctx, ask(tenant_id, document_id, "1000000.00"))
        .await
        .unwrap();
    assert_eq!(second.outcome, Outcome::Pending as i32);
    assert_eq!(second.approval_id.as_deref(), Some(approval_id.as_str()));
}

#[tokio::test]
#[serial]
async fn bad_arguments_are_invalid_argument() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let tenant_id = Uuid::now_v7();
    let document_id = Uuid::now_v7();

    let mut prefixed = ask(tenant_id, document_id, "10");
    prefixed.tenant_id = format!("ten-{tenant_id}");
    let mut bad_document = ask(tenant_id, document_id, "10");
    bad_document.document_id = "nope".to_string();
    let mut bad_requester = ask(tenant_id, document_id, "10");
    bad_requester.requested_by = String::new();
    let mut unspecified = ask(tenant_id, document_id, "10");
    unspecified.document_type = ProtoDocumentType::Unspecified as i32;
    let mut unknown = ask(tenant_id, document_id, "10");
    unknown.document_type = 99;
    let mut currency = ask(tenant_id, document_id, "10");
    currency.currency = "idr".to_string();

    let mut requests = vec![
        prefixed,
        bad_document,
        bad_requester,
        unspecified,
        unknown,
        currency,
    ];
    for amount in ["", "abc", "-5", "1,000.00", "1e3", "1.23456", ".5"] {
        requests.push(ask(tenant_id, document_id, amount));
    }
    for request in requests {
        let status = call(ctx, request).await.unwrap_err();
        assert_eq!(status.code(), Code::InvalidArgument);
    }
}

#[tokio::test]
#[serial]
async fn a_rejected_document_sent_again_opens_a_new_request() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let (tenant_id, role_id) = tenant_and_role(ctx, "1000").await;
    let document_id = Uuid::now_v7();
    let first = call(ctx, ask(tenant_id, document_id, "5000"))
        .await
        .unwrap();
    let first_id = first.approval_id.expect("an approval id");

    let open = approvals::Model::find_in_tenant(&ctx.db, tenant_id, &format!("apr-{first_id}"))
        .await
        .unwrap()
        .unwrap();
    approvals::Model::decide(
        &ctx.db,
        tenant_id,
        &open.api_id(),
        Uuid::now_v7(),
        &[role_id],
        Decision::Reject {
            reason: "Fix the quantities.".to_string(),
        },
    )
    .await
    .unwrap()
    .unwrap();

    let again = call(ctx, ask(tenant_id, document_id, "5000"))
        .await
        .unwrap();
    assert_eq!(again.outcome, Outcome::Pending as i32);
    let new_id = again.approval_id.expect("an approval id");
    assert_ne!(new_id, first_id);
    let same = call(ctx, ask(tenant_id, document_id, "5000"))
        .await
        .unwrap();
    assert_eq!(same.approval_id.as_deref(), Some(new_id.as_str()));
}
