//! Reading a `manifest.yaml` and checking everything that needs no database.

use std::collections::HashSet;

use semver::{Version, VersionReq};

use super::manifest::{
    split_full_key, Frontend, LocalizedText, Manifest, MenuItem, SettingsMenuItem,
};
use crate::models::tenants::PLATFORM_KEY;

/// The version of the core API that `core_api` ranges are matched against.
pub const CORE_API_VERSION: Version = Version::new(1, 0, 0);

/// The extensions installed with the platform, all the `zerpto` tenant's.
///
/// Their keys cannot be registered. `billing` is reserved here although this
/// edition does not ship it: a service that extends this one adds it.
pub const CORE_KEYS: [&str; 4] = ["iam", "reference-data", "billing", "relay"];

/// The sidebar groups the core owns.
pub const GROUPS: [&str; 6] = [
    "sales",
    "purchases",
    "inventory",
    "accounting",
    "tax-assets",
    "catalog",
];

/// The groups of the tenant settings menu the core owns.
pub const SETTINGS_GROUPS: [&str; 4] = ["organization", "finance", "developers", "billing"];

/// Why a manifest was refused. Each carries a sentence for the operator.
#[derive(Debug, PartialEq, Eq)]
pub enum ManifestError {
    Invalid(String),
    CoreApiUnsupported(String),
    /// A permission, menu key or event declared twice.
    KeyCollision(String),
    /// Another extension's permission, with the extension neither core nor in
    /// `requires.services`.
    UndeclaredDependency(String),
    /// A permission that the extension it belongs to does not declare.
    UnknownPermission(String),
}

type Outcome = Result<(), ManifestError>;

fn invalid(message: impl Into<String>) -> ManifestError {
    ManifestError::Invalid(message.into())
}

/// A slug such as `order` or `sales-orders`.
fn is_slug(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_lowercase())
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `parts` slugs joined by dots.
fn is_dotted(value: &str, parts: usize) -> bool {
    value.split('.').count() == parts && value.split('.').all(is_slug)
}

/// `parts` names joined by dots, each of lowercase letters, digits, dashes and
/// underscores, as in event subjects.
fn is_subject(value: &str, parts: usize) -> bool {
    value.split('.').count() == parts
        && value.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_lowercase())
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        })
}

/// Whether `owner`'s extension `key` is installed with the platform.
#[must_use]
pub fn is_core(owner: &str, key: &str) -> bool {
    owner == PLATFORM_KEY && CORE_KEYS.contains(&key)
}

/// The tenant key, extension key and `{resource}.{action}` of a four-part
/// permission key.
#[must_use]
pub fn permission_parts(permission: &str) -> Option<(&str, &str, &str)> {
    if !is_dotted(permission, 4) {
        return None;
    }
    let (owner, rest) = permission.split_once('.')?;
    let (key, short) = rest.split_once('.')?;
    Some((owner, key, short))
}

/// The four-part permission keys the manifest names: those it relies on and
/// those its menu entries ask for.
#[must_use]
pub fn referenced_permissions(manifest: &Manifest) -> Vec<&str> {
    let mut keys: Vec<&str> = manifest
        .requires
        .permissions
        .iter()
        .map(String::as_str)
        .collect();
    if let Some(frontend) = &manifest.frontend {
        keys.extend(
            frontend
                .menu
                .iter()
                .filter_map(|item| item.permission.as_deref())
                .chain(
                    frontend
                        .settings_menu
                        .iter()
                        .map(|item| item.permission.as_str()),
                )
                .filter(|key| permission_parts(key).is_some()),
        );
    }
    keys
}

/// Whether `requires.services` lists `owner`'s extension `key`.
#[must_use]
pub fn requires(manifest: &Manifest, owner: &str, key: &str) -> bool {
    manifest
        .requires
        .service_keys()
        .into_iter()
        .filter_map(split_full_key)
        .any(|listed| listed == (owner, key))
}

/// Reads the YAML of a manifest. It is not checked yet: see [`check`].
///
/// # Errors
///
/// `Invalid` when it is not YAML of the manifest's shape.
pub fn parse(yaml: &str) -> Result<Manifest, ManifestError> {
    serde_yaml_ng::from_str(yaml)
        .map_err(|err| invalid(format!("The manifest could not be read: {err}.")))
}

