//! JSON API for the local website. One user, one unlocked session at a time.
//! The unlock password is the SQLCipher key; it is never stored.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use jiff::civil::Date;
use lifedash_core::{
    entry,
    money::{Direction, Source, Status, Txn},
    sheet,
    store::{Store, StoreError},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

const MIN_PASSWORD: usize = 8;
const WRONG_PASSWORD_DELAY: Duration = Duration::from_secs(1);
const MAX_UPLOAD: usize = 10 * 1024 * 1024;
/// Custom header the UI sends on every write; cross-site forms can't set it.
pub const CSRF_HEADER: &str = "x-lifedash";

struct Session {
    sid: String,
    store: Store,
}

#[derive(Clone)]
pub struct AppState {
    db: PathBuf,
    session: Arc<Mutex<Option<Session>>>,
}

impl AppState {
    pub fn new(db: PathBuf) -> Self {
        Self {
            db,
            session: Arc::new(Mutex::new(None)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Session>> {
        // A poisoned lock only means a handler panicked; the Store itself is still valid.
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }
}

type ApiResult = Result<Response, (StatusCode, Json<serde_json::Value>)>;

fn fail(code: StatusCode, msg: &str) -> (StatusCode, Json<serde_json::Value>) {
    (code, Json(json!({ "error": msg })))
}

fn db_fail(e: StoreError) -> (StatusCode, Json<serde_json::Value>) {
    eprintln!("store error: {e}");
    fail(StatusCode::INTERNAL_SERVER_ERROR, "database error")
}

pub fn routes(state: AppState) -> Router {
    Router::new()
        .route("/api/status", get(status))
        .route("/api/unlock", post(unlock))
        .route("/api/lock", post(lock))
        .route("/api/txns", get(list))
        .route("/api/txns/{id}/delete", post(delete))
        .route("/api/entry", post(add_entry))
        .route("/api/import/sheet", post(import_sheet))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD))
        .layer(middleware::from_fn(csrf))
        .with_state(state)
}

async fn csrf(req: Request, next: Next) -> Response {
    if req.method() != Method::GET && !req.headers().contains_key(CSRF_HEADER) {
        return fail(StatusCode::FORBIDDEN, "missing request header").into_response();
    }
    next.run(req).await
}

fn sid(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix("sid="))
}

/// Run `f` with the store if the request carries the live session cookie.
fn with_store<T>(
    st: &AppState,
    headers: &HeaderMap,
    f: impl FnOnce(&mut Store) -> Result<T, (StatusCode, Json<serde_json::Value>)>,
) -> Result<T, (StatusCode, Json<serde_json::Value>)> {
    let mut guard = st.lock();
    match (guard.as_mut(), sid(headers)) {
        (Some(s), Some(c)) if s.sid == c => f(&mut s.store),
        _ => Err(fail(StatusCode::UNAUTHORIZED, "locked")),
    }
}

async fn status(State(st): State<AppState>, headers: HeaderMap) -> Json<serde_json::Value> {
    let unlocked = with_store(&st, &headers, |_| Ok(())).is_ok();
    Json(json!({ "exists": st.db.exists(), "unlocked": unlocked }))
}

#[derive(Deserialize)]
struct UnlockReq {
    password: String,
}

async fn unlock(State(st): State<AppState>, Json(req): Json<UnlockReq>) -> ApiResult {
    if req.password.chars().count() < MIN_PASSWORD {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "password must be at least 8 characters",
        ));
    }
    if let Some(dir) = st.db.parent() {
        std::fs::create_dir_all(dir).map_err(|e| {
            eprintln!("create data dir: {e}");
            fail(
                StatusCode::INTERNAL_SERVER_ERROR,
                "can't create data folder",
            )
        })?;
    }
    let db = st.db.clone();
    let opened = tokio::task::spawn_blocking(move || Store::open(&db, &req.password))
        .await
        .map_err(|_| fail(StatusCode::INTERNAL_SERVER_ERROR, "unlock failed"))?;
    let store = match opened {
        Ok(s) => s,
        Err(StoreError::WrongKey) => {
            tokio::time::sleep(WRONG_PASSWORD_DELAY).await;
            return Err(fail(StatusCode::UNAUTHORIZED, "wrong password"));
        }
        Err(e) => return Err(db_fail(e)),
    };
    let sid = uuid::Uuid::new_v4().simple().to_string();
    *st.lock() = Some(Session {
        sid: sid.clone(),
        store,
    });
    let cookie = format!("sid={sid}; HttpOnly; SameSite=Strict; Path=/");
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({ "ok": true }))).into_response())
}

