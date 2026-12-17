use loco_rs::{app::AppContext, testing::prelude::*};
use sea_orm::{ActiveModelTrait, ActiveValue};
use serial_test::serial;
use tonic::{Code, Request};
use uuid::Uuid;
use zerpto_iam::{app::App, grpc::tenants::TenantsService, models::tenants};
use zerpto_proto::iam::v1::{tenants_server::Tenants, GetTenantRequest, GetTenantResponse};

/// A stored tenant with this base currency, or none chosen.
async fn tenant_with_currency(ctx: &AppContext, base_currency: Option<&str>) -> tenants::Model {
    tenants::ActiveModel {
        key: ActiveValue::set("acme".to_string()),
        name: ActiveValue::set("Acme".to_string()),
        base_currency: ActiveValue::set(base_currency.map(str::to_string)),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await
    .unwrap()
}

async fn get_tenant(ctx: &AppContext, tenant_id: Uuid) -> GetTenantResponse {
    TenantsService { db: ctx.db.clone() }
        .get_tenant(Request::new(GetTenantRequest {
            tenant_id: tenant_id.to_string(),
        }))
        .await
        .unwrap()
        .into_inner()
}

#[tokio::test]
#[serial]
async fn a_tenant_has_its_chosen_base_currency() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let tenant = tenant_with_currency(ctx, Some("USD")).await;
    let response = get_tenant(ctx, tenant.id).await;
    assert!(response.found);
    assert_eq!(response.base_currency, "USD");
}

#[tokio::test]
#[serial]
async fn a_tenant_without_a_base_currency_gets_the_default() {
    let boot = boot_test::<App>().await.unwrap();
    let ctx = &boot.app_context;
    let tenant = tenant_with_currency(ctx, None).await;
    let response = get_tenant(ctx, tenant.id).await;
    assert!(response.found);
    assert_eq!(response.base_currency, tenants::DEFAULT_CURRENCY);
    assert_eq!(response.timezone, tenants::DEFAULT_TIMEZONE);
}

#[tokio::test]
#[serial]
async fn unknown_tenant_is_not_found() {
    let boot = boot_test::<App>().await.unwrap();
    let response = get_tenant(&boot.app_context, Uuid::now_v7()).await;
    assert!(!response.found);
    assert!(response.base_currency.is_empty());
    assert!(response.timezone.is_empty());
}

#[tokio::test]
#[serial]
async fn a_prefixed_tenant_id_is_invalid_argument() {
    let boot = boot_test::<App>().await.unwrap();
    let status = TenantsService {
        db: boot.app_context.db.clone(),
    }
    .get_tenant(Request::new(GetTenantRequest {
        tenant_id: format!("ten-{}", Uuid::now_v7()),
    }))
    .await
    .unwrap_err();
    assert_eq!(status.code(), Code::InvalidArgument);
}
