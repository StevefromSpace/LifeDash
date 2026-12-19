//! LifeDash local server: the API and the UI, reachable from this machine only. Used by the
//! `lifedash-server` binary (browser mode) and embedded in the Windows app.

mod api;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use lifedash_core::store::Store;
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

/// Localhost only: other devices on the Wi-Fi cannot reach it.
const DEFAULT_PORT: u16 = 3000;

/// Port: `LIFEDASH_PORT` (for running a second copy on scratch data), else 3000.
fn port() -> u16 {
    std::env::var("LIFEDASH_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

/// Where the default server listens; the Windows app falls back to it when it is already running.
pub fn default_url() -> String {
    format!("http://127.0.0.1:{}", port())
}
const CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'";

/// UI folder: `LIFEDASH_UI` env var, else the repo's `app/ui`.
// shortcut: default path points into the source tree, fine for dev; embed the UI in the binary when we package releases.
pub fn ui_dir() -> PathBuf {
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

/// Folder holding the database, its key and the backups.
pub fn data_dir() -> PathBuf {
    db_path()
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Copy of the database (plus its key) taken right before an update replaces the program, so a bad
/// update can always be undone by hand. Called by the app's updater; an error means "do not update".
pub fn backup_before_update(version: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let db = db_path();
    pre_update_backup(&Store::open_keyed(&db)?, &db, version)
}

fn pre_update_backup(
    store: &Store,
    db: &Path,
    version: &str,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let safe: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .collect();
    let dir = db.with_file_name("backups");
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("pre-update-{safe}.db"));
    if !dest.exists() {
        store.backup_into(&dest)?;
    }
    std::fs::copy(
        lifedash_core::keyfile::key_path(db),
        dir.join("lifedash.db.key"),
    )?;
    Ok(dest)
}

/// Extra allowed host name, e.g. the laptop's Tailscale name `laptop.tail1234.ts.net`, so the
/// phone can reach us through `tailscale serve` (which proxies to 127.0.0.1 over the tailnet).
fn extra_host() -> Option<String> {
    std::env::var("LIFEDASH_HOST")
        .ok()
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
}

/// Blocks DNS-rebinding: a hostile page can't reach us through its own domain name.
async fn local_host_only(
    State(extra): State<Option<String>>,
    req: Request,
    next: Next,
) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let name = host.rsplit_once(':').map_or(host, |(n, _)| n);
    if name == "127.0.0.1"
        || name == "localhost"
        || extra
            .as_deref()
            .is_some_and(|e| name.eq_ignore_ascii_case(e))
    {
        next.run(req).await
    } else {
        (StatusCode::MISDIRECTED_REQUEST, "bad host").into_response()
    }
}

fn app(ui: PathBuf, state: api::AppState, extra_host: Option<String>) -> Router {
    api::routes(state)
        .fallback_service(ServeDir::new(ui))
        .layer(middleware::from_fn_with_state(extra_host, local_host_only))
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

/// Days of daily backups kept in `<db dir>/backups`.
const KEEP_BACKUPS: usize = 14;

/// Makes today's backup if missing, copies the key beside it (so the folder alone can restore),
/// and deletes the oldest backups beyond [`KEEP_BACKUPS`].
fn daily_backup(store: &Store, db: &Path, today: &str) -> Result<(), Box<dyn std::error::Error>> {
    let dir = db.with_file_name("backups");
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("lifedash-{today}.db"));
    if !dest.exists() {
        store.backup_into(&dest)?;
        std::fs::copy(
            lifedash_core::keyfile::key_path(db),
            dir.join("lifedash.db.key"),
        )?;
    }
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy();
            n.starts_with("lifedash-") && n.ends_with(".db")
        })
        .collect();
    old.sort(); // names sort by date
    for p in old.iter().rev().skip(KEEP_BACKUPS) {
        std::fs::remove_file(p)?;
    }
    Ok(())
}

