#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod beamng;
mod mod_manager;
mod server;
mod updater;
mod zip_scanner;

use once_cell::sync::OnceCell;
use tauri::{WebviewUrl, WebviewWindow};

static MAIN_WINDOW: OnceCell<WebviewWindow> = OnceCell::new();

pub fn get_main_window() -> Option<&'static WebviewWindow> {
    MAIN_WINDOW.get()
}

fn main() {
    let port = server::start_embedded_server();
    let app_url: url::Url = format!("http://127.0.0.1:{}/", port)
        .parse()
        .expect("valid local url");

    tauri::Builder::default()
        .setup(move |app| {
            let win = tauri::WebviewWindowBuilder::new(app, "main", WebviewUrl::External(app_url))
                .title("BeamMNG.Mods")
                .inner_size(1240.0, 800.0)
                .min_inner_size(900.0, 600.0)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .center()
                .build()?;
            let _ = MAIN_WINDOW.set(win);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running BeamMNG.Mods");
}
