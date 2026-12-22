//! Daily mutual-fund NAV download from AMFI (public file, no account, nothing about the user is sent).
//! If the download fails the last stored NAV stays; the UI shows its date.

use std::time::Duration;

/// The only address we ever fetch.
const AMFI_URL: &str = "https://www.amfiindia.com/spages/NAVAll.txt";
const FIRST_FETCH: Duration = Duration::from_secs(15);
const FETCH_EVERY: Duration = Duration::from_secs(6 * 3600);
/// The real file is a few MB; refuse anything absurd.
const MAX_BYTES: usize = 40 * 1024 * 1024;

async fn download() -> Result<String, Box<dyn std::error::Error>> {
    // Same TLS provider the updater installs; do it here too in case we run first.
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // Deprecated only for lacking post-quantum suites; the updater installs the same one.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()?;
    let mut resp = client.get(AMFI_URL).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_BYTES {
            return Err("NAV download is unexpectedly large".into());
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Downloads and stores once.
pub async fn fetch_once() -> Result<usize, Box<dyn std::error::Error>> {
    lifedash_server::import_nav_text(&download().await?)
}

/// Background loop: shortly after start, then every few hours while the app runs.
pub fn spawn_daily() {
    std::thread::spawn(|| {
        std::thread::sleep(FIRST_FETCH);
        loop {
            if let Err(e) = tauri::async_runtime::block_on(fetch_once()) {
                log::warn!("NAV download failed: {e}");
            }
            std::thread::sleep(FETCH_EVERY);
        }
    });
}
