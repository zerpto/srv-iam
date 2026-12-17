use loco_rs::schema::*;
use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// A request for approval of a document another service owns. `document_id`
/// is that service's plain UUID, never a foreign key. The rule and approver
/// role are copied when the request opens, so a later rule change or removal
/// does not touch a pending request. Only one request per document can be
/// pending, which makes `RequestApproval` idempotent.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        create_table(
            m,
            "approvals",
            &[
                ("id", ColType::PkUuid),
                ("tenant_id", ColType::Uuid),
                ("rule_id", ColType::UuidNull),
                ("document_type", ColType::String),
                ("document_id", ColType::Uuid),
                ("document_number", ColType::StringNull),
                ("amount", ColType::DecimalLen(20, 4)),
                ("currency", ColType::String),
                ("status", ColType::String),
                ("requested_by", ColType::Uuid),
                ("approver_role_id", ColType::Uuid),
                ("decided_by", ColType::UuidNull),
                ("decided_at", ColType::TimestampWithTimeZoneNull),
                ("reason", ColType::TextNull),
                ("comment", ColType::TextNull),
            ],
            &[],
        )
        .await?;
        let db = m.get_connection();
        for statement in [
            "ALTER TABLE approvals ADD CONSTRAINT fk_approvals_tenant FOREIGN KEY (tenant_id) REFERENCES tenants (id) ON DELETE CASCADE",
            "ALTER TABLE approvals ADD CONSTRAINT fk_approvals_rule FOREIGN KEY (rule_id) REFERENCES approval_rules (id) ON DELETE SET NULL",
            "ALTER TABLE approvals ADD CONSTRAINT fk_approvals_role FOREIGN KEY (approver_role_id) REFERENCES roles (id) ON DELETE RESTRICT",
            "CREATE UNIQUE INDEX idx_approvals_pending_document ON approvals (tenant_id, document_type, document_id) WHERE status = 'pending'",
            "CREATE INDEX idx_approvals_tenant_status ON approvals (tenant_id, status, id)",
        ] {
            db.execute_unprepared(statement).await?;
        }
        Ok(())
    }

    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        drop_table(m, "approvals").await
    }
}