/// Background thread with its own DB connection: checks hourly, backs up once per day.
fn spawn_backups(db: PathBuf) {
    std::thread::spawn(move || {
        loop {
            let res = Store::open_keyed(&db).map_err(Into::into).and_then(|s| {
                daily_backup(&s, &db, &jiff::ZonedDateTime::now().date().to_string())
            });
            if let Err(e) = res {
                eprintln!("LifeDash backup failed: {e}");
            }
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    });
}

/// A server that is ready to run: port taken, DB opened and migrated, backups scheduled.
pub struct Prepared {
    listener: std::net::TcpListener,
    router: Router,
    pub url: String,
}

impl Prepared {
    pub async fn serve(self) -> Result<(), Box<dyn std::error::Error>> {
        self.listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(self.listener)?;
        axum::serve(listener, self.router).await?;
        Ok(())
    }
}

/// Takes the port first, so "already running" (an `io::Error` of kind `AddrInUse`) is reported
/// before anything touches the DB. `ui` is the folder the pages are served from.
pub fn prepare(ui: PathBuf) -> Result<Prepared, Box<dyn std::error::Error>> {
    let listener = std::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port())))?;
    let db = db_path();
    // Opens (or on first run creates) the DB with the key from `<db>.key`.
    let store = Store::open_keyed(&db)?;
    // Rows imported before payee rules existed get sorted once; never overwrites a choice.
    store.auto_categorise()?;
    spawn_backups(db.clone());
    let extra = extra_host();
    let url = format!("http://{}", listener.local_addr()?);
    println!("LifeDash running at {url} (data: {})", db.display());
    if let Some(h) = &extra {
        println!("Also accepting host {h} (phone via tailscale serve)");
    }
    let router = app(ui, api::AppState::new(store), extra);
    Ok(Prepared {
        listener,
        router,
        url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    fn test_app() -> (tempfile::TempDir, Router) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        let app = app(
            ui_dir(),
            api::AppState::new(store),
            Some("laptop.tail1234.ts.net".into()),
        );
        (dir, app)
    }

    #[test]
    fn daily_backup_once_per_day_and_prunes() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("lifedash.db");
        let store = Store::open_keyed(&db).unwrap();
        for d in 1..=KEEP_BACKUPS + 2 {
            daily_backup(&store, &db, &format!("2027-01-{d:02}")).unwrap();
        }
        daily_backup(&store, &db, "2027-01-16").unwrap(); // same day again: no-op
        let backups = db.with_file_name("backups");
        let names: Vec<String> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), KEEP_BACKUPS + 1, "{names:?}"); // + the key file
        assert!(!names.contains(&"lifedash-2027-01-01.db".to_string()));
        // The copy opens with the copied key.
        let copy = backups.join("lifedash-2027-01-16.db");
        std::fs::rename(
            backups.join("lifedash.db.key"),
            lifedash_core::keyfile::key_path(&copy),
        )
        .unwrap();
        Store::open_keyed(&copy).unwrap();
    }

    #[test]
    fn pre_update_backup_opens_with_the_copied_key_and_is_repeatable() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("lifedash.db");
        let store = Store::open_keyed(&db).unwrap();
        let first = pre_update_backup(&store, &db, "1.2.3").unwrap();
        assert_eq!(first, pre_update_backup(&store, &db, "1.2.3").unwrap()); // retry is not an error
        assert!(first.ends_with("pre-update-1.2.3.db"));
        let hostile = pre_update_backup(&store, &db, "../../x").unwrap();
        assert_eq!(
            hostile.parent(),
            first.parent(),
            "version cannot escape the folder"
        );
        let copy = dir.path().join("restored.db");
        std::fs::copy(&first, &copy).unwrap();
        std::fs::copy(
            dir.path().join("backups").join("lifedash.db.key"),
            lifedash_core::keyfile::key_path(&copy),
        )
        .unwrap();
        Store::open_keyed(&copy).unwrap();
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
        for host in [
            "evil.example:3000",
            "127.0.0.1.evil.example",
            "",
            "laptop.tail1234.ts.net.evil.example",
        ] {
            let res = app
                .clone()
                .oneshot(get("/api/txns?from=2026-01-01&to=2026-01-02", host))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::MISDIRECTED_REQUEST, "{host}");
        }
        let res = app
            .oneshot(get("/", "Laptop.tail1234.ts.net"))
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "configured Tailscale host is allowed");
    }
}
