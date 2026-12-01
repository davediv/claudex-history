//! The menu bar icon and its menu (US-20, D-40): the app stays there with
//! its window closed, still indexing and archiving, until the person quits.
//! Its menu opens the window, pauses or resumes indexing, opens settings,
//! and quits.

pub mod login;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Listener, Manager, Runtime};

use crate::bridge::{self, CoreEvent, View};
use crate::indexer::Indexing;

/// The icon: a black mark shaped by alpha alone, which macOS draws as a
/// template, light or dark to suit the menu bar.
const ICON: &[u8] = include_bytes!("../../icons/tray.png");

/// The menu item that opens the main window, by id.
pub const OPEN: &str = "open";
/// The menu item that pauses or resumes indexing, by id.
pub const PAUSE: &str = "pause";
/// The menu item that opens settings, by id.
pub const SETTINGS: &str = "settings";
/// The menu item that quits the app, by id.
pub const QUIT: &str = "quit";

/// The pause item's label: what choosing it does.
pub fn pause_label(paused: bool) -> &'static str {
    if paused {
        "Resume indexing"
    } else {
        "Pause indexing"
    }
}

/// The icon in the menu bar, and the menu item that follows a pause.
pub struct Tray<R: Runtime> {
    /// The item that pauses or resumes indexing, whose label says which.
    pause: MenuItem<R>,
    /// Whether the pause item says indexing is paused, so it changes only
    /// when that does.
    paused: AtomicBool,
    _icon: TrayIcon<R>,
}

/// Puts the icon in the menu bar, with its menu. The app's [`Indexing`]
/// must be managed, for the pause item to follow it.
pub fn setup<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let paused = indexing_paused(app);
    let open = MenuItem::with_id(app, OPEN, "Open Claudex History", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, PAUSE, pause_label(paused), true, None::<&str>)?;
    let settings = MenuItem::with_id(app, SETTINGS, "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit Claudex History", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &pause,
            &PredefinedMenuItem::separator(app)?,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    let icon = TrayIconBuilder::with_id("main")
        .icon_templated(Image::from_bytes(ICON)?)
        .tooltip("Claudex History")
        .menu(&menu)
        // A click opens the quick-search panel; a secondary click, the menu
        // (D-89).
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::panel::summon(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| choose(app, event.id().as_ref()))
        .build(app)?;
    app.manage(Tray {
        pause,
        paused: AtomicBool::new(paused),
        _icon: icon,
    });

    // The pause item follows indexing, however it was paused.
    let handle = app.clone();
    app.listen("indexStatus", move |event| {
        let paused = serde_json::from_str::<serde_json::Value>(event.payload())
            .ok()
            .and_then(|status| status["paused"].as_bool());
        if let (Some(paused), Some(tray)) = (paused, handle.try_state::<Tray<R>>())
            && tray.paused.swap(paused, Ordering::SeqCst) != paused
        {
            let _ = tray.pause.set_text(pause_label(paused));
        }
    });
    Ok(())
}

/// Does what the menu item `id` says.
fn choose<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        OPEN => show_main_window(app),
        PAUSE => {
            let paused = indexing_paused(app);
            if let Err(error) = bridge::set_indexing_paused(app, !paused) {
                eprintln!("Claudex History: indexing could not be paused or resumed: {error}");
            }
        }
        SETTINGS => {
            show_main_window(app);
            let _ = bridge::emit(app, &CoreEvent::Show(View::Settings));
        }
        QUIT => app.exit(0),
        _ => {}
    }
}

/// Whether indexing is paused; not, in an app without indexing.
fn indexing_paused<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Indexing>()
        .is_some_and(|indexing| indexing.paused())
}

/// Brings the main window forward, the app back in the Dock with it.
pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Hides the main window, leaving the app in the menu bar alone: out of the
/// Dock until the window is open again.
pub fn hide_main_window<R: Runtime>(window: &tauri::Window<R>) {
    let _ = window.hide();
    #[cfg(target_os = "macos")]
    let _ = window
        .app_handle()
        .set_activation_policy(tauri::ActivationPolicy::Accessory);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tray_pause_item_says_what_choosing_it_does() {
        assert_eq!(pause_label(false), "Pause indexing");
        assert_eq!(pause_label(true), "Resume indexing");
    }

    #[test]
    fn the_tray_icon_is_a_template_black_shaped_by_alpha() {
        let icon = Image::from_bytes(ICON).unwrap();
        assert_eq!((icon.width(), icon.height()), (36, 36), "18 points at 2x");
        let pixels = icon.rgba();
        assert!(pixels.chunks(4).all(|pixel| pixel[..3] == [0, 0, 0]));
        let shown = pixels.chunks(4).filter(|pixel| pixel[3] > 0).count();
        assert!(
            shown > 100 && shown < 36 * 36 / 2,
            "a mark, not a block: {shown}"
        );
    }
}
