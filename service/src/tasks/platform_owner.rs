//! `platform:add_owner`: makes a registered user an owner of the `zerpto`
//! tenant, which has no member until then.

use async_trait::async_trait;
use loco_rs::{
    app::AppContext,
    task::{Task, TaskInfo, Vars},
    Error, Result,
};

use crate::models::{tenants, users};

pub struct AddPlatformOwner;

#[async_trait]
impl Task for AddPlatformOwner {
    fn task(&self) -> TaskInfo {
        TaskInfo {
            name: "platform:add_owner".to_string(),
            detail: "Make the user with `email` an owner of the `zerpto` tenant.".to_string(),
        }
    }

    async fn run(&self, ctx: &AppContext, vars: &Vars) -> Result<()> {
        let email = vars.cli_arg("email")?.trim().to_lowercase();
        let user = users::Model::find_by_email(&ctx.db, &email)
            .await?
            .ok_or_else(|| Error::string("no user has this email address; register first"))?;
        tenants::Model::add_platform_owner(&ctx.db, &user).await?;
        tracing::info!(user = %user.api_id(), "platform owner added");
        Ok(())
    }
}
