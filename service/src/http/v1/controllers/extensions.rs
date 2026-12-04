use std::collections::HashSet;

use axum::http::{StatusCode, Uri};
use loco_rs::{controller::views::pagination::PagerMeta, prelude::*};
use serde::Deserialize;
use uuid::Uuid;
use zerpto_core::{
    helpers::json,
    http::{
        envelope::{EmptyMeta, PageListMeta, PagePagination},
        paging::Paging,
        problem::{ApiResult, Problem},
    },
    validation::ValidatedJson,
};

use crate::{
    extensions::{
        fetch::{self, FetchError},
        manifest::Manifest,
        manifest_check::{self, ManifestError},
    },
    http::{
        auth_session::AuthSession,
        platform_key::Viewer,
        v1::{
            requests::extensions::{RegisterExtensionRequest, RejectExtensionRequest},
            response::extensions::{Extension, ExtensionEnableMeta},
        },
    },
    models::{
        extensions::{self, ExtensionError},
        tenant_extensions,
        tenants::{self, PLATFORM_KEY},
    },
    settings::Settings,
};

const MANAGE: [&str; 1] = ["zerpto.iam.extensions.manage"];
const PUBLISH: [&str; 1] = ["zerpto.iam.extensions.publish"];
const REVIEW: [&str; 1] = ["zerpto.iam.extensions.review"];

fn manifest_problem(err: &ManifestError) -> Problem {
    match err {
        ManifestError::Invalid(message) => {
            Problem::unprocessable("invalid_manifest", message.clone())
        }
        ManifestError::CoreApiUnsupported(message) => {
            Problem::unprocessable("core_api_unsupported", message.clone())
        }
        ManifestError::KeyCollision(message) => Problem::conflict("key_collision", message.clone()),
        ManifestError::UndeclaredDependency(message) => {
            Problem::unprocessable("undeclared_dependency", message.clone())
        }
        ManifestError::UnknownPermission(message) => {
            Problem::unprocessable("unknown_permission", message.clone())
        }
    }
}

fn extension_problem(err: &ExtensionError) -> Problem {
    match err {
        ExtensionError::NotFound => Problem::not_found("No such extension."),
        ExtensionError::Exists => Problem::conflict(
            "extension_exists",
            "This extension is already registered. Refresh it to pick up a new manifest.",
        ),
        ExtensionError::CoreKey => Problem::conflict(
            "core_extension",
            "This is a core extension, installed with the platform.",
        ),
        ExtensionError::IsCore => Problem::conflict(
            "extension_is_core",
            "A core extension is updated with the platform and is always enabled.",
        ),
        ExtensionError::KeyMismatch => Problem::unprocessable(
            "key_mismatch",
            "The manifest's `key` is not this extension's, and it cannot change.",
        ),
        ExtensionError::UnknownDependency(key) => Problem::unprocessable(
            "unknown_dependency",
            format!("The required extension `{key}` is not registered."),
        ),
        ExtensionError::DependencyNotSatisfied(entry) => Problem::conflict(
            "dependency_not_satisfied",
            format!("`{entry}` is not approved in a version that satisfies the range."),
        ),
        ExtensionError::NothingToReview => Problem::conflict(
            "nothing_to_review",
            "No manifest of this extension is waiting for review.",
        ),
        ExtensionError::Required(key) => Problem::conflict(
            "extension_required",
            format!("`{key}` depends on this extension. Disable it first."),
        ),
        ExtensionError::Manifest(err) => manifest_problem(err),
        ExtensionError::NotApproved => Problem::conflict(
            "extension_not_approved",
            "This extension must be approved first.",
        ),
    }
}

/// Approving answers every refusal with a conflict.
fn approval_problem(err: &ExtensionError) -> Problem {
    match err {
        ExtensionError::Manifest(ManifestError::CoreApiUnsupported(message)) => {
            Problem::conflict("core_api_unsupported", message.clone())
        }
        ExtensionError::Manifest(ManifestError::UnknownPermission(message)) => {
            Problem::conflict("unknown_permission", message.clone())
        }
        err => extension_problem(err),
    }
}

