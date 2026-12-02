//! The quick-search panel (US-18, US-19, D-58): a small floating window
//! that a system-wide hotkey, or a click on the menu bar icon, brings up
//! over whatever app is in front. Opening a hit opens the main window on it;
//! hiding the panel, the hotkey again or a click elsewhere puts it away.
//!
//! It is a stock window that joins every Space as a full-screen auxiliary,
//! so it appears over a full-screen app on the current Space (D-101).

use std::fmt;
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
/// run): one that macOS and the common launchers leave free.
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
    /// The quick-search hotkey registered, and why the one the settings
    /// hold is not, when it could not be.
    hotkey: Mutex<Hotkey>,
    /// Held for the whole of a change to the hotkey, so changes are made one
    /// at a time (see [`changing_hotkey`]).
    changing: Mutex<()>,
}

/// The quick-search hotkey as it stands (US-41, D-85).
#[derive(Debug, Default, Clone)]
struct Hotkey {
    /// The shortcut registered now, if one is.
    registered: Option<Shortcut>,
    /// Why the hotkey the settings hold could not be registered, while none
    /// is: the first run and settings say so.
    problem: Option<String>,
}

impl Hotkey {
    /// Registers `wanted` in place of the shortcut registered, with
    /// `register` and `unregister`, or leaves none registered when `wanted`
    /// is none. One that cannot be registered is the error, and the one
    /// before is registered again; should that fail too, none is, and the
    /// problem says why.
    fn change(
        &mut self,
        wanted: Option<Shortcut>,
        mut register: impl FnMut(Shortcut) -> Result<(), String>,
        mut unregister: impl FnMut(Shortcut),
    ) -> Result<(), String> {
        if self.registered == wanted {
            self.problem = None;
            return Ok(());
        }
        let previous = self.registered.take();
        if let Some(shortcut) = previous {
            unregister(shortcut);
        }
        if let Some(shortcut) = wanted
            && let Err(error) = register(shortcut)
        {
            let refusal = format!("That shortcut {}", refused(error));
            // What is true now: the one before is back, there was none, or
            // it could not be put back either.
            let Some(shortcut) = previous else {
                return Err(refusal);
            };
            return match register(shortcut) {
                Ok(()) => {
                    self.registered = Some(shortcut);
                    Err(format!("{refusal} The previous one is kept."))
                }
                Err(again) => {
                    self.problem = Some(not_registered(again));
                    Err(format!(
                        "{refusal} The previous one could not be registered again either, so there is none now. Choose another shortcut."
                    ))
                }
            };
        }
        self.registered = wanted;
        self.problem = None;
        Ok(())
    }

    /// Puts back `before`, as it was before this one was changed from it,
    /// with `register` and `unregister`. Should its shortcut not register
    /// again, none is, and the problem says why.
    fn restore(
        &mut self,
        before: Hotkey,
        mut register: impl FnMut(Shortcut) -> Result<(), String>,
        mut unregister: impl FnMut(Shortcut),
    ) {
        if self.registered != before.registered {
            if let Some(shortcut) = self.registered.take() {
                unregister(shortcut);
            }
            if let Some(shortcut) = before.registered
                && let Err(error) = register(shortcut)
            {
                self.problem = Some(not_registered(error));
                return;
            }
        }
        *self = before;
    }
}

/// What the system's refusal to register a shortcut, `error`, says: another
/// app may be using it.
fn refused(error: impl fmt::Display) -> String {
    format!("could not be registered ({error}): another app may be using it.")
}

/// The problem while the hotkey the settings hold is not registered, the
/// system having refused it with `error`.
fn not_registered(error: impl fmt::Display) -> String {
    format!(
        "The quick-search hotkey {} Choose another shortcut.",
        refused(error)
    )
}

/// The quick-search hotkey as it stood before [`change_hotkey`] changed it,
/// which [`restore_hotkey`] puts back.
pub struct Replaced(Hotkey);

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
    #[cfg(target_os = "macos")]
    if let Some(pid) = put_away(app) {
        macos::activate(pid);
    }
    #[cfg(not(target_os = "macos"))]
    put_away(app);
}

/// Puts the panel away, leaving the focus where it went: clicking elsewhere
/// already put another app in front.
pub fn hide<R: Runtime>(app: &AppHandle<R>) {
    put_away(app);
}

