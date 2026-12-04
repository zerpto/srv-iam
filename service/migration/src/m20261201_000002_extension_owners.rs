use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Every extension belongs to a tenant and its key is unique among that
/// tenant's. The existing ones become the `zerpto` tenant's. `owner_key` repeats
/// the tenant's key, which never changes.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        add_column(m, "extensions", "owner_tenant_id", ColType::UuidNull).await?;
        add_column(m, "extensions", "owner_key", ColType::StringNull).await?;
        add_column(m, "extensions", "uploader_id", ColType::UuidNull).await?;
        let db = m.get_connection();
        for statement in [
            "UPDATE extensions SET owner_key = 'zerpto', \
             owner_tenant_id = (SELECT id FROM tenants WHERE key = 'zerpto')",
            "ALTER TABLE extensions ALTER COLUMN owner_tenant_id SET NOT NULL",
            "ALTER TABLE extensions ALTER COLUMN owner_key SET NOT NULL",
            "ALTER TABLE extensions ADD CONSTRAINT fk_extensions_owner_tenant \
             FOREIGN KEY (owner_tenant_id) REFERENCES tenants (id) ON DELETE CASCADE",
            "DROP INDEX idx_extensions_key",
            "CREATE UNIQUE INDEX idx_extensions_owner_key ON extensions (owner_key, key)",
        ] {
            db.execute_unprepared(statement).await?;
        }
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        let db = m.get_connection();
        db.execute_unprepared("DROP INDEX IF EXISTS idx_extensions_owner_key")
            .await?;
        db.execute_unprepared("CREATE UNIQUE INDEX idx_extensions_key ON extensions (key)")
            .await?;
        remove_column(m, "extensions", "uploader_id").await?;
        remove_column(m, "extensions", "owner_key").await?;
        remove_column(m, "extensions", "owner_tenant_id").await
    }
}
