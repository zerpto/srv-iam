use loco_rs::testing::prelude::*;
use sea_orm::EntityTrait;
use serial_test::serial;
use zerpto_iam::{
    app::App,
    models::{
        _entities::tenants,
        memberships,
        tenants::{InputError, Model as Tenant, NewTenant, PLATFORM_ID, PLATFORM_KEY},
        users::{self, NewUser},
    },
};

macro_rules! configure_insta {
    ($($expr:expr),*) => {
        let mut settings = insta::Settings::clone_current();
        settings.set_prepend_module_to_snapshot(false);
        let _guard = settings.bind_to_scope();
    };
}

/// The `Tenants` entity matches the table its migration created.
///
/// Selecting every column is the cheapest assertion that says something true:
/// it fails if the migration and the entity disagree — a renamed column, a
/// type that does not round-trip, a migration that never ran — which is the
/// most common way a generated model breaks. Extend it as the model grows.
#[tokio::test]
#[serial]
async fn can_query_tenants() {
    configure_insta!();

    let boot = boot_test::<App>().await.unwrap();
    seed::<App>(&boot.app_context).await.unwrap();

    // The query is the assertion. Bind the result and compare it once you have
    // seed data to compare against, e.g.:
    //
    // let items = tenants::Entity::find().all(&boot.app_context.db).await.unwrap();
    // assert_debug_snapshot!(items);
    tenants::Entity::find()
        .all(&boot.app_context.db)
        .await
        .expect("`tenants` should be queryable — entity and migration must agree");
}

fn new_tenant(key: &str) -> NewTenant {
    NewTenant {
        key: key.to_string(),
        name: "Acme".to_string(),
        legal_name: None,
        tax_id: None,
        base_currency: "IDR".to_string(),
        timezone: "Asia/Jakarta".to_string(),
        fiscal_year_start_month: 1,
        completeness: "simple".to_string(),
        address: None,
    }
}

#[tokio::test]
#[serial]
async fn a_key_is_unique_and_the_platform_has_its_own_tenant() {
    let boot = boot_test::<App>().await.unwrap();
    let db = &boot.app_context.db;
    let user = users::Model::create_with_password(
        db,
        &NewUser {
            email: "owner@example.com",
            name: "Owner",
            password: "a-long-test-password",
            email_verified: true,
        },
    )
    .await
    .unwrap();

    assert_eq!(
        Tenant::create_with_owner(db, user.id, new_tenant(PLATFORM_KEY))
            .await
            .unwrap()
            .unwrap_err(),
        InputError::KeyReserved
    );
    Tenant::create_with_owner(db, user.id, new_tenant("acme"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        Tenant::create_with_owner(db, user.id, new_tenant("acme"))
            .await
            .unwrap()
            .unwrap_err(),
        InputError::KeyTaken
    );

    // Adding the owner twice leaves one membership.
    for _ in 0..2 {
        Tenant::add_platform_owner(db, &user).await.unwrap();
    }
    let membership = memberships::Model::find_in_tenant(db, user.id, PLATFORM_ID)
        .await
        .unwrap()
        .expect("a membership of the platform tenant");
    assert_eq!(membership.role_ids(db).await.unwrap().len(), 1);
}
