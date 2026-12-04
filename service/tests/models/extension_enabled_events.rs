use std::collections::BTreeMap;

use loco_rs::testing::prelude::*;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, TransactionTrait};
use serial_test::serial;
use uuid::Uuid;
use zerpto_iam::{
    app::App,
    events::{
        extension_enabled::{ExtensionEnabled, SUBJECT},
        extension_enabled_cause::ExtensionEnabledCause,
    },
    extensions::{manifest::Manifest, manifest_check::parse},
    models::{
        _entities::outbox_events,
        extensions::{self, Publisher},
        tenant_extensions,
        tenants::{self, NewTenant},
        users::{self, NewUser},
    },
};

const ADDRESS: &str = "https://example.com/manifest.yaml";

fn manifest(key: &str, services: &[&str]) -> Manifest {
    parse(&format!(
        r#"
key: {key}
name: {key}
description: A test extension.
version: 1.0.0
core_api: "^1"
requires: {{ services: {services:?}, grpc: [], topics: [], permissions: [] }}
backend:
  publishes: []
  permissions:
    - {{ key: records.read, kind: read, minimum_plan: free, description: View records. }}
"#
    ))
    .expect("a readable manifest")
}

async fn owner(db: &DatabaseConnection) -> users::Model {
    users::Model::create_with_password(
        db,
        &NewUser {
            email: "owner@example.com",
            name: "Owner",
            password: "a-long-test-password",
            email_verified: true,
        },
    )
    .await
    .unwrap()
}

async fn tenant(db: &DatabaseConnection, owner: &users::Model, key: &str) -> tenants::Model {
    tenants::Model::create_with_owner(
        db,
        owner.id,
        NewTenant {
            key: key.to_string(),
            name: "Acme".to_string(),
            legal_name: None,
            tax_id: None,
            base_currency: tenants::DEFAULT_CURRENCY.to_string(),
            timezone: tenants::DEFAULT_TIMEZONE.to_string(),
            fiscal_year_start_month: tenants::DEFAULT_FISCAL_YEAR_START_MONTH,
            completeness: tenants::SIMPLE.to_string(),
            address: None,
        },
    )
    .await
    .unwrap()
    .unwrap()
}

/// Registers and approves `partner` and `order` (which requires `partner`).
async fn approved_pair(db: &DatabaseConnection) -> (extensions::Model, extensions::Model) {
    let platform = tenants::Model::find_by_key(db, tenants::PLATFORM_KEY)
        .await
        .unwrap()
        .expect("the platform tenant is seeded");
    let uploader = users::Model::create_with_password(
        db,
        &NewUser {
            email: "publisher@example.com",
            name: "Publisher",
            password: "a-long-test-password",
            email_verified: true,
        },
    )
    .await
    .unwrap();
    let publisher = Publisher {
        tenant: &platform,
        user_id: uploader.id,
    };
    let partner = extensions::Model::register(db, publisher, ADDRESS, &manifest("partner", &[]))
        .await
        .unwrap()
        .unwrap();
    let order = extensions::Model::register(
        db,
        publisher,
        ADDRESS,
        &manifest("order", &["@zerpto/partner >=1.0"]),
    )
    .await
    .unwrap()
    .unwrap();
    for id in [partner.id, order.id] {
        extensions::Model::approve(db, id).await.unwrap().unwrap();
    }
    (partner, order)
}

/// The `extension.enabled` events of `tenant_id` as envelopes, by extension key.
async fn events_of(
    db: &DatabaseConnection,
    tenant_id: Uuid,
) -> BTreeMap<String, serde_json::Value> {
    outbox_events::Entity::find()
        .filter(outbox_events::Column::Subject.eq(SUBJECT))
        .all(db)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.payload)
        .filter(|payload| payload["tenant_id"] == tenant_id.to_string())
        .map(|payload| {
            let key = payload["data"]["extension_key"]
                .as_str()
                .unwrap()
                .to_string();
            (key, payload)
        })
        .collect()
}

#[tokio::test]
#[serial]
async fn a_tenant_created_with_no_non_core_extension_publishes_nothing() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let user = owner(db).await;
    let acme = tenant(db, &user, "acme").await;

    assert!(events_of(db, acme.id).await.is_empty());
}

#[tokio::test]
#[serial]
async fn tenant_creation_publishes_one_event_per_approved_extension() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let (partner, order) = approved_pair(db).await;
    let user = owner(db).await;
    let acme = tenant(db, &user, "acme").await;

    let events = events_of(db, acme.id).await;
    assert_eq!(events.len(), 2);
    for (key, id) in [("@zerpto/partner", partner.id), ("@zerpto/order", order.id)] {
        let envelope = &events[key];
        assert_eq!(envelope["type"], "extension.enabled");
        let data = &envelope["data"];
        assert_eq!(data["cause"], "tenant_created");
        assert_eq!(data["extension_id"], id.to_string());
        let enabled_at = data["enabled_at"].as_str().unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(enabled_at).is_ok());
    }
}

#[tokio::test]
#[serial]
async fn enabling_publishes_the_extension_and_its_dependencies_once() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let user = owner(db).await;
    // Created before any approval, so it starts with nothing enabled.
    let acme = tenant(db, &user, "acme").await;
    let (_, order) = approved_pair(db).await;
    assert!(events_of(db, acme.id).await.is_empty());

    tenant_extensions::Model::enable(db, acme.id, &order.api_id())
        .await
        .unwrap()
        .unwrap();
    let events = events_of(db, acme.id).await;
    assert_eq!(events.len(), 2);
    assert_eq!(events["@zerpto/partner"]["data"]["cause"], "dependency");
    assert_eq!(events["@zerpto/order"]["data"]["cause"], "enabled");

    // Enabling again adds no row, so no event.
    tenant_extensions::Model::enable(db, acme.id, &order.api_id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(events_of(db, acme.id).await.len(), 2);

    // Another tenant's events are its own.
    let other = tenant(db, &user, "globex").await;
    assert_eq!(events_of(db, other.id).await.len(), 2);
    assert_eq!(events_of(db, acme.id).await.len(), 2);
}

#[tokio::test]
#[serial]
async fn the_event_goes_with_its_transaction() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let tenant_id = Uuid::now_v7();
    let event = ExtensionEnabled::new(
        "@zerpto/partner".to_string(),
        Uuid::now_v7(),
        chrono::Utc::now(),
        ExtensionEnabledCause::Enabled,
    );

    let txn = db.begin().await.unwrap();
    event.enqueue(&txn, tenant_id).await.unwrap();
    txn.rollback().await.unwrap();
    assert!(events_of(db, tenant_id).await.is_empty());

    let txn = db.begin().await.unwrap();
    event.enqueue(&txn, tenant_id).await.unwrap();
    txn.commit().await.unwrap();
    assert_eq!(events_of(db, tenant_id).await.len(), 1);
}
