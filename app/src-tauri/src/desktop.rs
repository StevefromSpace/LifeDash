//! Windows: server inside the app, a window onto it, a tray icon, one copy at a time.

use crate::updates;
use std::error::Error;
use tauri::{
    App, AppHandle, Builder, Manager, Runtime, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_opener::OpenerExt;

pub fn plugins<R: Runtime>(b: Builder<R>) -> Builder<R> {
    b.plugin(tauri_plugin_opener::init())
        // A second launch just brings the first window back.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_updater::Builder::new().build())
}

fn show<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Installed app: keep everything (database, key, backups, web view cache) in a `data` folder inside
/// the folder the user picked in the installer. An existing `%APPDATA%\LifeDash` database keeps being
/// used so nobody's data moves by surprise; a read-only install folder falls back to `%APPDATA%`.
fn portable_data_dir() -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) || std::env::var_os("LIFEDASH_DB").is_some() {
        return None;
    }
    let dir = std::env::current_exe().ok()?.parent()?.join("data");
    let legacy = std::env::var_os("APPDATA").map(|a| {
        std::path::PathBuf::from(a)
            .join("LifeDash")
            .join("lifedash.db")
    });
    let has_data = dir.join("lifedash.db").exists();
    let legacy_exists = legacy.is_some_and(|l| l.exists());
    if !has_data && legacy_exists {
        return None;
    }
    std::fs::create_dir_all(&dir).ok()?;
    let seen = dir.join(".both-dbs-noticed");
    if has_data && legacy_exists && !seen.exists() {
        let _ = std::fs::write(&seen, "");
        error_box(&format!(
            "LifeDash found two databases.\n\nIn use: {}\nAlso present (not used): %APPDATA%\\LifeDash\\lifedash.db\n\nIf the one in use looks empty, close LifeDash and copy the other one over it.",
            dir.join("lifedash.db").display()
        ));
    }
    Some(dir)
}

pub fn start(app: &mut App) -> Result<(), Box<dyn Error>> {
    let portable = portable_data_dir();
    if let Some(dir) = &portable {
        lifedash_server::set_data_dir(dir.clone());
    }
    let url = server_url(app)?;
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse()?))
        .title("LifeDash")
        .inner_size(1100.0, 750.0);
    if let Some(dir) = portable {
        builder = builder.data_directory(dir.join("webview"));
    }
    let window = builder.build()?;
    // Closing the window hides it: the server (and so the browser option) keeps running.
    let w = window.clone();
    window.on_window_event(move |e| {
        if let WindowEvent::CloseRequested { api, .. } = e {
            api.prevent_close();
            let _ = w.hide();
        }
    });
    tray(app, url)
}

/// Installed app: the UI bundled next to the program. Dev run: the repo's `app/ui` (or LIFEDASH_UI).
fn ui_dir(app: &App) -> std::path::PathBuf {
    let bundled = app.path().resource_dir().map(|d| d.join("ui"));
    match bundled {
        Ok(d) if d.join("index.html").exists() && std::env::var_os("LIFEDASH_UI").is_none() => d,
        _ => lifedash_server::ui_dir(),
    }
}

/// Starts the local server in this process. If the port is already taken, LifeDash is already
/// running (e.g. the old background server), so show that one: same database either way.
fn server_url(app: &App) -> Result<String, Box<dyn Error>> {
    match lifedash_server::prepare(ui_dir(app)) {
        Ok(server) => {
            let url = server.url.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = server.serve().await {
                    eprintln!("LifeDash server stopped: {e}");
                }
            });
            Ok(url)
        }
        Err(e) if is_addr_in_use(e.as_ref()) && is_lifedash_running() => {
            if !is_this_version_running() {
                // An old background server (the LifeDash scheduled task) would show stale code.
                error_box(
                    "An older LifeDash server is still running in the background.\n\n\
                     Open PowerShell and run:\nUnregister-ScheduledTask LifeDash -Confirm:$false\n\
                     then restart your PC (or end lifedash-server in Task Manager) and open LifeDash again.",
                );
                return Err("older LifeDash server is running".into());
            }
            Ok(lifedash_server::default_url())
        }
        Err(e) => {
            // A GUI app has no console: leave a note the user can send us. Their data is safe,
            // the database was backed up (*.bak-v*) before any migration ran.
            let note = format!(
                "LifeDash could not start: {e}\n\nYour data is untouched. A backup copy sits next to lifedash.db.\n"
            );
            let _ = std::fs::write(lifedash_server::data_dir().join("startup-error.txt"), note);
            error_box(&format!(
                "LifeDash could not start.\n\n{e}\n\nYour data is untouched."
            ));
            Err(e)
        }
    }
}