/// Downloads and checks a manifest. Done before any database transaction.
async fn fetch_manifest(ctx: &AppContext, address: &str) -> Result<Manifest, Problem> {
    let allowed_hosts = Settings::load(ctx)?.extensions.allowed_hosts;
    let yaml = fetch::download(address, &allowed_hosts)
        .await
        .map_err(|err| match err {
            FetchError::UrlNotAllowed => Problem::unprocessable(
                "url_not_allowed",
                "The manifest address must use HTTPS or point to an allowed internal host.",
            )
            .field("manifest_url"),
            FetchError::Unreachable(cause) => Problem::unprocessable(
                "manifest_unreachable",
                format!("The manifest could not be fetched: {cause}."),
            )
            .field("manifest_url"),
        })?;
    let manifest = manifest_check::parse(&yaml).map_err(|err| manifest_problem(&err))?;
    // A core key is refused as such, whatever else its manifest says.
    if manifest_check::CORE_KEYS.contains(&manifest.key.as_str()) {
        return Err(extension_problem(&ExtensionError::CoreKey));
    }
    manifest_check::check(&manifest).map_err(|err| manifest_problem(&err))?;
    Ok(manifest)
}

async fn find(ctx: &AppContext, id: &str) -> Result<extensions::Model, Problem> {
    extensions::Model::find_by_api_id(&ctx.db, id)
        .await?
        .ok_or_else(|| extension_problem(&ExtensionError::NotFound))
}

/// `rows` as one reader sees them: `None` is the platform operator, otherwise a
/// user of the tenant given, if they have one, with what it enabled.
async fn present(
    ctx: &AppContext,
    rows: &[extensions::Model],
    reader: Option<(Option<Uuid>, &HashSet<Uuid>)>,
) -> Result<Vec<Extension>, Problem> {
    let ids = rows.iter().map(|row| row.owner_tenant_id).collect();
    let owners = tenants::Model::by_ids(&ctx.db, ids).await?;
    rows.iter()
        .map(|row| {
            let owner = owners
                .get(&row.owner_tenant_id)
                .ok_or_else(|| Problem::from(Error::string("an extension has no owner")))?;
            let (enabled, private) = match reader {
                None => (None, true),
                Some((tenant_id, enabled)) => (
                    Some(row.is_approved() && (row.core || enabled.contains(&row.id))),
                    tenant_id == Some(row.owner_tenant_id),
                ),
            };
            Ok(Extension::new(row, owner, enabled, private)?)
        })
        .collect()
}

/// One extension, as `reader` sees it, with `meta`.
async fn answer<M: serde::Serialize + ts_rs::TS>(
    ctx: &AppContext,
    status: StatusCode,
    row: extensions::Model,
    reader: Option<(Option<Uuid>, &HashSet<Uuid>)>,
    meta: M,
) -> ApiResult {
    let data = present(ctx, std::slice::from_ref(&row), reader)
        .await?
        .pop()
        .ok_or_else(|| Problem::from(Error::string("the extension was not presented")))?;
    Ok(json(status, data, meta))
}

/// The ids of what the tenant enabled; nothing without a tenant.
async fn enabled_by(ctx: &AppContext, tenant_id: Option<Uuid>) -> Result<HashSet<Uuid>, Problem> {
    Ok(match tenant_id {
        Some(tenant_id) => tenant_extensions::Model::enabled_ids(&ctx.db, tenant_id).await?,
        None => HashSet::new(),
    })
}

/// Lets the platform operator or a reviewer through: a user of the platform
/// tenant with the review permission. Returns the reviewer's tenant, `None` for
/// the operator.
async fn review_access(ctx: &AppContext, viewer: Viewer) -> Result<Option<Uuid>, Problem> {
    let Viewer::User(session) = viewer else {
        return Ok(None);
    };
    session.user(ctx).await?;
    // The permission alone is not enough: any tenant's owner holds every key.
    if session.access(ctx).await?.scope.tenant.key != PLATFORM_KEY {
        return Err(Problem::forbidden(
            "reviewer_not_allowed",
            "Your tenant cannot review extensions.",
        ));
    }
    Ok(Some(session.authorize(ctx, &REVIEW).await?.tenant_id()))
}

/// Whether a user of `tenant_id` may see the extension at all.
fn is_visible(row: &extensions::Model, tenant_id: Option<Uuid>) -> bool {
    row.is_approved() || tenant_id == Some(row.owner_tenant_id)
}

/// The tenant of the session, checked to still be the user's.
async fn session_tenant(ctx: &AppContext, session: &AuthSession) -> Result<Option<Uuid>, Problem> {
    session.user(ctx).await?;
    Ok(session.scope(ctx).await?.map(|scope| scope.tenant.id))
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    status: Option<String>,
}

