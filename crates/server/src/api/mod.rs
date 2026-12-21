//! JSON API. Shared plumbing lives here; each module adds `api/<module>.rs` with
//! `pub fn routes() -> Router<AppState>` and one `.merge(...)` line in [`routes`].
//! There is no login: the server only listens on localhost (Host check in main.rs) and every
//! write needs the `x-lifedash` header (CSRF).

mod bills;
mod goals;
mod gym;
mod health;
mod invest;
mod ledger;
mod money;
mod plan;
mod tasks;
mod workbook;

use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request},
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use lifedash_core::store::{Store, StoreError};
use serde::Serialize;
use serde_json::json;

const MAX_BODY: usize = 1024 * 1024;
/// Custom header the UI sends on every write; cross-site forms can't set it.
pub const CSRF_HEADER: &str = "x-lifedash";

/// The one open database. `Store` is Send but not Sync, hence the Mutex.
#[derive(Clone)]
pub struct AppState {
    store: Arc<Mutex<Store>>,
    /// Last quick entry and when it was added: a double-click or retry within a few seconds is refused.
    last_entry: Arc<Mutex<Option<(String, std::time::Instant)>>>,
}

impl AppState {
    /// True when `key` equals the previous entry's key and it was added under 3 s ago;
    /// otherwise remembers `key` as the latest.
    fn is_duplicate_entry(&self, key: String) -> bool {
        let mut last = self.last_entry.lock().unwrap_or_else(|e| e.into_inner());
        let now = std::time::Instant::now();
        if let Some((k, at)) = last.as_ref()
            && *k == key
            && now.duration_since(*at).as_secs() < 3
        {
            return true;
        }
        *last = Some((key, now));
        false
    }

    pub fn new(store: Store) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            last_entry: Arc::new(Mutex::new(None)),
        }
    }
}

/// Error returned by handlers: status plus a short user-safe message (`{"error": ...}`).
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn new(code: StatusCode, msg: impl Into<String>) -> Self {
        Self(code, msg.into())
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        eprintln!("store error: {e}"); // details stay server-side
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "database error")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

/// Run `f` against the store on a blocking thread and return its value.
/// `?` on a `StoreError` inside `f` becomes a 500.
pub async fn run_store<T: Send + 'static>(
    st: &AppState,
    f: impl FnOnce(&mut Store) -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    let store = st.store.clone();
    tokio::task::spawn_blocking(move || {
        // A poisoned lock only means an earlier handler panicked; the Store is still valid.
        let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut guard)
    })
    .await
    .map_err(|e| {
        eprintln!("store task failed: {e}");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
    })?
}

/// Like [`run_store`] but wraps the result as a JSON response.
pub async fn with_store<T: Serialize + Send + 'static>(
    st: &AppState,
    f: impl FnOnce(&mut Store) -> Result<T, ApiError> + Send + 'static,
) -> Result<Json<T>, ApiError> {
    run_store(st, f).await.map(Json)
}

pub fn routes(state: AppState) -> Router {
    Router::new()
        // Lets the app tell a running LifeDash from some other program that owns the port.
        .route(
            "/api/health",
            axum::routing::get(|| async {
                Json(serde_json::json!({"app": "lifedash", "version": env!("CARGO_PKG_VERSION")}))
            }),
        )
        // Last updater result (written by the desktop app), so the UI can say "restart to update".
        .route(
            "/api/update-status",
            axum::routing::get(|| async {
                let status = std::fs::read_to_string(crate::data_dir().join("update-status.txt"))
                    .unwrap_or_default();
                Json(serde_json::json!({ "status": status.trim() }))
            }),
        )
        .merge(bills::routes())
        .merge(money::routes())
        .merge(ledger::routes())
        .merge(plan::routes())
        .merge(goals::routes())
        .merge(tasks::routes())
        .merge(invest::routes())
        .merge(gym::routes())
        .merge(health::routes())
        .merge(workbook::routes())
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn(csrf))
        .with_state(state)
}

async fn csrf(req: Request, next: Next) -> Response {
    if req.method() != Method::GET && !req.headers().contains_key(CSRF_HEADER) {
        return ApiError::new(StatusCode::FORBIDDEN, "missing request header").into_response();
    }
    next.run(req).await
}

#[cfg(test)]
pub(crate) mod test_util {
    use super::*;
    use axum::{body::Body, body::to_bytes, http::Request};
    use tower::ServiceExt;

    pub fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("t.db")).unwrap();
        for (n, k) in [("SBI", "bank"), ("Cash", "cash")] {
            store
                .add_account(n, k, 0, jiff::civil::date(2000, 1, 1))
                .unwrap();
        }
        (dir, AppState::new(store))
    }

    pub fn post(uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::post(uri)
            .header("content-type", "application/json")
            .header(CSRF_HEADER, "1")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    pub async fn send(app: &Router, req: Request<Body>) -> (StatusCode, serde_json::Value) {
        let res = app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::{test_util::*, *};
    use axum::{body::Body, http::Request};

    #[tokio::test]
    async fn writes_need_csrf_header() {
        let (_d, st) = test_state();
        let app = routes(st);
        let req = Request::post("/api/entry")
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        assert_eq!(send(&app, req).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn health_names_the_app() {
        let (_d, st) = test_state();
        let app = routes(st);
        let (code, body) = send(
            &app,
            Request::get("/api/health").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(
            (code, body["app"].as_str()),
            (StatusCode::OK, Some("lifedash"))
        );
    }

    #[tokio::test]
    async fn update_status_is_readable() {
        let (_d, st) = test_state();
        let app = routes(st);
        let (code, body) = send(
            &app,
            Request::get("/api/update-status")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(code, StatusCode::OK);
        assert!(body["status"].is_string());
    }
}
