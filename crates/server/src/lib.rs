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
pub const DEFAULT_PORT: u16 = 3000;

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

static DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keep all data in `dir` (the installed app uses a `data` folder inside its install folder).
/// Call once, before `prepare`; `LIFEDASH_DB` still wins.
pub fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

/// DB file: `LIFEDASH_DB` env var, else the folder from `set_data_dir`, else `%APPDATA%/LifeDash/lifedash.db`.
fn db_path() -> PathBuf {
    std::env::var_os("LIFEDASH_DB")
        .map(PathBuf::from)
        .or_else(|| DATA_DIR.get().map(|d| d.join("lifedash.db")))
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

/// Stores a downloaded AMFI `NAVAll.txt` (cache of all schemes, history for linked ones).
/// Returns how many scheme lines were read; the app's daily NAV download calls this.
pub fn import_nav_text(text: &str) -> Result<usize, Box<dyn std::error::Error>> {
    let mut store = Store::open(&db_path())?;
    let schemes = lifedash_core::invest_nav::parse_amfi(text);
    if schemes.is_empty() {
        return Err("no NAV lines found in the download".into());
    }
    store.apply_schemes(&schemes)?;
    Ok(schemes.len())
}

/// Copy of the database taken right before an update replaces the program, so a bad
/// update can always be undone by hand. Called by the app's updater; an error means "do not update".
pub fn backup_before_update(version: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let db = db_path();
    pre_update_backup(&Store::open(&db)?, &db, version)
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
    // Always take a fresh copy (a retried update must not keep a stale one); the old copy is
    // only replaced once the new one is complete.
    let tmp = dir.join(format!("pre-update-{safe}.db.tmp"));
    let _ = std::fs::remove_file(&tmp);
    store.backup_into(&tmp)?;
    std::fs::rename(&tmp, &dest)?;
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

/// Makes today's backup if missing
/// and deletes the oldest backups beyond [`KEEP_BACKUPS`].
fn daily_backup(store: &Store, db: &Path, today: &str) -> Result<(), Box<dyn std::error::Error>> {
    let dir = db.with_file_name("backups");
    std::fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("lifedash-{today}.db"));
    if !dest.exists() {
        // Write beside, verify, then rename: a crash mid-copy must not leave a half file that
        // counts as today's backup.
        let tmp = dir.join(format!("lifedash-{today}.db.tmp"));
        let _ = std::fs::remove_file(&tmp);
        store.backup_into(&tmp)?;
        if let Err(e) = Store::check_file(&tmp) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.into());
        }
        std::fs::rename(&tmp, &dest)?;
    }
    prune_pre_update(&dir)?;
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

/// Pre-update copies kept; older ones are deleted so they don't pile up forever.
const KEEP_PRE_UPDATE: usize = 5;

fn prune_pre_update(dir: &Path) -> std::io::Result<()> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with("pre-update-") && n.ends_with(".db")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(KEEP_PRE_UPDATE);
    for (_, p) in files.into_iter().take(extra) {
        std::fs::remove_file(p)?;
    }
    Ok(())
}

/// Background thread with its own DB connection: checks hourly, backs up once per day.
fn spawn_backups(db: PathBuf) {
    std::thread::spawn(move || {
        loop {
            let res = Store::open(&db).map_err(Into::into).and_then(|s| {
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
    // Opens (or on first run creates) the DB.
    let store = Store::open(&db)?;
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
        let store = Store::open(&dir.path().join("t.db")).unwrap();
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
        let store = Store::open(&db).unwrap();
        for d in 1..=KEEP_BACKUPS + 2 {
            daily_backup(&store, &db, &format!("2027-01-{d:02}")).unwrap();
        }
        daily_backup(&store, &db, "2027-01-16").unwrap(); // same day again: no-op
        let backups = db.with_file_name("backups");
        let names: Vec<String> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), KEEP_BACKUPS, "{names:?}");
        assert!(!names.contains(&"lifedash-2027-01-01.db".to_string()));
        Store::open(&backups.join("lifedash-2027-01-16.db")).unwrap();
    }

    #[test]
    fn pre_update_backup_opens_and_is_repeatable() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("lifedash.db");
        let store = Store::open(&db).unwrap();
        let first = pre_update_backup(&store, &db, "1.2.3").unwrap();
        assert_eq!(first, pre_update_backup(&store, &db, "1.2.3").unwrap()); // retry is not an error
        assert!(first.ends_with("pre-update-1.2.3.db"));
        let hostile = pre_update_backup(&store, &db, "../../x").unwrap();
        assert_eq!(
            hostile.parent(),
            first.parent(),
            "version cannot escape the folder"
        );
        Store::open(&first).unwrap();
    }

    #[test]
    fn prunes_old_pre_update_copies_only() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..(KEEP_PRE_UPDATE + 3) {
            std::fs::write(dir.path().join(format!("pre-update-{i}.db")), b"x").unwrap();
        }
        std::fs::write(dir.path().join("lifedash-2027-01-01.db"), b"x").unwrap();
        prune_pre_update(dir.path()).unwrap();
        let n = |pre: bool| {
            std::fs::read_dir(dir.path())
                .unwrap()
                .filter(|e| {
                    e.as_ref()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with("pre-update-")
                        == pre
                })
                .count()
        };
        assert_eq!(n(true), KEEP_PRE_UPDATE);
        assert_eq!(n(false), 1, "daily backups are untouched");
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
