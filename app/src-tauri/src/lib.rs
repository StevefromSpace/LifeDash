//! LifeDash app. Desktop: runs the local server inside the app and shows it in a window (the same
//! address also works in a browser). Android: shows the bundled UI.

#[cfg(desktop)]
mod desktop;
#[cfg(desktop)]
mod nav;
#[cfg(desktop)]
mod updates;

#[cfg(mobile)]
fn start(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into())).build()?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = desktop::plugins(builder);
    builder
        .setup(|app| {
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            #[cfg(desktop)]
            desktop::start(app)?;
            #[cfg(mobile)]
            start(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running LifeDash");
}