async fn lock(State(st): State<AppState>, headers: HeaderMap) -> ApiResult {
    with_store(&st, &headers, |_| Ok(()))?;
    *st.lock() = None;
    Ok(Json(json!({ "ok": true })).into_response())
}

#[derive(Serialize)]
struct TxnView<'a> {
    id: &'a str,
    account: &'a str,
    date: String,
    amount_minor: i64,
    credit: bool,
    category: Option<&'a str>,
    narration: &'a str,
    status: &'static str,
}

fn view(t: &Txn) -> TxnView<'_> {
    TxnView {
        id: &t.id,
        account: &t.account,
        date: t.date.to_string(),
        amount_minor: t.amount_minor,
        credit: t.direction == Direction::Credit,
        category: t.category.as_deref(),
        narration: &t.narration,
        status: match t.status {
            Status::Provisional => "provisional",
            Status::Confirmed => "confirmed",
            Status::NeedsReview => "needs_review",
        },
    }
}

#[derive(Deserialize)]
struct Range {
    from: Date,
    to: Date,
}

async fn list(State(st): State<AppState>, headers: HeaderMap, Query(r): Query<Range>) -> ApiResult {
    let txns = with_store(&st, &headers, |s| {
        s.list_between(r.from, r.to).map_err(db_fail)
    })?;
    Ok(Json(txns.iter().map(view).collect::<Vec<_>>()).into_response())
}

async fn delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult {
    match with_store(&st, &headers, |s| s.delete_txn(&id).map_err(db_fail))? {
        true => Ok(Json(json!({ "ok": true })).into_response()),
        false => Err(fail(StatusCode::NOT_FOUND, "no such entry")),
    }
}

#[derive(Deserialize)]
struct EntryReq {
    date: Date,
    text: String,
}

/// Quick entry in the owner's sheet syntax. Category "Income" is money in; the rest is spending.
fn entry_txns(req: &EntryReq) -> Result<Vec<Txn>, entry::EntryError> {
    Ok(entry::parse(&req.text)?
        .into_iter()
        .map(|p| Txn {
            id: uuid::Uuid::now_v7().to_string(),
            account: sheet::ACCOUNT.into(),
            date: req.date,
            amount_minor: p.amount_minor,
            currency: "INR".into(),
            direction: if p.category.eq_ignore_ascii_case("income") {
                Direction::Credit
            } else {
                Direction::Debit
            },
            rrn: None,
            narration: req.text.trim().into(),
            category: Some(p.category),
            notes: None,
            source: Source::Manual,
            status: Status::Confirmed,
            line_key: None,
        })
        .collect())
}

async fn add_entry(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<EntryReq>,
) -> ApiResult {
    let txns = entry_txns(&req).map_err(|_| {
        fail(
            StatusCode::BAD_REQUEST,
            "use the form Food(198) + Travel(40)",
        )
    })?;
    let added = with_store(&st, &headers, |s| s.insert_new(&txns).map_err(db_fail))?;
    Ok(Json(json!({ "added": added })).into_response())
}

#[derive(Deserialize)]
struct YearQ {
    year: i16,
}

