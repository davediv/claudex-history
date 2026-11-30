//! Launch at login (D-40): a LaunchAgent in the person's
//! `~/Library/LaunchAgents`, which macOS lists under System Settings →
//! General → Login Items. It is only ever written when the person turns the
//! setting on, and deleted when they turn it off.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The LaunchAgent's label: the app's identifier.
pub const LABEL: &str = "com.div.claudex-history";

/// Where the LaunchAgent lives for the person whose home is `home`.
pub fn agent_path(home: &Path) -> PathBuf {
    home.join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"))
}

/// `text` with the characters XML gives meaning to escaped.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The LaunchAgent that opens the app at `executable` when the person logs
/// in, in the menu bar session.
pub fn agent(executable: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
</dict>
</plist>
"#,
        escape(&executable.to_string_lossy())
    )
}

/// Registers the app at `executable` to open at login for the person whose
/// home is `home`, or removes it.
pub fn set(home: &Path, executable: &Path, enabled: bool) -> io::Result<()> {
    let path = agent_path(home);
    if enabled {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(path, agent(executable))
    } else {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// Whether the app opens at login for the person whose home is `home`.
pub fn is_set(home: &Path) -> bool {
    agent_path(home).is_file()
}

/// Registers this running app to open at login for this person, or removes
/// it.
pub fn set_for_this_app(enabled: bool) -> io::Result<()> {
    let home = std::env::home_dir()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "There is no home folder."))?;
    set(&home, &std::env::current_exe()?, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tray_setting_launch_at_login_registers_and_removes_a_login_item() {
        let home = tempfile::tempdir().unwrap();
        let app = Path::new("/Applications/Claudex History.app/Contents/MacOS/claudex & co");
        assert!(!is_set(home.path()), "off on a fresh install");

        set(home.path(), app, true).unwrap();
        assert!(is_set(home.path()));
        let written = fs::read_to_string(agent_path(home.path())).unwrap();
        assert!(written.contains("<string>com.div.claudex-history</string>"));
        assert!(written.contains("Contents/MacOS/claudex &amp; co</string>"));
        assert!(written.contains("<key>RunAtLoad</key>\n    <true/>"));

        set(home.path(), app, false).unwrap();
        assert!(!is_set(home.path()));
        set(home.path(), app, false).unwrap();
    }
}