/// `GET /v1/iam/extensions`: everything for the operator; for a signed-in user
/// the approved ones and all of their tenant's own.
///
/// # Errors
///
/// `400` for an unknown `status` or invalid paging. Fails too when the
/// extensions cannot be read.
#[debug_handler]
pub async fn list(
    State(ctx): State<AppContext>,
    viewer: Viewer,
    uri: Uri,
    Query(query): Query<ListQuery>,
    Query(paging): Query<Paging>,
) -> ApiResult {
    let pagination = paging.resolve()?;
    let status = query.status.as_deref();
    if status.is_some_and(|status| {
        ![
            extensions::PENDING_REVIEW,
            extensions::APPROVED,
            extensions::REJECTED,
        ]
        .contains(&status)
    }) {
        return Err(Problem::bad_request(
            "invalid_status",
            "`status` must be `pending_review`, `approved` or `rejected`.",
        )
        .field("status"));
    }

    let mut rows = extensions::Model::list(&ctx.db, status).await?;
    let reader = match &viewer {
        Viewer::Operator => None,
        Viewer::User(session) => {
            let tenant_id = session_tenant(&ctx, session).await?;
            rows.retain(|row| is_visible(row, tenant_id));
            Some((tenant_id, enabled_by(&ctx, tenant_id).await?))
        }
    };

    let total_items = rows.len() as u64;
    let skip = usize::try_from((pagination.page - 1).saturating_mul(pagination.page_size))
        .unwrap_or(usize::MAX);
    let take = usize::try_from(pagination.page_size).unwrap_or(usize::MAX);
    let rows: Vec<_> = rows.into_iter().skip(skip).take(take).collect();
    let reader = reader
        .as_ref()
        .map(|(tenant_id, enabled)| (*tenant_id, enabled));
    let page = present(&ctx, &rows, reader).await?;
    let meta = PagerMeta {
        page: pagination.page,
        page_size: pagination.page_size,
        total_pages: total_items.div_ceil(pagination.page_size),
        total_items,
    };
    Ok(json(
        StatusCode::OK,
        page,
        PageListMeta {
            pagination: PagePagination::new(&meta, &uri),
        },
    ))
}

/// `POST /v1/iam/extensions`: register an extension from its manifest address,
/// for the session's tenant.
///
/// # Errors
///
/// `403` for a tenant that may not publish or a user without the permission, and
/// a refusal for a manifest that cannot be fetched or is not accepted. Fails too
/// when the extension cannot be saved.
#[debug_handler]
pub async fn register(
    State(ctx): State<AppContext>,
    session: AuthSession,
    ValidatedJson(req): ValidatedJson<RegisterExtensionRequest>,
) -> ApiResult {
    let user = session.user(&ctx).await?;
    // At present only the platform's tenant publishes.
    if session.access(&ctx).await?.scope.tenant.key != PLATFORM_KEY {
        return Err(Problem::forbidden(
            "publisher_not_allowed",
            "Your tenant cannot publish extensions.",
        ));
    }
    let access = session.authorize(&ctx, &PUBLISH).await?;
    let address = req.manifest_url.trim();
    let manifest = fetch_manifest(&ctx, address).await?;
    let publisher = extensions::Publisher {
        tenant: &access.scope.tenant,
        user_id: user.id,
    };
    let row = extensions::Model::register(&ctx.db, publisher, address, &manifest)
        .await?
        .map_err(|err| extension_problem(&err))?;
    let enabled = HashSet::new();
    let reader = Some((Some(access.tenant_id()), &enabled));
    answer(&ctx, StatusCode::CREATED, row, reader, EmptyMeta::default()).await
}

