//! Serves the phone page and finds the Tailscale address.

use crate::config::which;
use crate::daemon::{ws_handler, Ctx};
use anyhow::{bail, Context, Result};
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use std::net::IpAddr;
use std::path::PathBuf;

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn asset(mime: &'static str, body: impl IntoResponse) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
}

macro_rules! file {
    ($mime:literal, $path:literal) => {
        get(|| async { asset($mime, include_str!(concat!("../web/", $path))) })
    };
}

pub fn router(ctx: Ctx) -> Router {
    Router::new()
        .route("/", file!("text/html; charset=utf-8", "index.html"))
        .route("/app.js", file!("text/javascript; charset=utf-8", "app.js"))
        .route("/style.css", file!("text/css; charset=utf-8", "style.css"))
        .route(
            "/xterm.js",
            file!("text/javascript; charset=utf-8", "vendor/xterm.js"),
        )
        .route(
            "/addon-fit.js",
            file!("text/javascript; charset=utf-8", "vendor/addon-fit.js"),
        )
        .route(
            "/xterm.css",
            file!("text/css; charset=utf-8", "vendor/xterm.css"),
        )
        .route(
            "/i18n.json",
            get(|| async { asset("application/json", crate::i18n::for_web()) }),
        )
        .route("/ws", get(ws_handler))
        .with_state(ctx)
}

/// The address of this computer in the Tailscale network.
pub async fn tailscale_ip() -> Result<IpAddr> {
    let exe = which("tailscale")
        .or_else(|| {
            let p = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
            p.exists().then_some(p)
        })
        .context(later!("Tailscale not found. Install it from tailscale.com"))?;
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::process::Command::new(exe)
            .args(["status", "--json"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context(later!("Tailscale does not respond"))??;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)
        .context(later!("Tailscale is not running. Open the app"))?;
    match v["BackendState"].as_str() {
        Some("Running") => {}
        Some("NeedsLogin") => bail!(later!("You are not signed in to Tailscale")),
        _ => bail!(later!(
            "Tailscale is off. Turn it on and the page will come up by itself"
        )),
    }
    v["Self"]["TailscaleIPs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|ip| ip.as_str()?.parse::<IpAddr>().ok())
        .find(IpAddr::is_ipv4)
        .context(later!("Tailscale gave this computer no address"))
}
