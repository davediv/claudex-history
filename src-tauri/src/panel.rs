//! The quick-search panel (US-18, US-19, D-58): a small floating window
//! that a system-wide hotkey, or a click on the menu bar icon, brings up
//! over whatever app is in front. Enter opens the main window on a hit; Esc,
//! the hotkey again or a click elsewhere puts it away.
//!
//! It is a stock window that joins every Space as a full-screen auxiliary,
//! so it appears over a full-screen app on the current Space (D-101).

use std::sync::Mutex;
use std::time::Instant;

use tauri::{
    AppHandle, Manager, PhysicalPosition, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{GlobalShortcut, Modifiers, Shortcut};

use crate::lock;

/// The panel window's label.
pub const PANEL_WINDOW: &str = "panel";

/// The hotkey until the person picks another (D-85 proposes one at first
/// run): Shift-Option-Space, which macOS and the common launchers leave free.
pub const DEFAULT_HOTKEY: &str = "Alt+Shift+Space";

/// The panel's size, in logical pixels.
const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 420.0;

/// What the panel remembers between being shown and put away.
#[derive(Default)]
pub struct Panel {
    /// When it was last asked for, to log how long it took to show (NFR-04).
    asked: Mutex<Option<Instant>>,
    /// The app that was in front when it was asked for, which gets the
    /// focus back when the panel is dismissed.
    #[cfg(target_os = "macos")]
    previous: Mutex<Option<i32>>,
    /// Why the hotkey the settings hold could not be registered, while it
    /// cannot: the first run and settings say so (US-41, D-85).
    hotkey_problem: Mutex<Option<String>>,
}

/// Creates the panel, hidden. The page tells itself apart from the main
/// window by the view the script names.
pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<WebviewWindow<R>> {
    app.manage(Panel::default());
    let window = WebviewWindowBuilder::new(app, PANEL_WINDOW, WebviewUrl::default())
        .initialization_script("window.__CLAUDEX_VIEW__ = 'panel';")
        .title("Quick search")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .shadow(true)
        .visible(false)
        .build()?;
    #[cfg(target_os = "macos")]
    macos::float_over_full_screen(&window);
    Ok(window)
}

/// Shows the panel on the screen the pointer is on, its field focused, or
/// puts it away when it is showing: the hotkey and the menu bar icon toggle
/// it.
pub fn summon<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(PANEL_WINDOW) else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        dismiss(app);
        return;
    }
    let state = app.state::<Panel>();
    *lock(&state.asked) = Some(Instant::now());
    #[cfg(target_os = "macos")]
    {
        *lock(&state.previous) = macos::frontmost_other_app();
    }
    place(app, &window);
    let _ = window.show();
    let _ = window.set_focus();
}

/// Puts the panel away, and gives the focus back to the app that was in
/// front when it was asked for.
pub fn dismiss<R: Runtime>(app: &AppHandle<R>) {
    hide(app);
    #[cfg(target_os = "macos")]
    if let Some(pid) = lock(&app.state::<Panel>().previous).take() {
        macos::activate(pid);
    }
}

/// Puts the panel away, leaving the focus where it went.
pub fn hide<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(PANEL_WINDOW) {
        let _ = window.hide();
    }
    #[cfg(target_os = "macos")]
    if let Some(state) = app.try_state::<Panel>() {
        // Clicking elsewhere already put another app in front.
        lock(&state.previous).take();
    }
}

/// Logs how long the panel took to be on screen after it was asked for,
/// once its page has drawn it (NFR-04): the milliseconds, if it was asked
/// for since it last said so.
pub fn shown<R: Runtime>(app: &AppHandle<R>) -> Option<u128> {
    let asked = lock(&app.try_state::<Panel>()?.asked).take()?;
    let took = asked.elapsed().as_millis();
    eprintln!(
        "Claudex History: the quick-search panel was on screen {took} ms after it was asked for"
    );
    Some(took)
}

/// Places the panel centred on the screen the pointer is on, a little above
/// the middle, where a launcher's panel sits.
fn place<R: Runtime>(app: &AppHandle<R>, window: &WebviewWindow<R>) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|at| app.monitor_from_point(at.x, at.y).ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten());
    let (Some(monitor), Ok(size)) = (monitor, window.outer_size()) else {
        return;
    };
    let (origin, area) = (monitor.position(), monitor.size());
    let x = origin.x + (area.width.saturating_sub(size.width) / 2) as i32;
    let y = origin.y + (area.height / 5) as i32;
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// The shortcut `text` names, if it is one the panel can use: it must hold
/// Command, Control or Option, so it never takes a key from typing.
pub fn parse_hotkey(text: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = text
        .parse()
        .map_err(|_| format!("“{text}” is not a shortcut the app can use."))?;
    if !shortcut
        .mods
        .intersects(Modifiers::SUPER | Modifiers::CONTROL | Modifiers::ALT)
    {
        return Err(format!(
            "“{text}” needs Command, Control or Option, so it does not take a key from typing."
        ));
    }
    Ok(shortcut)
}

/// Registers `hotkey`, the one the settings hold, as the app starts. One that
/// cannot be registered is kept as the [`hotkey_problem`], and the app runs
/// without it.
pub fn register_hotkey<R: Runtime>(app: &AppHandle<R>, hotkey: Option<&str>) {
    let (Some(hotkey), Some(shortcuts)) = (hotkey, app.try_state::<GlobalShortcut<R>>()) else {
        return;
    };
    let registered = parse_hotkey(hotkey).and_then(|shortcut| {
        shortcuts
            .register(shortcut)
            .map_err(|error| error.to_string())
    });
    if let Err(error) = registered {
        eprintln!("Claudex History: the quick-search hotkey could not be registered: {error}");
        set_hotkey_problem(
            app,
            Some(format!(
                "{hotkey} could not be registered ({error}): another app may be using it. Choose another shortcut."
            )),
        );
    }
}

