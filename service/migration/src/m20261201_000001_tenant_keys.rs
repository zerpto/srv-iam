use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The platform's own tenant. It has no members until one is added with the
/// `platform:add_owner` task. The id is fixed so it is the same everywhere.
const PLATFORM_TENANT_ID: &str = "01935c8e-0000-7000-8000-000000000002";

/// Gives every tenant its permanent `key`, deriving one from the name for the
/// tenants that exist, and seeds the `zerpto` tenant.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column(m, "tenants", "key", ColType::StringNull).await?;
        let db = m.get_connection();
        // The name as a slug, at most 24 characters.
        db.execute_unprepared(
            "UPDATE tenants SET key = rtrim(left(trim(BOTH '-' FROM \
             regexp_replace(lower(name), '[^a-z0-9]+', '-', 'g')), 24), '-')",
        )
        .await?;
        db.execute_unprepared(
            "UPDATE tenants SET key = 'tenant' WHERE key !~ '^[a-z][a-z0-9-]{2,}$'",
        )
        .await?;
        // A shared or reserved slug gets the end of the tenant's id.
        db.execute_unprepared(
            "UPDATE tenants SET key = key || '-' || right(replace(id::text, '-', ''), 6) \
             WHERE key = 'zerpto' OR key IN \
             (SELECT key FROM tenants GROUP BY key HAVING count(*) > 1)",
        )
        .await?;
        db.execute_unprepared(&format!(
            "INSERT INTO tenants \
             (id, key, name, base_currency, timezone, fiscal_year_start_month, completeness) \
             VALUES ('{PLATFORM_TENANT_ID}', 'zerpto', 'Zerpto', 'IDR', 'Asia/Jakarta', 1, 'complex')"
        ))
        .await?;
        db.execute_unprepared("ALTER TABLE tenants ALTER COLUMN key SET NOT NULL")
            .await?;
        db.execute_unprepared("CREATE UNIQUE INDEX idx_tenants_key ON tenants (key)")
            .await?;
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared("DROP INDEX IF EXISTS idx_tenants_key")
            .await?;
        db.execute_unprepared(&format!(
            "DELETE FROM tenants WHERE id = '{PLATFORM_TENANT_ID}'"
        ))
        .await?;
        remove_column(m, "tenants", "key").await
    }
}