/// One entry of `requires.services` as the tenant key, the extension key and the
/// version range.
///
/// # Errors
///
/// `Invalid` when it is not `@<tenant>/<key> <range>`.
pub fn requirement(entry: &str) -> Result<(&str, &str, VersionReq), ManifestError> {
    let bad = || {
        invalid(format!(
            "`{entry}` in `requires.services` must be like `@zerpto/partner >=1.0`."
        ))
    };
    let (full_key, range) = entry
        .trim()
        .split_once(char::is_whitespace)
        .ok_or_else(bad)?;
    let (owner, key) = split_full_key(full_key).ok_or_else(bad)?;
    if !is_slug(owner) || !is_slug(key) {
        return Err(bad());
    }
    let range = VersionReq::parse(range.trim()).map_err(|_| bad())?;
    Ok((owner, key, range))
}

fn check_header(manifest: &Manifest) -> Outcome {
    if !is_slug(&manifest.key) {
        return Err(invalid(
            "`key` must be lowercase letters, digits and dashes, starting with a letter.",
        ));
    }
    if manifest.name.trim().is_empty() || manifest.description.trim().is_empty() {
        return Err(invalid("`name` and `description` are required."));
    }
    if Version::parse(&manifest.version).is_err() {
        return Err(invalid(
            "`version` must be a semantic version, such as 1.2.0.",
        ));
    }
    let range = VersionReq::parse(&manifest.core_api)
        .map_err(|_| invalid("`core_api` must be a version range, such as ^1."))?;
    if !range.matches(&CORE_API_VERSION) {
        return Err(ManifestError::CoreApiUnsupported(format!(
            "The extension needs core API `{}`, and this platform has {CORE_API_VERSION}.",
            manifest.core_api
        )));
    }
    Ok(())
}

fn check_requires(manifest: &Manifest) -> Outcome {
    let mut seen = HashSet::new();
    for entry in &manifest.requires.services {
        let (owner, key, _) = requirement(entry)?;
        if is_core(owner, key) || !seen.insert((owner, key)) {
            return Err(invalid(format!(
                "`requires.services` cannot list `@{owner}/{key}`: it is a core extension or listed twice."
            )));
        }
    }
    if let Some(topic) = manifest
        .requires
        .topics
        .iter()
        .find(|topic| !is_subject(topic, 4))
    {
        return Err(invalid(format!(
            "`{topic}` must be `{{tenant}}.{{extension}}.{{entity}}.{{event}}`."
        )));
    }
    if let Some(key) = manifest
        .requires
        .permissions
        .iter()
        .find(|key| permission_parts(key).is_none())
    {
        return Err(invalid(format!(
            "`{key}` must be `{{tenant}}.{{extension}}.{{resource}}.{{action}}`."
        )));
    }
    Ok(())
}

/// A name the extension may declare only once.
fn once<'a>(seen: &mut HashSet<&'a str>, name: &'a str) -> Outcome {
    if !seen.insert(name) {
        return Err(ManifestError::KeyCollision(format!(
            "`{name}` is declared twice."
        )));
    }
    Ok(())
}

fn check_backend(manifest: &Manifest) -> Outcome {
    let mut permissions = HashSet::new();
    for permission in &manifest.backend.permissions {
        if !is_dotted(&permission.key, 2) {
            return Err(invalid(format!(
                "`{}` must be `{{resource}}.{{action}}`.",
                permission.key
            )));
        }
        if permission.description.trim().is_empty() {
            return Err(invalid(format!(
                "`{}` needs a description.",
                permission.key
            )));
        }
        once(&mut permissions, &permission.key)?;
    }
    let mut events = HashSet::new();
    for event in &manifest.backend.publishes {
        if !is_subject(event, 2) {
            return Err(invalid(format!(
                "`{event}` must be `{{entity}}.{{event}}`."
            )));
        }
        once(&mut events, event)?;
    }
    Ok(())
}

/// Whether the manifest declares the permission `{resource}.{action}`.
#[must_use]
pub fn declares(manifest: &Manifest, short: &str) -> bool {
    manifest
        .backend
        .permissions
        .iter()
        .any(|permission| permission.key == short)
}

/// A menu entry's `permission`: one of the extension's own, which it declares,
/// or a four-part key.
fn check_entry_permission(manifest: &Manifest, entry: &str, permission: &str) -> Outcome {
    if is_dotted(permission, 2) {
        if !declares(manifest, permission) {
            return Err(ManifestError::UnknownPermission(format!(
                "Menu entry `{entry}` asks for `{permission}`, which `backend.permissions` does not declare."
            )));
        }
        return Ok(());
    }
    if permission_parts(permission).is_none() {
        return Err(invalid(format!(
            "Menu entry `{entry}` needs a `permission` key."
        )));
    }
    Ok(())
}

