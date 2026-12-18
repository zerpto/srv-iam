use loco_rs::testing::prelude::*;
use sea_orm::{
    prelude::Decimal, ActiveModelTrait, ActiveValue, ColumnTrait, DatabaseConnection, EntityTrait,
    QueryFilter,
};
use serde_json::json;
use serial_test::serial;
use uuid::Uuid;
use zerpto_iam::{
    app::App,
    events::approval_decided::SUBJECT,
    models::{
        _entities::outbox_events,
        approval_rules::{self, ApprovalRuleError, NewRule, RuleChanges},
        approvals::{
            self, ApprovalError, Approver, Decision, Filter, NewRequest, Requested, APPROVED,
            PENDING, REJECTED,
        },
        document_type::DocumentType,
        roles, tenants,
    },
};

fn amount(text: &str) -> Decimal {
    text.parse().unwrap()
}

async fn tenant(db: &DatabaseConnection, key: &str) -> tenants::Model {
    tenants::ActiveModel {
        key: ActiveValue::set(key.to_string()),
        name: ActiveValue::set(key.to_string()),
        base_currency: ActiveValue::set(Some("IDR".to_string())),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

async fn role(db: &DatabaseConnection, tenant_id: Uuid, name: &str) -> roles::Model {
    roles::ActiveModel {
        tenant_id: ActiveValue::set(Some(tenant_id)),
        name: ActiveValue::set(name.to_string()),
        role_type: ActiveValue::set(roles::CUSTOM.to_string()),
        permissions: ActiveValue::set(json!([])),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

fn new_rule(role: &roles::Model, threshold: &str) -> NewRule {
    NewRule {
        document_type: DocumentType::PurchaseOrder,
        threshold_amount: amount(threshold),
        currency: "IDR".to_string(),
        approver_role_id: role.api_id(),
        is_active: true,
    }
}

fn request(document_id: Uuid, total: &str, requested_by: Uuid) -> NewRequest {
    NewRequest {
        document_type: DocumentType::PurchaseOrder,
        document_id,
        document_number: Some("PO-000123".to_string()),
        amount: amount(total),
        currency: "IDR".to_string(),
        requested_by,
    }
}

async fn pending(db: &DatabaseConnection, tenant_id: Uuid, input: NewRequest) -> approvals::Model {
    match approvals::Model::request(db, tenant_id, input)
        .await
        .unwrap()
    {
        Requested::Pending(approval) => *approval,
        Requested::NotRequired => panic!("expected a pending approval"),
    }
}

#[tokio::test]
#[serial]
async fn one_active_rule_per_document_type() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let approver = role(db, tenant.id, "Approver").await;

    let first = approval_rules::Model::create(db, tenant.id, new_rule(&approver, "1000000"))
        .await
        .unwrap()
        .unwrap();
    assert!(first.is_active);
    let second = approval_rules::Model::create(db, tenant.id, new_rule(&approver, "2000000"))
        .await
        .unwrap();
    assert_eq!(second.unwrap_err(), ApprovalRuleError::RuleExists);

    let mut inactive = new_rule(&approver, "2000000");
    inactive.is_active = false;
    let spare = approval_rules::Model::create(db, tenant.id, inactive)
        .await
        .unwrap()
        .unwrap();
    let activated = spare
        .change(
            db,
            RuleChanges {
                is_active: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(activated.unwrap_err(), ApprovalRuleError::RuleExists);
}

#[tokio::test]
#[serial]
async fn a_rule_needs_a_role_of_the_tenant() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let acme = tenant(db, "acme").await;
    let other = tenant(db, "other").await;
    let foreign = role(db, other.id, "Foreign").await;
    let created = approval_rules::Model::create(db, acme.id, new_rule(&foreign, "1000"))
        .await
        .unwrap();
    assert_eq!(created.unwrap_err(), ApprovalRuleError::UnknownRole);
}

#[tokio::test]
#[serial]
async fn a_role_a_rule_uses_cannot_be_deleted() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let approver = role(db, tenant.id, "Approver").await;
    let rule = approval_rules::Model::create(db, tenant.id, new_rule(&approver, "1000"))
        .await
        .unwrap()
        .unwrap();
    let refused = approver.clone().delete_custom(db, tenant.id).await.unwrap();
    assert_eq!(refused.unwrap_err(), roles::RoleError::InUse);
    rule.remove(db).await.unwrap();
    approver
        .delete_custom(db, tenant.id)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
#[serial]
async fn no_rule_or_a_small_amount_needs_no_approval() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let requester = Uuid::now_v7();

    let none =
        approvals::Model::request(db, tenant.id, request(Uuid::now_v7(), "5000000", requester))
            .await
            .unwrap();
    assert!(matches!(none, Requested::NotRequired));

    let approver = role(db, tenant.id, "Approver").await;
    approval_rules::Model::create(db, tenant.id, new_rule(&approver, "1000000"))
        .await
        .unwrap()
        .unwrap();
    let below = approvals::Model::request(
        db,
        tenant.id,
        request(Uuid::now_v7(), "999999.99", requester),
    )
    .await
    .unwrap();
    assert!(matches!(below, Requested::NotRequired));
    let at =
        approvals::Model::request(db, tenant.id, request(Uuid::now_v7(), "1000000", requester))
            .await
            .unwrap();
    assert!(matches!(at, Requested::Pending(_)));
}

#[tokio::test]
#[serial]
async fn requesting_twice_returns_the_same_pending_request() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let approver = role(db, tenant.id, "Approver").await;
    approval_rules::Model::create(db, tenant.id, new_rule(&approver, "1000"))
        .await
        .unwrap()
        .unwrap();
    let document = Uuid::now_v7();
    let first = pending(db, tenant.id, request(document, "5000", Uuid::now_v7())).await;
    let again = pending(db, tenant.id, request(document, "5000", Uuid::now_v7())).await;
    assert_eq!(first.id, again.id);
    assert_eq!(first.status, PENDING);
    assert_eq!(first.approver_role_id, approver.id);
}

#[tokio::test]
#[serial]
async fn approving_records_the_decision_and_one_event() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let approver_role = role(db, tenant.id, "Approver").await;
    approval_rules::Model::create(db, tenant.id, new_rule(&approver_role, "1000"))
        .await
        .unwrap()
        .unwrap();
    let requester = Uuid::now_v7();
    let approver = Uuid::now_v7();
    let document = Uuid::now_v7();
    let open = pending(db, tenant.id, request(document, "5000", requester)).await;

    let decided = approvals::Model::decide(
        db,
        tenant.id,
        &open.api_id(),
        approver,
        &[approver_role.id],
        Decision::Approve {
            comment: Some("Fine.".to_string()),
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(decided.status, APPROVED);
    assert_eq!(decided.decided_by, Some(approver));
    assert!(decided.decided_at.is_some());

    let events = outbox_events::Entity::find()
        .filter(outbox_events::Column::Subject.eq(SUBJECT))
        .all(db)
        .await
        .unwrap();
    assert_eq!(events.len(), 1);
    let payload = &events[0].payload;
    assert_eq!(payload["type"], "approval.decided");
    assert_eq!(payload["tenant_id"], tenant.id.to_string());
    assert_eq!(payload["data"]["approval_id"], open.id.to_string());
    assert_eq!(payload["data"]["document_type"], "purchase_order");
    assert_eq!(payload["data"]["document_id"], document.to_string());
    assert_eq!(payload["data"]["status"], "approved");
    assert_eq!(payload["data"]["decided_by"], approver.to_string());
    assert!(payload["data"]["reason"].is_null());

    let again = approvals::Model::decide(
        db,
        tenant.id,
        &open.api_id(),
        approver,
        &[approver_role.id],
        Decision::Approve { comment: None },
    )
    .await
    .unwrap();
    assert_eq!(again.unwrap_err(), ApprovalError::AlreadyDecided);
    let count = outbox_events::Entity::find()
        .filter(outbox_events::Column::Subject.eq(SUBJECT))
        .all(db)
        .await
        .unwrap()
        .len();
    assert_eq!(count, 1);
}

#[tokio::test]
#[serial]
async fn rejecting_needs_a_reason_and_carries_it() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let approver_role = role(db, tenant.id, "Approver").await;
    approval_rules::Model::create(db, tenant.id, new_rule(&approver_role, "1000"))
        .await
        .unwrap()
        .unwrap();
    let open = pending(
        db,
        tenant.id,
        request(Uuid::now_v7(), "5000", Uuid::now_v7()),
    )
    .await;
    let approver = Uuid::now_v7();

    let blank = approvals::Model::decide(
        db,
        tenant.id,
        &open.api_id(),
        approver,
        &[approver_role.id],
        Decision::Reject {
            reason: "   ".to_string(),
        },
    )
    .await
    .unwrap();
    assert_eq!(blank.unwrap_err(), ApprovalError::ReasonRequired);
    let still = approvals::Model::find_in_tenant(db, tenant.id, &open.api_id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(still.status, PENDING);

    let rejected = approvals::Model::decide(
        db,
        tenant.id,
        &open.api_id(),
        approver,
        &[approver_role.id],
        Decision::Reject {
            reason: "Too much.".to_string(),
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(rejected.status, REJECTED);
    assert_eq!(rejected.reason.as_deref(), Some("Too much."));
    let event = outbox_events::Entity::find()
        .filter(outbox_events::Column::Subject.eq(SUBJECT))
        .one(db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(event.payload["data"]["status"], "rejected");
    assert_eq!(event.payload["data"]["reason"], "Too much.");
}

#[tokio::test]
#[serial]
async fn the_requester_and_non_approvers_cannot_decide() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let approver_role = role(db, tenant.id, "Approver").await;
    let other_role = role(db, tenant.id, "Clerk").await;
    approval_rules::Model::create(db, tenant.id, new_rule(&approver_role, "1000"))
        .await
        .unwrap()
        .unwrap();
    let requester = Uuid::now_v7();
    let open = pending(db, tenant.id, request(Uuid::now_v7(), "5000", requester)).await;

    let own = approvals::Model::decide(
        db,
        tenant.id,
        &open.api_id(),
        requester,
        &[approver_role.id],
        Decision::Approve { comment: None },
    )
    .await
    .unwrap();
    assert_eq!(own.unwrap_err(), ApprovalError::SelfApproval);

    let wrong_role = approvals::Model::decide(
        db,
        tenant.id,
        &open.api_id(),
        Uuid::now_v7(),
        &[other_role.id],
        Decision::Approve { comment: None },
    )
    .await
    .unwrap();
    assert_eq!(wrong_role.unwrap_err(), ApprovalError::NotAnApprover);

    let other_tenant = tenant_other(db).await;
    let foreign = approvals::Model::decide(
        db,
        other_tenant,
        &open.api_id(),
        Uuid::now_v7(),
        &[approver_role.id],
        Decision::Approve { comment: None },
    )
    .await
    .unwrap();
    assert_eq!(foreign.unwrap_err(), ApprovalError::NotFound);

    let events = outbox_events::Entity::find()
        .filter(outbox_events::Column::Subject.eq(SUBJECT))
        .all(db)
        .await
        .unwrap();
    assert!(events.is_empty());
}

async fn tenant_other(db: &DatabaseConnection) -> Uuid {
    tenant(db, "other").await.id
}

#[tokio::test]
#[serial]
async fn mine_lists_pending_requests_the_user_can_approve() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant = tenant(db, "acme").await;
    let approver_role = role(db, tenant.id, "Approver").await;
    approval_rules::Model::create(db, tenant.id, new_rule(&approver_role, "1000"))
        .await
        .unwrap()
        .unwrap();
    let me = Uuid::now_v7();
    let theirs = pending(
        db,
        tenant.id,
        request(Uuid::now_v7(), "5000", Uuid::now_v7()),
    )
    .await;
    pending(db, tenant.id, request(Uuid::now_v7(), "5000", me)).await;

    let paging = loco_rs::model::query::PaginationQuery {
        page_size: 25,
        page: 1,
    };
    let filter = Filter {
        approvable_by: Some(Approver {
            user_id: me,
            role_ids: vec![approver_role.id],
        }),
        ..Default::default()
    };
    let (page, total) = approvals::Model::list(db, tenant.id, &filter, &paging)
        .await
        .unwrap();
    assert_eq!(total, 1);
    assert_eq!(page[0].id, theirs.id);
}
