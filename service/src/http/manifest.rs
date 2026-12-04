//! `GET /manifest.yaml`: the extension manifest, which IAM fetches.
//!
//! The file is `manifest.yaml` at the root of this repository, compiled in, so the service answers
//! without the frontend running. It is written out in full except `remote`, the address of the
//! frontend's Module Federation manifest, which depends on where the service is deployed: it is
//! `EXTENSION_URL` plus `/mf/mf-manifest.json`, filled in when the request is served.

use axum::{
    http::header::{CACHE_CONTROL, CONTENT_TYPE},
    response::IntoResponse,
};
use loco_rs::prelude::*;

/// The manifest as written in the repository.
const TEMPLATE: &str = include_str!("../../../manifest.yaml");

/// The one placeholder in it.
const REMOTE: &str = "${remote}";

/// The frontend's port when `FRONTEND_PORT` is not set: `port` in `federation/extension.json`.
const DEFAULT_FRONTEND_PORT: &str = "3001";

/// The route, mounted in `App::routes`. It sits outside `/v1`: IAM fetches this address as it is
/// configured, and it needs no session.
#[must_use]
pub fn routes() -> Routes {
    Routes::new().add("/manifest.yaml", get(show))
}

/// The manifest, with `remote` filled from the environment.
pub async fn show() -> impl IntoResponse {
    let body = render(
        std::env::var("EXTENSION_URL").ok().as_deref(),
        std::env::var("FRONTEND_PORT").ok().as_deref(),
    );
    (
        [
            (CONTENT_TYPE, "application/yaml; charset=utf-8"),
            (CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
}

/// The manifest for a frontend at `extension_url`, the address where the browser reaches it. Unset
/// or empty, that is `http://localhost:<frontend_port>`.
fn render(extension_url: Option<&str>, frontend_port: Option<&str>) -> String {
    let localhost = || {
        format!(
            "http://localhost:{}",
            frontend_port
                .map(str::trim)
                .filter(|port| !port.is_empty())
                .unwrap_or(DEFAULT_FRONTEND_PORT)
        )
    };
    let base = extension_url
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map_or_else(localhost, |url| url.trim_end_matches('/').to_owned());
    TEMPLATE.replace(REMOTE, &format!("{base}/mf/mf-manifest.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_follows_extension_url() {
        let manifest = render(Some("https://erp.example.com/ext/"), None);
        assert!(manifest.contains("remote: https://erp.example.com/ext/mf/mf-manifest.json"));
    }

    #[test]
    fn remote_defaults_to_the_frontend_port() {
        let manifest = render(None, Some("4999"));
        assert!(manifest.contains("remote: http://localhost:4999/mf/mf-manifest.json"));
        let manifest = render(Some(" "), None);
        assert!(manifest.contains(&format!(
            "remote: http://localhost:{DEFAULT_FRONTEND_PORT}/mf/mf-manifest.json"
        )));
    }

    #[test]
    fn nothing_is_left_to_fill() {
        assert!(!render(None, None).contains("${"));
    }

    /// `scripts/version.py` writes the version into both files.
    #[test]
    fn version_is_the_crates() {
        let line = format!("\nversion: \"{}\"\n", env!("CARGO_PKG_VERSION"));
        assert!(TEMPLATE.contains(&line), "manifest.yaml needs {line:?}");
    }
}