/// Another extension's permission needs that extension to be core or listed. One
/// that carries this extension's own key is the registry's to check, since the
/// manifest does not say who owns it.
fn check_references(manifest: &Manifest) -> Outcome {
    for permission in referenced_permissions(manifest) {
        let Some((owner, key, _)) = permission_parts(permission) else {
            continue;
        };
        if key != manifest.key && !is_core(owner, key) && !requires(manifest, owner, key) {
            return Err(ManifestError::UndeclaredDependency(format!(
                "`{permission}` belongs to `@{owner}/{key}`, which `requires.services` does not list."
            )));
        }
    }
    Ok(())
}

fn check_appearance(key: &str, icon: &str, label: &LocalizedText) -> Outcome {
    if icon.trim().is_empty() || label.en.trim().is_empty() || label.id.trim().is_empty() {
        return Err(invalid(format!(
            "Menu entry `{key}` needs an `icon` and a label in `en` and `id`."
        )));
    }
    Ok(())
}

/// A `core` extension may leave out `group` (a top-level entry) and
/// `permission` (every signed-in user sees it).
fn check_menu_item(item: &MenuItem, core: bool) -> Outcome {
    let key = &item.key;
    if !is_slug(key) {
        return Err(invalid(format!(
            "Menu key `{key}` must be a short name such as `sales-orders`."
        )));
    }
    if !item
        .group
        .as_deref()
        .map_or(core, |group| GROUPS.contains(&group))
    {
        return Err(invalid(format!(
            "Menu entry `{key}` needs a `group`, one of {}.",
            GROUPS.join(", ")
        )));
    }
    if item.permission.is_none() && !core {
        return Err(invalid(format!(
            "Menu entry `{key}` needs a `permission` key."
        )));
    }
    check_appearance(key, &item.icon, &item.label)?;
    let routes = std::iter::once(&item.route).chain(item.create_route.as_ref());
    for route in routes {
        // `//host` would leave the app.
        if !route.starts_with('/') || route.starts_with("//") {
            return Err(invalid(format!(
                "Menu entry `{key}` has a route that is not an app path."
            )));
        }
    }
    Ok(())
}

fn check_settings_item(item: &SettingsMenuItem) -> Outcome {
    let key = &item.key;
    if !is_slug(key) {
        return Err(invalid(format!(
            "Settings menu key `{key}` must be a short name such as `purchasing-settings`."
        )));
    }
    if item
        .group
        .as_deref()
        .is_some_and(|group| !SETTINGS_GROUPS.contains(&group))
    {
        return Err(invalid(format!(
            "Settings entry `{key}` has an unknown `group`; use one of {}, or null.",
            SETTINGS_GROUPS.join(", ")
        )));
    }
    check_appearance(key, &item.icon, &item.label)?;
    if !item.route.starts_with("/settings/") {
        return Err(invalid(format!(
            "Settings entry `{key}` needs a route under `/settings/`."
        )));
    }
    Ok(())
}

/// The app the web app loads: complete, or (core extensions only) left out.
fn check_remote(key: &str, frontend: &Frontend) -> Outcome {
    let none = frontend.mode.is_none()
        && frontend.remote.is_none()
        && frontend.expose.is_none()
        && frontend.shared.is_none();
    if none && CORE_KEYS.contains(&key) {
        return Ok(());
    }
    let remote_is_url = frontend.remote.as_deref().is_some_and(|remote| {
        reqwest::Url::parse(remote).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
    });
    let exposes = frontend
        .expose
        .as_deref()
        .is_some_and(|expose| !expose.trim().is_empty());
    if frontend.mode.is_none() || frontend.shared.is_none() || !remote_is_url || !exposes {
        return Err(invalid(
            "`frontend` needs `mode`, an http(s) `remote` address, an `expose` name and `shared`.",
        ));
    }
    Ok(())
}

fn check_frontend(manifest: &Manifest) -> Outcome {
    let Some(frontend) = &manifest.frontend else {
        return Ok(());
    };
    check_remote(&manifest.key, frontend)?;
    // An entry key is used once across both menus.
    let mut keys = HashSet::new();
    let core = CORE_KEYS.contains(&manifest.key.as_str());
    for item in &frontend.menu {
        check_menu_item(item, core)?;
        if let Some(permission) = &item.permission {
            check_entry_permission(manifest, &item.key, permission)?;
        }
        once(&mut keys, &item.key)?;
    }
    for item in &frontend.settings_menu {
        check_settings_item(item)?;
        check_entry_permission(manifest, &item.key, &item.permission)?;
        once(&mut keys, &item.key)?;
    }
    Ok(())
}

/// Checks a manifest on its own. Whether the extensions it requires exist is
/// the registry's to check.
///
/// # Errors
///
/// The first [`ManifestError`] found.
pub fn check(manifest: &Manifest) -> Outcome {
    check_header(manifest)?;
    check_requires(manifest)?;
    check_backend(manifest)?;
    check_frontend(manifest)?;
    check_references(manifest)
}
