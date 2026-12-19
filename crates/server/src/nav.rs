//! Daily AMFI NAV refresh. Downloads the whole public NAVAll file (never per-scheme requests, so
//! nobody learns which funds are held); parsing/storing lives in core (`invest_nav`).

use std::{path::PathBuf, time::Duration};

use lifedash_core::{
    invest_nav::{NavRow, parse_navall},
    store::Store,
};

const URL: &str = "https://www.amfiindia.com/spages/NAVAll.txt";
// AMFI sometimes blocks obvious scripts.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36";
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(24 * 3600);
const RETRY: Duration = Duration::from_secs(3600);

/// Blocking download + parse. Errors are user-safe strings; an empty parse is an error.
pub fn fetch_navall() -> Result<Vec<NavRow>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent(USER_AGENT)
        .build()
        .into();
    let mut resp = agent
        .get(URL)
        .call()
        .map_err(|e| format!("NAV download failed: {e}"))?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .map_err(|e| format!("NAV download failed: {e}"))?;
    let rows = parse_navall(&String::from_utf8_lossy(&bytes));
    if rows.is_empty() {
        return Err("NAV file had no recognisable rows".into());
    }
    Ok(rows)
}

/// Background thread with its own DB connection: refresh daily, retry hourly after a failure.
pub fn spawn_nav_refresh(db: PathBuf) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30)); // let startup settle
        loop {
            let res = fetch_navall().and_then(|rows| {
                Store::open_keyed(&db)
                    .and_then(|mut s| s.apply_nav_file(&rows))
                    .map_err(|e| e.to_string())
            });
            let wait = match res {
                Ok(n) => {
                    eprintln!("LifeDash NAV refresh ok ({n} linked NAVs)");
                    DAY
                }
                Err(e) => {
                    eprintln!("LifeDash NAV refresh failed: {e}");
                    RETRY
                }
            };
            std::thread::sleep(wait);
        }
    });
}
