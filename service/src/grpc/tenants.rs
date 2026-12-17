//! A tenant's settings (`zerpto.iam.v1.Tenants`), asked by other services.

use loco_rs::model::ModelError;
use sea_orm::DatabaseConnection;
use tonic::{Request, Response, Status};
use zerpto_proto::iam::v1::{tenants_server::Tenants, GetTenantRequest, GetTenantResponse};

use super::parse_id::parse_id;
use crate::models::tenants;

/// Answers `Tenants` from this service's database.
pub struct TenantsService {
    pub db: DatabaseConnection,
}

#[tonic::async_trait]
impl Tenants for TenantsService {
    /// An unknown tenant is not found, with empty settings.
    async fn get_tenant(
        &self,
        request: Request<GetTenantRequest>,
    ) -> Result<Response<GetTenantResponse>, Status> {
        let tenant_id = parse_id("tenant_id", &request.get_ref().tenant_id)?;
        let response = match tenants::Model::find_by_id(&self.db, tenant_id).await {
            Ok(tenant) => GetTenantResponse {
                found: true,
                base_currency: tenant.base_currency_or_default(),
                timezone: tenant.timezone_or_default(),
            },
            Err(ModelError::EntityNotFound) => GetTenantResponse {
                found: false,
                base_currency: String::new(),
                timezone: String::new(),
            },
            Err(err) => {
                tracing::error!(error = %err, "tenant lookup failed");
                return Err(Status::internal("could not read the tenant"));
            }
        };
        Ok(Response::new(response))
    }
}