/// Hides the panel, and forgets the app that was in front when it was asked
/// for: its process, if one was.
fn put_away<R: Runtime>(app: &AppHandle<R>) -> Option<i32> {
    if let Some(window) = app.get_webview_window(PANEL_WINDOW) {
        let _ = window.hide();
    }
    #[cfg(target_os = "macos")]
    if let Some(state) = app.try_state::<Panel>() {
        return lock(&state.previous).take();
    }
    None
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
/// Command, Control or Option, so it never takes a key from typing. The
/// errors leave the key out, as the interface shows it beside them in its
/// own notation.
pub fn parse_hotkey(text: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = text
        .parse()
        .map_err(|_| "That is not a shortcut the app can use.".to_owned())?;
    if !shortcut
        .mods
        .intersects(Modifiers::SUPER | Modifiers::CONTROL | Modifiers::ALT)
    {
        return Err(
            "That shortcut needs Command, Control or Option, so it does not take a key from typing."
                .to_owned(),
        );
    }
    Ok(shortcut)
}

/// Registers `hotkey`, the one the settings hold, as the app starts. One that
/// cannot be registered is kept as the [`hotkey_problem`], and the app runs
/// without it.
pub fn register_hotkey<R: Runtime>(app: &AppHandle<R>, hotkey: Option<&str>) {
    let (Some(hotkey), Some(shortcuts), Some(panel)) = (
        hotkey,
        app.try_state::<GlobalShortcut<R>>(),
        app.try_state::<Panel>(),
    ) else {
        return;
    };
    let registered = match parse_hotkey(hotkey) {
        Ok(shortcut) => shortcuts
            .register(shortcut)
            .map(|()| shortcut)
            .map_err(not_registered),
        Err(error) => Err(format!("{error} Choose another shortcut.")),
    };
    let mut state = lock(&panel.hotkey);
    match registered {
        Ok(shortcut) => state.registered = Some(shortcut),
        Err(problem) => {
            eprintln!("Claudex History: {problem}");
            state.problem = Some(problem);
        }
    }
}

/// Why the hotkey the settings hold is not registered, when it is not: it
/// could not be as the app started, or again after another could not be,
/// and none has been since.
pub fn hotkey_problem<R: Runtime>(app: &AppHandle<R>) -> Option<String> {
    lock(&app.try_state::<Panel>()?.hotkey).problem.clone()
}

/// Registers `wanted` in place of the hotkey registered, or leaves none
/// when `wanted` is none, and returns the hotkey it replaced. A shortcut that
/// cannot be registered is reported, and the one before is kept.
pub fn change_hotkey<R: Runtime>(
    app: &AppHandle<R>,
    wanted: Option<&str>,
) -> Result<Replaced, String> {
    let wanted = wanted.map(parse_hotkey).transpose()?;
    changing_hotkey(app, |hotkey, shortcuts| {
        let before = hotkey.clone();
        match shortcuts {
            Some(shortcuts) => {
                let (register, unregister) = registering(shortcuts);
                hotkey.change(wanted, register, unregister)?;
            }
            // A build without the plugin, such as the tests', only checks
            // the value.
            None => hotkey.problem = None,
        }
        Ok(Replaced(before))
    })
    .unwrap_or(Ok(Replaced(Hotkey::default())))
}

/// Puts back the hotkey a [`change_hotkey`] `replaced`, when the change could
/// not be saved. Should it not register again, none is, and the
/// [`hotkey_problem`] says why.
pub fn restore_hotkey<R: Runtime>(app: &AppHandle<R>, replaced: Replaced) {
    changing_hotkey(app, |hotkey, shortcuts| match shortcuts {
        Some(shortcuts) => {
            let (register, unregister) = registering(shortcuts);
            hotkey.restore(replaced.0, register, unregister);
        }
        None => *hotkey = replaced.0,
    });
}

/// Runs `change` on the quick-search hotkey, with the shortcut plugin if the
/// app has it, and returns what it returns; none without the panel.
///
/// Registering a shortcut waits on the main thread, where the sync
/// `hotkey_problem` command locks the hotkey: so the change is made on a
/// copy, not under that lock, and stored after, and is never made on the
/// main thread. The panel's `changing` lock is held throughout, so two
/// settings updates in flight change the hotkey one after the other:
/// neither starts from a copy the other has yet to store, which could leave
/// a shortcut registered that the hotkey no longer knows of.
fn changing_hotkey<R: Runtime, T>(
    app: &AppHandle<R>,
    change: impl FnOnce(&mut Hotkey, Option<&GlobalShortcut<R>>) -> T,
) -> Option<T> {
    let panel = app.try_state::<Panel>()?;
    let _changing = lock(&panel.changing);
    let mut hotkey = lock(&panel.hotkey).clone();
    let shortcuts = app.try_state::<GlobalShortcut<R>>();
    let changed = change(&mut hotkey, shortcuts.as_deref());
    *lock(&panel.hotkey) = hotkey;
    Some(changed)
}

/// The plugin's register and unregister, as [`Hotkey`] calls them.
fn registering<R: Runtime>(
    shortcuts: &GlobalShortcut<R>,
) -> (
    impl FnMut(Shortcut) -> Result<(), String> + '_,
    impl FnMut(Shortcut) + '_,
) {
    (
        |shortcut| {
            shortcuts
                .register(shortcut)
                .map_err(|error| error.to_string())
        },
        |shortcut| {
            let _ = shortcuts.unregister(shortcut);
        },
    )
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
        // The interface shows the key beside the error, in its own notation.
        assert!(!typing.contains("KeyK") && !nonsense.contains("Banana"));
    }

    #[test]
    fn changing_the_hotkey_checks_it_even_without_the_plugin() {
        let app = crate::test_support::mock_app();
        assert!(change_hotkey(app.handle(), Some("Alt+KeyK")).is_ok());
        assert!(change_hotkey(app.handle(), None).is_ok());
        assert!(change_hotkey(app.handle(), Some("KeyK")).is_err());
    }

    #[test]
    fn a_hotkey_that_could_not_be_registered_is_reported_until_one_is() {
        let app = crate::test_support::mock_app();
        app.manage(Panel::default());
        assert_eq!(hotkey_problem(app.handle()), None);
        lock(&app.state::<Panel>().hotkey).problem = Some("taken".into());
        assert_eq!(hotkey_problem(app.handle()).as_deref(), Some("taken"));
        // A shortcut that is no use leaves it as it is.
        assert!(change_hotkey(app.handle(), Some("KeyK")).is_err());
        assert_eq!(hotkey_problem(app.handle()).as_deref(), Some("taken"));
        // Without the plugin, one that is of use is only checked, and the
        // problem goes; a change that could not be saved puts it back.
        let replaced = change_hotkey(app.handle(), Some(DEFAULT_HOTKEY)).unwrap();
        assert_eq!(hotkey_problem(app.handle()), None);
        restore_hotkey(app.handle(), replaced);
        assert_eq!(hotkey_problem(app.handle()).as_deref(), Some("taken"));
    }

    #[test]
    fn a_hotkey_that_could_not_be_registered_is_registered_when_asked_for_again() {
        let wanted = parse_hotkey(DEFAULT_HOTKEY).unwrap();
        let mut registered = Vec::new();
        let mut hotkey = Hotkey {
            registered: None,
            problem: Some("taken".into()),
        };
        let changed = hotkey.change(
            Some(wanted),
            |shortcut| {
                registered.push(shortcut);
                Ok(())
            },
            |_| panic!("none is registered to unregister"),
        );
        assert!(changed.is_ok());
        assert_eq!(registered, [wanted], "tried again, not taken as registered");
        assert_eq!((hotkey.registered, hotkey.problem), (Some(wanted), None));
    }

    #[test]
    fn a_hotkey_change_that_was_not_saved_is_put_back() {
        use std::cell::RefCell;

        let [before, wanted] = ["Alt+KeyB", "Alt+KeyW"].map(|text| parse_hotkey(text).unwrap());
        let system = RefCell::new(vec![wanted]);
        let taken = RefCell::new(Vec::new());
        let register = |shortcut: Shortcut| {
            if taken.borrow().contains(&shortcut) {
                return Err("taken".to_owned());
            }
            system.borrow_mut().push(shortcut);
            Ok(())
        };
        let unregister = |shortcut: Shortcut| system.borrow_mut().retain(|held| *held != shortcut);
        let was = Hotkey {
            registered: Some(before),
            problem: None,
        };

        let mut hotkey = Hotkey {
            registered: Some(wanted),
            problem: None,
        };
        hotkey.restore(was.clone(), register, unregister);
        assert_eq!((hotkey.registered, &hotkey.problem), (Some(before), &None));
        assert_eq!(*system.borrow(), [before]);

        // One taken meanwhile cannot be put back: none is registered, and
        // the problem says so.
        let mut hotkey = Hotkey {
            registered: Some(wanted),
            problem: None,
        };
        system.replace(vec![wanted]);
        taken.borrow_mut().push(before);
        hotkey.restore(was, register, unregister);
        assert_eq!(hotkey.registered, None);
        let problem = hotkey.problem.unwrap_or_default();
        assert!(
            problem.starts_with("The quick-search hotkey could not be registered (taken)"),
            "{problem}"
        );
        assert!(system.borrow().is_empty());

        // A problem with none registered comes back with none.
        let mut hotkey = Hotkey::default();
        let was = Hotkey {
            registered: None,
            problem: Some("taken".into()),
        };
        hotkey.restore(was, register, unregister);
        assert_eq!(
            (hotkey.registered, hotkey.problem.as_deref()),
            (None, Some("taken"))
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn putting_the_panel_away_hands_back_the_app_that_was_in_front() {
        let app = crate::test_support::mock_app();
        app.manage(Panel::default());
        *lock(&app.state::<Panel>().previous) = Some(42);
        assert_eq!(put_away(app.handle()), Some(42), "dismissing activates it");
        assert_eq!(put_away(app.handle()), None, "once");
    }

    #[test]
    fn a_hotkey_that_cannot_be_registered_puts_back_the_one_before() {
        use std::cell::RefCell;

        let [before, wanted] = ["Alt+KeyB", "Alt+KeyW"].map(|text| parse_hotkey(text).unwrap());
        // The shortcuts registered with the system, and those another app
        // holds.
        let system = RefCell::new(vec![before]);
        let taken = RefCell::new(vec![wanted]);
        let register = |shortcut: Shortcut| {
            if taken.borrow().contains(&shortcut) {
                return Err("taken".to_owned());
            }
            system.borrow_mut().push(shortcut);
            Ok(())
        };
        let unregister = |shortcut: Shortcut| system.borrow_mut().retain(|held| *held != shortcut);
        let mut hotkey = Hotkey {
            registered: Some(before),
            problem: None,
        };

        let refused = hotkey
            .change(Some(wanted), register, unregister)
            .unwrap_err();
        assert!(refused.contains("The previous one is kept"), "{refused}");
        assert_eq!((hotkey.registered, &hotkey.problem), (Some(before), &None));
        assert_eq!(*system.borrow(), [before]);

        // Taken meanwhile, the one before cannot be put back: none is
        // registered, and the problem says so.
        taken.borrow_mut().push(before);
        let refused = hotkey
            .change(Some(wanted), register, unregister)
            .unwrap_err();
        assert!(!refused.contains("is kept"), "{refused}");
        assert!(
            refused.contains("could not be registered again"),
            "{refused}"
        );
        assert_eq!(hotkey.registered, None);
        let problem = hotkey.problem.clone().unwrap_or_default();
        assert!(
            problem.starts_with("The quick-search hotkey could not be registered (taken)"),
            "{problem}"
        );
        assert!(system.borrow().is_empty());

        // Once the one wanted is free, it is registered, and the problem goes.
        taken.borrow_mut().clear();
        assert!(hotkey.change(Some(wanted), register, unregister).is_ok());
        assert_eq!((hotkey.registered, &hotkey.problem), (Some(wanted), &None));
        assert_eq!(*system.borrow(), [wanted]);

        // With none before, a refusal keeps nothing.
        assert!(hotkey.change(None, register, unregister).is_ok());
        taken.borrow_mut().push(before);
        let refused = hotkey
            .change(Some(before), register, unregister)
            .unwrap_err();
        assert!(!refused.contains("previous"), "{refused}");
        assert_eq!((hotkey.registered, &hotkey.problem), (None, &None));
        taken.borrow_mut().clear();

        // Cleared, none is.
        assert!(hotkey.change(None, register, unregister).is_ok());
        assert_eq!(hotkey.registered, None);
        assert!(system.borrow().is_empty());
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