async fn import_sheet(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<YearQ>,
    body: Bytes,
) -> ApiResult {
    if !(2000..=2100).contains(&q.year) {
        return Err(fail(StatusCode::BAD_REQUEST, "year out of range"));
    }
    // Check the session before doing the parsing work.
    with_store(&st, &headers, |_| Ok(()))?;
    let txns = sheet::import(&body, q.year)
        .map_err(|_| fail(StatusCode::BAD_REQUEST, "not a readable .xlsx export"))?;
    let review = txns
        .iter()
        .filter(|t| t.status == Status::NeedsReview)
        .count();
    let added = with_store(&st, &headers, |s| s.insert_new(&txns).map_err(db_fail))?;
    Ok(Json(json!({ "read": txns.len(), "added": added, "needs_review": review })).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    struct T {
        _dir: tempfile::TempDir,
        app: Router,
    }

    fn setup() -> T {
        let dir = tempfile::tempdir().unwrap();
        let app = routes(AppState::new(dir.path().join("sub").join("t.db")));
        T { _dir: dir, app }
    }

    fn post(uri: &str, body: serde_json::Value, cookie: Option<&str>) -> Request<Body> {
        let mut b = Request::post(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(CSRF_HEADER, "1");
        if let Some(c) = cookie {
            b = b.header(header::COOKIE, c);
        }
        b.body(Body::from(body.to_string())).unwrap()
    }

    async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, serde_json::Value) {
        let res = app.clone().oneshot(req).await.unwrap();
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (
            status,
            headers,
            serde_json::from_slice(&bytes).unwrap_or_default(),
        )
    }

    async fn unlock_cookie(app: &Router, pw: &str) -> String {
        let (code, h, _) = send(app, post("/api/unlock", json!({ "password": pw }), None)).await;
        assert_eq!(code, StatusCode::OK);
        let c = h[header::SET_COOKIE].to_str().unwrap();
        assert!(c.contains("HttpOnly") && c.contains("SameSite=Strict"));
        c.split(';').next().unwrap().to_string()
    }

    #[tokio::test]
    async fn locked_by_default_and_short_password_rejected() {
        let t = setup();
        let get = Request::get("/api/txns?from=2026-01-01&to=2026-12-31")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&t.app, get).await.0, StatusCode::UNAUTHORIZED);
        let (code, ..) = send(
            &t.app,
            post("/api/unlock", json!({ "password": "short" }), None),
        )
        .await;
        assert_eq!(code, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn writes_need_csrf_header() {
        let t = setup();
        let req = Request::post("/api/unlock")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "password": "long enough" }).to_string()))
            .unwrap();
        assert_eq!(send(&t.app, req).await.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn entry_list_delete_lock_flow() {
        let t = setup();
        let c = unlock_cookie(&t.app, "correct horse").await;
        let (code, _, v) = send(
            &t.app,
            post(
                "/api/entry",
                json!({ "date": "2026-12-13", "text": "Food(198) + Income(500)" }),
                Some(&c),
            ),
        )
        .await;
        assert_eq!((code, v["added"].as_u64()), (StatusCode::OK, Some(2)));

        let bad = post(
            "/api/entry",
            json!({ "date": "2026-12-13", "text": "Snacks(60" }),
            Some(&c),
        );
        assert_eq!(send(&t.app, bad).await.0, StatusCode::BAD_REQUEST);

        let get = |c: &str| {
            Request::get("/api/txns?from=2026-12-01&to=2026-12-31")
                .header(header::COOKIE, c)
                .body(Body::empty())
                .unwrap()
        };
        let (_, _, rows) = send(&t.app, get(&c)).await;
        let rows = rows.as_array().unwrap().clone();
        assert_eq!(rows.len(), 2);
        let income = rows.iter().find(|r| r["category"] == "Income").unwrap();
        assert_eq!(income["credit"], true);

        let id = rows[0]["id"].as_str().unwrap();
        let (code, ..) = send(
            &t.app,
            post(&format!("/api/txns/{id}/delete"), json!({}), Some(&c)),
        )
        .await;
        assert_eq!(code, StatusCode::OK);
        assert_eq!(send(&t.app, get(&c)).await.2.as_array().unwrap().len(), 1);

        assert_eq!(
            send(&t.app, post("/api/lock", json!({}), Some(&c))).await.0,
            StatusCode::OK
        );
        assert_eq!(send(&t.app, get(&c)).await.0, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn wrong_password_and_stale_cookie_rejected() {
        let t = setup();
        let old = unlock_cookie(&t.app, "correct horse").await;
        let (code, ..) = send(
            &t.app,
            post("/api/unlock", json!({ "password": "wrong horse" }), None),
        )
        .await;
        assert_eq!(code, StatusCode::UNAUTHORIZED);
        let _new = unlock_cookie(&t.app, "correct horse").await;
        // Unlocking again replaces the session, so the old cookie stops working.
        assert_eq!(
            send(&t.app, post("/api/lock", json!({}), Some(&old)))
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn sheet_import_rejects_garbage() {
        let t = setup();
        let c = unlock_cookie(&t.app, "correct horse").await;
        let req = Request::post("/api/import/sheet?year=2026")
            .header(CSRF_HEADER, "1")
            .header(header::COOKIE, &c)
            .body(Body::from("not xlsx"))
            .unwrap();
        assert_eq!(send(&t.app, req).await.0, StatusCode::BAD_REQUEST);
    }
}