/// True only if whatever owns the port answers /api/health like LifeDash (not some dev server).
fn is_lifedash_running() -> bool {
    health_body().is_some_and(|b| b.contains("\"app\":\"lifedash\""))
}

/// The server on the port is this very version (not a stale one left by the old installer).
fn is_this_version_running() -> bool {
    let want = format!("\"version\":\"{}\"", env!("CARGO_PKG_VERSION"));
    health_body().is_some_and(|b| b.contains(&want))
}

fn health_body() -> Option<String> {
    use std::io::{Read, Write};
    use std::time::Duration;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], lifedash_server::DEFAULT_PORT));
    let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!(
        "GET /api/health HTTP/1.0\r\nHost: 127.0.0.1:{}\r\n\r\n",
        lifedash_server::DEFAULT_PORT
    );
    let mut body = String::new();
    (s.write_all(req.as_bytes()).is_ok() && s.read_to_string(&mut body).is_ok()).then_some(body)
}

/// A GUI app has no console, so a failed start would otherwise be invisible. Uses PowerShell's
/// message box (no extra dependency, no unsafe); the text goes via env so it is never parsed as code.
#[cfg(windows)]
fn error_box(text: &str) {
    use std::os::windows::process::CommandExt;
    const NO_WINDOW: u32 = 0x0800_0000;
    let script = "Add-Type -AssemblyName System.Windows.Forms; \
        [void][System.Windows.Forms.MessageBox]::Show($env:LIFEDASH_MSG, 'LifeDash')";
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("LIFEDASH_MSG", text)
        .creation_flags(NO_WINDOW)
        .status();
}

#[cfg(not(windows))]
fn error_box(_text: &str) {}

fn is_addr_in_use(e: &(dyn Error + 'static)) -> bool {
    e.downcast_ref::<std::io::Error>()
        .is_some_and(|io| io.kind() == std::io::ErrorKind::AddrInUse)
}

fn tray(app: &mut App, url: String) -> Result<(), Box<dyn Error>> {
    let open = MenuItem::with_id(app, "open", "Open LifeDash", true, None::<&str>)?;
    let browser = MenuItem::with_id(app, "browser", "Open in browser", true, None::<&str>)?;
    let check = MenuItem::with_id(app, "check", "Check for updates", true, None::<&str>)?;
    let auto = CheckMenuItem::with_id(
        app,
        "auto",
        "Update automatically",
        true,
        updates::auto_enabled(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &browser, &check, &auto, &quit])?;
    let auto = auto.clone();
    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("LifeDash")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "open" => show(app),
            "browser" => {
                let _ = app.opener().open_url(&url, None::<&str>);
            }
            "check" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let msg = updates::check(&app, true).await;
                    set_tooltip(&app, &msg);
                });
            }
            "auto" => match updates::toggle_auto() {
                Ok(on) => {
                    let _ = auto.set_checked(on);
                }
                // Keep the box showing what is really stored.
                Err(e) => {
                    let _ = auto.set_checked(updates::auto_enabled());
                    set_tooltip(app, &format!("Could not change the setting: {e}"));
                }
            },
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = e
            {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    let handle = app.handle().clone();
    updates::spawn_auto(handle.clone(), move |msg| set_tooltip(&handle, msg));
    crate::nav::spawn_daily();
    Ok(())
}

const TRAY_ID: &str = "lifedash";

/// The tray tooltip doubles as the update status line.
fn set_tooltip<R: Runtime>(app: &AppHandle<R>, msg: &str) {
    if let Some(t) = app.tray_by_id(TRAY_ID) {
        let _ = t.set_tooltip(Some(format!("LifeDash: {msg}")));
    }
}
