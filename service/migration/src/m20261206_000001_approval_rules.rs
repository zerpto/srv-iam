use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// A tenant's rule for when a kind of document needs approval: at or above
/// `threshold_amount` (in `currency`), one user holding `approver_role_id`
/// must sign off. At most one active rule per document type. The role cannot
/// be deleted while a rule names it.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        create_table(
            m,
            "approval_rules",
            &[
                ("id", ColType::PkUuid),
                ("tenant_id", ColType::Uuid),
                ("document_type", ColType::String),
                ("threshold_amount", ColType::DecimalLen(20, 4)),
                ("currency", ColType::String),
                ("approver_role_id", ColType::Uuid),
                ("is_active", ColType::Boolean),
            ],
            &[],
        )
        .await?;
        let db = m.get_connection();
        for statement in [
            "ALTER TABLE approval_rules ADD CONSTRAINT fk_approval_rules_tenant FOREIGN KEY (tenant_id) REFERENCES tenants (id) ON DELETE CASCADE",
            "ALTER TABLE approval_rules ADD CONSTRAINT fk_approval_rules_role FOREIGN KEY (approver_role_id) REFERENCES roles (id) ON DELETE RESTRICT",
            "CREATE UNIQUE INDEX idx_approval_rules_active ON approval_rules (tenant_id, document_type) WHERE is_active",
            "CREATE INDEX idx_approval_rules_role ON approval_rules (approver_role_id)",
        ] {
            db.execute_unprepared(statement).await?;
        }
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "approval_rules").await
    }
}