/// `GET /v1/iam/extensions/{id}`
///
/// # Errors
///
/// `404` when there is no such extension, or a signed-in user asks for another
/// tenant's that is not approved. Fails too when it cannot be read.
#[debug_handler]
pub async fn show(
    State(ctx): State<AppContext>,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult {
    match viewer {
        Viewer::Operator => {
            let row = find(&ctx, &id).await?;
            answer(&ctx, StatusCode::OK, row, None, EmptyMeta::default()).await
        }
        Viewer::User(session) => {
            let tenant_id = session_tenant(&ctx, &session).await?;
            let row = find(&ctx, &id).await?;
            if !is_visible(&row, tenant_id) {
                return Err(extension_problem(&ExtensionError::NotFound));
            }
            let enabled = enabled_by(&ctx, tenant_id).await?;
            let reader = Some((tenant_id, &enabled));
            answer(&ctx, StatusCode::OK, row, reader, EmptyMeta::default()).await
        }
    }
}

/// `POST /v1/iam/extensions/{id}/refresh`: the owner has the manifest fetched
/// again.
///
/// # Errors
///
/// `404` for an extension the user cannot see, `403` for another tenant's or a
/// user without the permission, and a refusal for a core one or a manifest that
/// cannot be fetched or is not accepted. Fails too when it cannot be saved.
#[debug_handler]
pub async fn refresh(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
) -> ApiResult {
    let user = session.user(&ctx).await?;
    let tenant_id = session_tenant(&ctx, &session).await?;
    let current = find(&ctx, &id).await?;
    if !is_visible(&current, tenant_id) {
        return Err(extension_problem(&ExtensionError::NotFound));
    }
    if tenant_id != Some(current.owner_tenant_id) {
        return Err(Problem::forbidden(
            "not_extension_owner",
            "Only the tenant that owns this extension can do this.",
        ));
    }
    session.authorize(&ctx, &PUBLISH).await?;
    let Some(address) = current.manifest_url.as_deref().filter(|_| !current.core) else {
        return Err(extension_problem(&ExtensionError::IsCore));
    };
    let manifest = fetch_manifest(&ctx, address).await?;
    let row = extensions::Model::refresh(&ctx.db, current.id, user.id, &manifest)
        .await?
        .map_err(|err| extension_problem(&err))?;
    let enabled = enabled_by(&ctx, tenant_id).await?;
    let reader = Some((tenant_id, &enabled));
    answer(&ctx, StatusCode::OK, row, reader, EmptyMeta::default()).await
}

/// `POST /v1/iam/extensions/{id}/approve`, for a reviewer.
///
/// # Errors
///
/// `401` without a credential, `403` for a user who may not review, and a
/// refusal for an unknown extension or any change the registry does not allow.
/// Fails too when it cannot be saved.
#[debug_handler]
pub async fn approve(
    State(ctx): State<AppContext>,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult {
    let tenant_id = review_access(&ctx, viewer).await?;
    let current = find(&ctx, &id).await?;
    let row = extensions::Model::approve(&ctx.db, current.id)
        .await?
        .map_err(|err| approval_problem(&err))?;
    let enabled = enabled_by(&ctx, tenant_id).await?;
    let reader = tenant_id.map(|tenant_id| (Some(tenant_id), &enabled));
    answer(&ctx, StatusCode::OK, row, reader, EmptyMeta::default()).await
}

/// `POST /v1/iam/extensions/{id}/reject`, for a reviewer.
///
/// # Errors
///
/// As [`approve`], and `422` without a `reason`.
#[debug_handler]
pub async fn reject(
    State(ctx): State<AppContext>,
    viewer: Viewer,
    Path(id): Path<String>,
    ValidatedJson(req): ValidatedJson<RejectExtensionRequest>,
) -> ApiResult {
    let tenant_id = review_access(&ctx, viewer).await?;
    let current = find(&ctx, &id).await?;
    let row = extensions::Model::reject(&ctx.db, current.id, req.reason.trim())
        .await?
        .map_err(|err| extension_problem(&err))?;
    let enabled = enabled_by(&ctx, tenant_id).await?;
    let reader = tenant_id.map(|tenant_id| (Some(tenant_id), &enabled));
    answer(&ctx, StatusCode::OK, row, reader, EmptyMeta::default()).await
}

/// `POST /v1/iam/extensions/{id}/enable`: switch it on for the company.
///
/// # Errors
///
/// `403` without the permission to manage extensions, and a refusal when the
/// registry does not allow enabling this one. Fails too when the change cannot
/// be saved.
#[debug_handler]
pub async fn enable(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
) -> ApiResult {
    let access = session.authorize(&ctx, &MANAGE).await?;
    let (row, also_enabled) = tenant_extensions::Model::enable(&ctx.db, access.tenant_id(), &id)
        .await?
        .map_err(|err| extension_problem(&err))?;
    let enabled = enabled_by(&ctx, Some(access.tenant_id())).await?;
    let reader = Some((Some(access.tenant_id()), &enabled));
    let meta = ExtensionEnableMeta { also_enabled };
    answer(&ctx, StatusCode::OK, row, reader, meta).await
}

/// `POST /v1/iam/extensions/{id}/disable`: switch it off for the company.
///
/// # Errors
///
/// `403` without the permission to manage extensions, and a refusal when the
/// registry does not allow disabling this one. Fails too when the change cannot
/// be saved.
#[debug_handler]
pub async fn disable(
    State(ctx): State<AppContext>,
    session: AuthSession,
    Path(id): Path<String>,
) -> ApiResult {
    let access = session.authorize(&ctx, &MANAGE).await?;
    let row = tenant_extensions::Model::disable(&ctx.db, access.tenant_id(), &id)
        .await?
        .map_err(|err| extension_problem(&err))?;
    let enabled = enabled_by(&ctx, Some(access.tenant_id())).await?;
    let reader = Some((Some(access.tenant_id()), &enabled));
    answer(&ctx, StatusCode::OK, row, reader, EmptyMeta::default()).await
}
