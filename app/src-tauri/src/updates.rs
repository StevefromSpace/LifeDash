//! Signed in-app updates. Automatic by default; the tray switch (a flag file in the data folder)
//! turns the automatic check off. Before installing we copy the database, and if that copy fails
//! we do not update.

use std::{path::PathBuf, time::Duration};
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::UpdaterExt;

const FIRST_CHECK: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);

fn off_flag() -> PathBuf {
    lifedash_server::data_dir().join("auto-update-off")
}

pub fn auto_enabled() -> bool {
    !off_flag().exists()
}

/// Flips the switch and returns the new state.
pub fn toggle_auto() -> std::io::Result<bool> {
    let flag = off_flag();
    if flag.exists() {
        std::fs::remove_file(&flag)?;
        Ok(true)
    } else {
        std::fs::write(&flag, b"")?;
        Ok(false)
    }
}

/// Checks once. Returns a short status for the tray tooltip; installs (and so restarts the app)
/// when `install` is true and a newer signed version exists.
pub async fn check<R: Runtime>(app: &AppHandle<R>, install: bool) -> String {
    let msg = match try_check(app, install).await {
        Ok(msg) => msg,
        Err(e) => format!("Update check failed: {e}"),
    };
    // The web UI reads this file (GET /api/update-status) to show an update banner.
    let _ = std::fs::write(lifedash_server::data_dir().join("update-status.txt"), &msg);
    msg
}

async fn try_check<R: Runtime>(
    app: &AppHandle<R>,
    install: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    let Some(update) = app.updater()?.check().await? else {
        return Ok("LifeDash is up to date".into());
    };
    if !install {
        return Ok(format!("Update {} available", update.version));
    }
    // Safety net first: no backup, no update.
    lifedash_server::backup_before_update(&update.version)?;
    update.download_and_install(|_, _| {}, || {}).await?;
    Ok(format!("Updated to {}, restart LifeDash", update.version))
}

/// Background loop: checks shortly after start and then every few hours while the app runs.
/// Release builds only, so development runs never replace themselves.
pub fn spawn_auto<R: Runtime>(app: AppHandle<R>, set_status: impl Fn(&str) + Send + 'static) {
    if cfg!(debug_assertions) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            if auto_enabled() {
                set_status(&tauri::async_runtime::block_on(check(&app, true)));
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}
