//! Windows: server inside the app, a window onto it, a tray icon, one copy at a time.

use std::error::Error;
use tauri::{
    App, AppHandle, Builder, Manager, Runtime, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_opener::OpenerExt;

pub fn plugins<R: Runtime>(b: Builder<R>) -> Builder<R> {
    b.plugin(tauri_plugin_opener::init())
        // A second launch just brings the first window back.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
}

fn show<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn start(app: &mut App) -> Result<(), Box<dyn Error>> {
    let url = server_url(app)?;
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse()?))
        .title("LifeDash")
        .inner_size(1100.0, 750.0)
        .build()?;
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
        Err(e) if is_addr_in_use(e.as_ref()) => Ok(lifedash_server::default_url()),
        Err(e) => Err(e),
    }
}

fn is_addr_in_use(e: &(dyn Error + 'static)) -> bool {
    e.downcast_ref::<std::io::Error>()
        .is_some_and(|io| io.kind() == std::io::ErrorKind::AddrInUse)
}

fn tray(app: &mut App, url: String) -> Result<(), Box<dyn Error>> {
    let open = MenuItem::with_id(app, "open", "Open LifeDash", true, None::<&str>)?;
    let browser = MenuItem::with_id(app, "browser", "Open in browser", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &browser, &quit])?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("LifeDash")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id.as_ref() {
            "open" => show(app),
            "browser" => {
                let _ = app.opener().open_url(&url, None::<&str>);
            }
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
    Ok(())
}