/// Why the hotkey the settings hold is not registered, when it is not: it
/// could not be as the app started, and no other has been since.
pub fn hotkey_problem<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    lock(&app.try_state::<Panel>()?.hotkey_problem).clone()
}

fn set_hotkey_problem<R: Runtime>(app: &AppHandle<R>, problem: Option<String>) {
    if let Some(state) = app.try_state::<Panel>() {
        *lock(&state.hotkey_problem) = problem;
    }
}

/// Replaces the hotkey `current` with `wanted`, or clears it when `wanted`
/// is none. A shortcut that cannot be registered is reported, and `current`
/// is kept.
pub fn change_hotkey<R: Runtime>(
    app: &AppHandle<R>,
    current: Option<&str>,
    wanted: Option<&str>,
) -> Result<(), String> {
    let wanted_shortcut = wanted.map(parse_hotkey).transpose()?;
    // The same one again is registered again only if it could not be.
    if current == wanted && (wanted.is_none() || hotkey_problem(app).is_none()) {
        return Ok(());
    }
    // A build without the plugin, such as the tests', only checks the value.
    let Some(shortcuts) = app.try_state::<GlobalShortcut<R>>() else {
        set_hotkey_problem(app, None);
        return Ok(());
    };
    let current_shortcut = current.and_then(|text| parse_hotkey(text).ok());
    if let Some(shortcut) = current_shortcut {
        let _ = shortcuts.unregister(shortcut);
    }
    if let Some(shortcut) = wanted_shortcut
        && let Err(error) = shortcuts.register(shortcut)
    {
        if let Some(shortcut) = current_shortcut {
            let _ = shortcuts.register(shortcut);
        }
        return Err(format!(
            "That shortcut could not be registered ({error}): another app may be using it. The previous one is kept."
        ));
    }
    set_hotkey_problem(app, None);
    Ok(())
}

#[cfg(target_os = "macos")]
mod macos {
    use objc2_app_kit::{
        NSApplicationActivationOptions, NSRunningApplication, NSWindow, NSWindowCollectionBehavior,
        NSWorkspace,
    };
    use tauri::{Runtime, WebviewWindow};

    /// NSStatusWindowLevel: above other apps' windows, as a launcher's
    /// panel is.
    const STATUS_WINDOW_LEVEL: isize = 25;

    /// Lets the panel join every Space, a full-screen app's included, and
    /// float above the app in front.
    pub fn float_over_full_screen<R: Runtime>(window: &WebviewWindow<R>) {
        let Ok(pointer) = window.ns_window() else {
            return;
        };
        // SAFETY: Tauri hands out the window's own NSWindow, alive as long
        // as the window; this runs on the main thread, during setup.
        let ns_window = unsafe { &*pointer.cast::<NSWindow>() };
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ns_window.setLevel(STATUS_WINDOW_LEVEL);
    }

    /// The process of the app in front, unless it is this one.
    pub fn frontmost_other_app() -> Option<i32> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let pid = app.processIdentifier();
        (pid != std::process::id() as i32).then_some(pid)
    }

    /// Puts the app `pid` back in front.
    pub fn activate(pid: i32) {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            app.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hotkey_needs_command_control_or_option() {
        assert!(parse_hotkey(DEFAULT_HOTKEY).is_ok());
        assert!(parse_hotkey("CommandOrControl+Shift+K").is_ok());
        assert!(parse_hotkey("Alt+KeyK").is_ok());
        let typing = parse_hotkey("Shift+KeyK").unwrap_err();
        assert!(
            typing.contains("needs Command, Control or Option"),
            "{typing}"
        );
        let nonsense = parse_hotkey("Banana+Space").unwrap_err();
        assert!(nonsense.contains("is not a shortcut"), "{nonsense}");
    }

    #[test]
    fn changing_the_hotkey_checks_it_even_without_the_plugin() {
        let app = crate::test_support::mock_app();
        assert!(change_hotkey(app.handle(), Some(DEFAULT_HOTKEY), Some("Alt+KeyK")).is_ok());
        assert!(change_hotkey(app.handle(), Some(DEFAULT_HOTKEY), None).is_ok());
        assert!(change_hotkey(app.handle(), Some(DEFAULT_HOTKEY), Some("KeyK")).is_err());
    }

    #[test]
    fn a_hotkey_that_could_not_be_registered_is_reported_until_one_is() {
        let app = crate::test_support::mock_app();
        app.manage(Panel::default());
        assert_eq!(hotkey_problem(app.handle()), None);
        set_hotkey_problem(app.handle(), Some("taken".into()));
        assert_eq!(hotkey_problem(app.handle()).as_deref(), Some("taken"));
        // A shortcut that is no use leaves it as it is.
        assert!(change_hotkey(app.handle(), Some(DEFAULT_HOTKEY), Some("KeyK")).is_err());
        assert_eq!(hotkey_problem(app.handle()).as_deref(), Some("taken"));
        // The same one is tried again, rather than taken as registered.
        assert!(change_hotkey(app.handle(), Some(DEFAULT_HOTKEY), Some(DEFAULT_HOTKEY)).is_ok());
        assert_eq!(hotkey_problem(app.handle()), None);
    }

    #[test]
    fn the_panel_logs_its_time_once_per_summons() {
        let app = crate::test_support::mock_app();
        assert_eq!(shown(app.handle()), None, "no panel yet");
        app.manage(Panel::default());
        *lock(&app.state::<Panel>().asked) = Some(Instant::now());
        assert!(shown(app.handle()).is_some());
        assert_eq!(shown(app.handle()), None, "said once");
    }
}
