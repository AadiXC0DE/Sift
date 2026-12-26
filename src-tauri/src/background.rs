//! Staying open while the window is closed, so that mail that was scheduled
//! leaves, reminders come and new mail is announced.
//!
//! Closing the window hides it. On Windows and Linux an icon in the tray brings
//! it back or quits; on a Mac the Dock does both. Starting Sift again works
//! everywhere, also on desktops without a tray.

use crate::app_state::AppState;
use crate::dto::Settings;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_notification::NotificationExt;

/// What the system starts Sift with at login: without showing the window.
pub const HIDDEN: &str = "--background";
/// Remembers that the user was told once.
const TOLD: &str = "background_told";

pub struct Background {
    keep: AtomicBool,
}

/// Show the window, unless the system started Sift at login, and get ready for
/// it to be closed.
pub fn setup(app: &AppHandle, window: &WebviewWindow, settings: &Settings) {
    app.manage(Background {
        keep: AtomicBool::new(settings.keep_running),
    });
    set_tray(app, settings.keep_running);
    set_scale(app, settings.interface_scale);
    let hidden = settings.keep_running && std::env::args().any(|a| a == HIDDEN);
    if !hidden {
        let _ = window.show();
    }
    let closing = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if keeps(closing.app_handle()) {
                api.prevent_close();
                hide(&closing);
            }
        }
    });
    // A click on a notification opens the conversation it was about.
    let clicked = app.clone();
    let _ = app.notification().on_action(move |action| {
        let Some(about) = action.notification().map(|n| n.extra()) else {
            return;
        };
        show(&clicked);
        if let (Some(account), Some(thread)) = (about.get("accountId"), about.get("threadId")) {
            let _ = clicked.emit(
                "nav:open-thread",
                serde_json::json!({ "accountId": account, "threadId": thread }),
            );
        }
    });
}

fn keeps(app: &AppHandle) -> bool {
    app.state::<Background>().keep.load(Ordering::Relaxed)
}

pub fn set_keep(app: &AppHandle, keep: bool) {
    app.state::<Background>()
        .keep
        .store(keep, Ordering::Relaxed);
    set_tray(app, keep);
}

/// The size of everything in the window, in percent.
pub fn set_scale(app: &AppHandle, percent: i64) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_zoom(percent.clamp(50, 200) as f64 / 100.0);
    }
}

/// Bring the window to the front, wherever it is.
pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Close the window the way the user chose. The interface asks for this when
/// it had something to save first.
pub fn close(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if keeps(app) {
        hide(&window);
    } else {
        let _ = window.destroy();
    }
}

fn hide(window: &WebviewWindow) {
    // A Mac would leave an empty black screen behind.
    #[cfg(target_os = "macos")]
    let _ = window.set_fullscreen(false);
    let _ = window.hide();
    // The Dock shows that Sift is open. A tray icon is easily missed.
    #[cfg(not(target_os = "macos"))]
    tauri::async_runtime::spawn(tell_once(window.app_handle().clone()));
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
async fn tell_once(app: AppHandle) {
    let db = app.state::<AppState>().db.clone();
    if !matches!(db.setting_get_raw(TOLD).await, Ok(None)) {
        return;
    }
    let _ = db.setting_set_raw(TOLD, "true").await;
    let _ = app
        .notification()
        .builder()
        .title("Sift is still running")
        .body("It gets new mail and sends what you scheduled. You can change this in Settings.")
        .show();
}

/// The number of unread messages, for whoever rests the pointer on the icon.
pub fn set_unread(app: &AppHandle, count: i64) {
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.tray_by_id(tray::ID) {
        let text = match count {
            0 => "Sift".to_string(),
            n => format!("Sift: {n} unread"),
        };
        let _ = icon.set_tooltip(Some(text));
    }
    #[cfg(target_os = "macos")]
    let _ = (app, count);
}

fn set_tray(app: &AppHandle, on: bool) {
    #[cfg(not(target_os = "macos"))]
    {
        let owned = app.clone();
        let _ = app.run_on_main_thread(move || {
            if !on {
                owned.remove_tray_by_id(tray::ID);
            } else if owned.tray_by_id(tray::ID).is_none() {
                // A Linux desktop without the library for it panics here.
                let add = std::panic::AssertUnwindSafe(|| tray::add(&owned));
                match std::panic::catch_unwind(add) {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => log::warn!("no tray icon: {e}"),
                    Err(_) => log::warn!("this desktop has no tray icons"),
                }
            }
        });
    }
    #[cfg(target_os = "macos")]
    let _ = (app, on);
}

#[cfg(not(target_os = "macos"))]
mod tray {
    use tauri::menu::{MenuBuilder, MenuEvent};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::AppHandle;

    pub const ID: &str = "sift";

    pub fn add(app: &AppHandle) -> tauri::Result<()> {
        let menu = MenuBuilder::new(app)
            .text("open", "Open Sift")
            .text("compose", "New message")
            .separator()
            .text("quit", "Quit Sift")
            .build()?;
        let mut tray = TrayIconBuilder::with_id(ID)
            .tooltip("Sift")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(chosen)
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    super::show(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            tray = tray.icon(icon.clone());
        }
        tray.build(app)?;
        Ok(())
    }

    fn chosen(app: &AppHandle, event: MenuEvent) {
        match event.id().as_ref() {
            "open" => super::show(app),
            "compose" => {
                super::show(app);
                crate::commands::mailto::handle_url(app, "mailto:");
            }
            "quit" => app.exit(0),
            _ => {}
        }
    }
}
