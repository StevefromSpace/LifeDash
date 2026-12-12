//! LifeDash desktop: a local website served to the browser on this machine only.

use axum::{
    Router,
    http::{HeaderValue, header},
};
use std::{net::SocketAddr, path::PathBuf};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

/// Localhost only: other devices on the Wi-Fi cannot reach it.
const ADDR: ([u8; 4], u16) = ([127, 0, 0, 1], 3000);
const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'";

/// UI folder: `LIFEDASH_UI` env var, else the repo's `app/ui`.
// shortcut: default path points into the source tree, fine for dev; embed the UI in the binary when we package releases.
fn ui_dir() -> PathBuf {
    std::env::var_os("LIFEDASH_UI")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/ui")))
}

fn app(ui: PathBuf) -> Router {
    Router::new()
        .fallback_service(ServeDir::new(ui))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let addr = SocketAddr::from(ADDR);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("LifeDash running at http://{addr}");
    axum::serve(listener, app(ui_dir())).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    #[tokio::test]
    async fn serves_index_with_security_headers() {
        let res = app(ui_dir())
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()[header::CONTENT_SECURITY_POLICY], CSP);
        assert_eq!(res.headers()[header::X_FRAME_OPTIONS], "DENY");
    }

    #[tokio::test]
    async fn rejects_path_traversal() {
        let res = app(ui_dir())
            .oneshot(
                Request::get("/../../Cargo.toml")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_ne!(res.status(), 200);
    }
}
