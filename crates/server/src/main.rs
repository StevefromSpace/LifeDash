//! LifeDash desktop: a local website served to the browser on this machine only.

mod api;

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use lifedash_core::store::Store;
use std::{net::SocketAddr, path::PathBuf, process::ExitCode};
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

/// Encrypted DB: `LIFEDASH_DB` env var, else `%APPDATA%/LifeDash/lifedash.db` (key in `<db>.key`).
fn db_path() -> PathBuf {
    std::env::var_os("LIFEDASH_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join("LifeDash")
                .join("lifedash.db")
        })
}

/// Blocks DNS-rebinding: a hostile page can't reach us through its own domain name.
async fn local_host_only(req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let name = host.rsplit_once(':').map_or(host, |(n, _)| n);
    if name == "127.0.0.1" || name == "localhost" {
        next.run(req).await
    } else {
        (StatusCode::MISDIRECTED_REQUEST, "bad host").into_response()
    }
}

fn app(ui: PathBuf, state: api::AppState) -> Router {
    api::routes(state)
        .fallback_service(ServeDir::new(ui))
        .layer(middleware::from_fn(local_host_only))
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
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("LifeDash can't start: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let addr = SocketAddr::from(ADDR);
    let db = db_path();
    // Opens (or on first run creates) the DB with the key from `<db>.key`.
    let store = Store::open_keyed(&db)?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("LifeDash running at http://{addr} (data: {})", db.display());
    axum::serve(listener, app(ui_dir(), api::AppState::new(store))).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    fn test_app() -> (tempfile::TempDir, Router) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        let app = app(ui_dir(), api::AppState::new(store));
        (dir, app)
    }

    fn get(uri: &str, host: &str) -> Request<Body> {
        Request::get(uri)
            .header(header::HOST, host)
            .body(Body::empty())
            .unwrap()
    }

    #[tokio::test]
    async fn serves_index_with_security_headers() {
        let (_d, app) = test_app();
        let res = app.oneshot(get("/", "127.0.0.1:3000")).await.unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()[header::CONTENT_SECURITY_POLICY], CSP);
        assert_eq!(res.headers()[header::X_FRAME_OPTIONS], "DENY");
    }

    #[tokio::test]
    async fn rejects_path_traversal() {
        let (_d, app) = test_app();
        let res = app
            .oneshot(get("/../../Cargo.toml", "localhost:3000"))
            .await
            .unwrap();
        assert_ne!(res.status(), 200);
    }

    #[tokio::test]
    async fn rejects_foreign_host() {
        let (_d, app) = test_app();
        for host in ["evil.example:3000", "127.0.0.1.evil.example", ""] {
            let res = app
                .clone()
                .oneshot(get("/api/txns?from=2026-01-01&to=2026-01-02", host))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::MISDIRECTED_REQUEST, "{host}");
        }
    }
}
