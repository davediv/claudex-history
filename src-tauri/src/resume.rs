//! Resuming a session in a terminal (US-27, US-29, D-24, D-53, D-82): the
//! terminal chosen in settings opens in the session's folder and runs the
//! source's own resume command, or that command is copied to run anywhere.
//!
//! Claude Code resumes with `claude --resume <id>` from the session's folder
//! (D-44); Codex with `codex resume -C <folder> -- <id>`, the folder passed so
//! it does not ask (D-49). Every value is quoted for the shell, so a folder
//! named with spaces, quotes, `$` or `;` runs nothing else; and only a session
//! whose id has a plain shape is resumed, so no id is read as an option.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::db::{SessionState, StoredSession};
use crate::model::{SessionKind, Source};
use crate::reader::{CLAUDE_CODE, CODEX, claude, codex, known};

/// A terminal Resume can open (D-82).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum Terminal {
    /// macOS's own Terminal, the default: always installed.
    #[default]
    Terminal,
    /// iTerm2.
    #[serde(rename = "iTerm2")]
    ITerm2,
    /// Ghostty.
    Ghostty,
    /// Warp.
    Warp,
}

impl Terminal {
    /// Every terminal Resume knows, in the order settings list them.
    const ALL: [Self; 4] = [Self::Terminal, Self::ITerm2, Self::Ghostty, Self::Warp];

    /// The name the person knows it by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal",
            Self::ITerm2 => "iTerm2",
            Self::Ghostty => "Ghostty",
            Self::Warp => "Warp",
        }
    }

    /// Its application bundle's file name.
    fn bundle(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal.app",
            Self::ITerm2 => "iTerm.app",
            Self::Ghostty => "Ghostty.app",
            Self::Warp => "Warp.app",
        }
    }

    /// Whether it is installed: Terminal always, as macOS comes with it;
    /// another when its bundle is in one of the folders apps are installed
    /// in, under `home`.
    fn installed_in(self, home: &Path) -> bool {
        let folders = [
            PathBuf::from("/Applications"),
            PathBuf::from("/Applications/Utilities"),
            PathBuf::from("/System/Applications/Utilities"),
            home.join("Applications"),
        ];
        self == Self::Terminal
            || folders
                .iter()
                .any(|folder| folder.join(self.bundle()).is_dir())
    }
}

/// A terminal Resume can open, with the name the person knows it by and
/// whether it is installed, for the settings screen's choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TerminalChoice {
    /// The terminal, as settings store it.
    pub terminal: Terminal,
    /// Its name, such as "iTerm2".
    pub name: String,
    /// Whether it is installed on this Mac: Terminal always is. One that is
    /// not can still be the one settings hold, chosen before it was removed.
    pub installed: bool,
}

/// Every terminal Resume knows, in the order settings list them, each saying
/// whether it is installed, its bundle looked for under `home` too (D-82).
pub fn terminal_choices(home: &Path) -> Vec<TerminalChoice> {
    Terminal::ALL
        .into_iter()
        .map(|terminal| TerminalChoice {
            terminal,
            name: terminal.name().to_owned(),
            installed: terminal.installed_in(home),
        })
        .collect()
}

/// How a session resumes: the folder the terminal opens in and the command
/// it runs there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The session's folder, or the home folder once it is gone (D-82).
    pub folder: PathBuf,
    /// The source's resume command, quoted for the shell.
    pub command: String,
}

impl Plan {
    /// One command that changes to the folder and resumes, runnable from
    /// any folder (US-29).
    pub fn anywhere(&self) -> String {
        format!(
            "cd {} && {}",
            quote(&self.folder.to_string_lossy()),
            self.command
        )
    }
}

/// How `stored` resumes, its folder looked up under `home`; or why it
/// cannot (see [`blocked`]).
pub fn plan(stored: &StoredSession, home: &Path) -> Result<Plan, String> {
    let folder = resumable(stored, home)?;
    let id = stored.session.id.clone();
    let words = match &stored.session.source {
        source if *source == claude::SOURCE => vec!["claude".to_owned(), "--resume".into(), id],
        // `--` ends Codex's options, so the id is only ever the session's.
        _ => vec![
            "codex".to_owned(),
            "resume".into(),
            "-C".into(),
            folder.to_string_lossy().into_owned(),
            "--".into(),
            id,
        ],
    };
    Ok(Plan {
        folder,
        command: words
            .iter()
            .map(|word| quote(word))
            .collect::<Vec<_>>()
            .join(" "),
    })
}

/// Why the session `id` from `source` of `kind`, its file in `state`, cannot
/// be resumed or opened in its desktop app; `None` when it can. Its tool may
/// not be one the app knows; its id, which can come from a file's name, may
/// not be a plain one (see [`is_plain_id`]), so its tool could read it as an
/// option; its source file may be gone, so only the archive copy is left
/// (D-82); or it may be a Claude Code subagent, which resumes with the session
/// that started it. The library's rows and the transcript's header carry it,
/// so the interface reads this rule rather than its own.
pub fn blocked(
    source: &Source,
    id: &str,
    kind: SessionKind,
    state: SessionState,
) -> Option<String> {
    let Some(name) = known(source).map(|known| known.name) else {
        return Some(format!("Sessions from {} cannot be resumed.", source.id()));
    };
    if !is_plain_id(id) {
        return Some(format!(
            "Its id is not a plain session id, so {name} cannot be asked to resume it safely."
        ));
    }
    if state != SessionState::SourcePresent {
        return Some(format!(
            "Its source file is gone, so {name} cannot resume it: only the archive copy is left."
        ));
    }
    if *source == claude::SOURCE && kind == SessionKind::Subagent {
        return Some(
            "A Claude Code subagent cannot be resumed on its own: resume the session that started it."
                .into(),
        );
    }
    None
}

/// Whether `id` has the shape of an id a source gives a session: an ASCII
/// letter or digit, then only those, `.`, `_` and `-`. Such an id is one word
/// to a shell and never an option to the tool given it, as `--last` would be.
fn is_plain_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The folder `stored` resumes in — its own, or `home` once that is gone
/// (D-82) — or why it cannot be resumed (see [`blocked`]).
fn resumable(stored: &StoredSession, home: &Path) -> Result<PathBuf, String> {
    let session = &stored.session;
    if let Some(reason) = blocked(&session.source, &session.id, session.kind, stored.state) {
        return Err(reason);
    }
    Ok(session
        .folder
        .as_deref()
        .map(PathBuf::from)
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| home.to_owned()))
}

/// How the vendor's desktop app is asked to open a session (US-28): each
/// vendor's own route, the session id always one argument of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopRoute {
    /// `claude --desktop --resume <id>`, run with the CLI at `cli` from the
    /// session's folder (D-44).
    Claude {
        cli: PathBuf,
        folder: PathBuf,
        id: String,
    },
    /// The `codex://threads/<id>` link, handed to macOS to open (D-49).
    Codex { link: String },
}

impl DesktopRoute {
    /// The process that takes the route: never a shell.
    pub fn command(&self) -> Command {
        match self {
            Self::Claude { cli, folder, id } => {
                let mut claude = Command::new(cli);
                claude
                    .args(["--desktop", "--resume"])
                    .arg(id)
                    .current_dir(folder);
                claude
            }
            Self::Codex { link } => {
                let mut open = Command::new("open");
                open.arg(link);
                open
            }
        }
    }

    /// The desktop app it asks, named after its agent.
    fn app(&self) -> String {
        let vendor = match self {
            Self::Claude { .. } => CLAUDE_CODE,
            Self::Codex { .. } => CODEX,
        };
        format!("the {} desktop app", vendor.agent)
    }
}

/// How `stored` opens in its vendor's desktop app, the Claude Code CLI found
/// in `search`; or why it cannot, as for Resume, or because the CLI is
/// missing.
pub fn desktop_route(
    stored: &StoredSession,
    home: &Path,
    search: &[PathBuf],
) -> Result<DesktopRoute, String> {
    let folder = resumable(stored, home)?;
    let id = stored.session.id.clone();
    if stored.session.source == codex::SOURCE {
        return Ok(DesktopRoute::Codex {
            link: format!("codex://threads/{}", link_segment(&id)),
        });
    }
    let cli = search
        .iter()
        .map(|folder| folder.join("claude"))
        .find(|path| path.is_file())
        .ok_or_else(|| {
            "The Claude Code CLI (claude) was not found, and it is what asks the Claude desktop \
             app to open a session. Install Claude Code, or add it to your PATH."
                .to_owned()
        })?;
    Ok(DesktopRoute::Claude { cli, folder, id })
}

/// The folders the Claude Code CLI is looked for in: the app's `PATH`, then
/// where its installers put it, as an app opened from the Finder does not
/// inherit the login shell's `PATH`.
pub fn cli_search_path(home: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    folders.extend([
        home.join(".local/bin"),
        home.join(".claude/local"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ]);
    folders
}

/// `id` as one segment of a link's path: every byte but letters, digits,
/// `-`, `.`, `_` and `~` percent-encoded, so it can add nothing to the link.
fn link_segment(id: &str) -> String {
    id.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// How long the desktop route is waited for before it is taken to have
/// handed over: `claude --desktop` returns once the app has the session.
const DESKTOP_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Takes `route`, and says what it did, as the interface shows it; or says
/// what is missing or what failed (US-28).
pub fn open_in_desktop(route: &DesktopRoute) -> Result<String, String> {
    let app = route.app();
    let asked = format!("Asked {app} to open it.");
    let mut child = route
        .command()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| {
            format!(
                "{} could not be asked to open it: {error}.",
                capitalised(&app)
            )
        })?;
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < DESKTOP_WAIT => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            // Still running: the app has it. It is reaped when it ends.
            Ok(None) => {
                std::thread::spawn(move || child.wait());
                return Ok(asked);
            }
            Err(error) => return Err(format!("Opening it in {app} failed: {error}.")),
        }
    };
    if status.success() {
        return Ok(asked);
    }
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        use std::io::Read;
        let _ = pipe.read_to_string(&mut stderr);
    }
    Err(desktop_failure(route, stderr.trim()))
}

/// What the person is told when `route` failed, from what it said
/// (`stderr`).
fn desktop_failure(route: &DesktopRoute, stderr: &str) -> String {
    match route {
        // -10814: no app handles the link (kLSApplicationNotFoundErr).
        DesktopRoute::Codex { .. }
            if stderr.contains("-10814") || stderr.contains("No application knows how to open") =>
        {
            "The Codex desktop app is not installed, so it cannot open this session.".into()
        }
        DesktopRoute::Claude { .. } if stderr.contains("unknown option") => {
            "This version of Claude Code cannot open the Claude desktop app: update it to 2.1.285 \
             or later."
                .into()
        }
        _ if stderr.is_empty() => {
            format!("{} could not open this session.", capitalised(&route.app()))
        }
        _ => format!(
            "{} could not open this session: {stderr}",
            capitalised(&route.app())
        ),
    }
}

/// `text` with its first letter in capitals.
fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// `word` as one word for a POSIX shell: as it is when it holds only
/// characters the shell never reads specially, otherwise in single quotes,
/// with each single quote written as `'\''`.
fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:@%+=,".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// Opens `terminal` in the plan's folder, running its command, or says why it
/// could not, and how to allow it when macOS refused the automation it needs.
pub fn open(terminal: Terminal, plan: &Plan, home: &Path) -> Result<(), String> {
    if !terminal.installed_in(home) {
        return Err(format!(
            "{} is not installed. Choose another terminal in Settings.",
            terminal.name()
        ));
    }
    let mut command = launch(terminal, plan, home)?;
    let output = command
        .output()
        .map_err(|error| format!("{} could not be opened: {error}.", terminal.name()))?;
    if output.status.success() {
        return Ok(());
    }
    Err(failure(
        terminal,
        String::from_utf8_lossy(&output.stderr).trim(),
    ))
}

/// The command that opens `terminal` on `plan`.
fn launch(terminal: Terminal, plan: &Plan, home: &Path) -> Result<Command, String> {
    match terminal {
        Terminal::Terminal => Ok(osascript(
            "Terminal",
            &["activate", "do script (item 1 of argv)"],
            &plan.anywhere(),
        )),
        Terminal::ITerm2 => Ok(osascript(
            "iTerm",
            &[
                "activate",
                "set resumed to (create window with default profile)",
                "tell current session of resumed to write text (item 1 of argv)",
            ],
            &plan.anywhere(),
        )),
        Terminal::Ghostty => {
            let shell = login_shell();
            let mut open = Command::new("open");
            open.args(["-na", "Ghostty", "--args"])
                .arg(format!("--working-directory={}", plan.folder.display()))
                .arg("-e")
                .arg(&shell)
                .arg("-l")
                .arg("-c")
                // The shell stays once the session ends, as in a new tab.
                .arg(format!("{}; exec {} -l", plan.command, quote(&shell)));
            Ok(open)
        }
        Terminal::Warp => {
            let file = warp_launch_file(home);
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder).map_err(|error| {
                    format!("Warp's launch configuration could not be written: {error}.")
                })?;
            }
            std::fs::write(&file, warp_launch_configuration(plan)).map_err(|error| {
                format!("Warp's launch configuration could not be written: {error}.")
            })?;
            let mut open = Command::new("open");
            open.arg(format!("warp://launch/{WARP_LAUNCH_NAME}"));
            Ok(open)
        }
    }
}

/// `osascript` running an AppleScript that tells the application AppleScript
/// calls `app` to do `body`, with `line` its one argument: the command is
/// the script's argument, never part of its text.
fn osascript(app: &str, body: &[&str], line: &str) -> Command {
    let tell = format!("tell application \"{app}\"");
    let script = ["on run argv", &tell]
        .into_iter()
        .chain(body.iter().copied())
        .chain(["end tell", "end run"]);
    let mut osascript = Command::new("osascript");
    for statement in script {
        osascript.arg("-e").arg(statement);
    }
    osascript.arg(line);
    osascript
}

/// What the person is told when `terminal` would not open, from what the
/// system said (`stderr`).
fn failure(terminal: Terminal, stderr: &str) -> String {
    // -1743: the person, or macOS on their behalf, has not allowed this app
    // to control the terminal (errAEEventNotPermitted).
    if stderr.contains("-1743") || stderr.contains("Not authorized to send Apple events") {
        return format!(
            "macOS did not let Claudex History control {name}. Allow it in System Settings › \
             Privacy & Security › Automation: turn on {name} under Claudex History, then press \
             Resume again.",
            name = terminal.name()
        );
    }
    if stderr.is_empty() {
        format!("{} could not be opened.", terminal.name())
    } else {
        format!("{} could not be opened: {stderr}", terminal.name())
    }
}

/// The person's login shell, for the terminals that take the command to
/// run; zsh, macOS's own, when it cannot be told.
fn login_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| shell.starts_with('/'))
        .unwrap_or_else(|| "/bin/zsh".to_owned())
}

/// The name of the launch configuration Warp opens Resume from.
const WARP_LAUNCH_NAME: &str = "claudex-history-resume.yaml";

/// Where Warp reads launch configurations: the app's own file among them is
/// rewritten for each Resume.
fn warp_launch_file(home: &Path) -> PathBuf {
    home.join(".warp/launch_configurations")
        .join(WARP_LAUNCH_NAME)
}

/// A Warp launch configuration that opens a window in the plan's folder and
/// runs its command. Its strings are written as JSON strings, which YAML
/// reads as they are.
fn warp_launch_configuration(plan: &Plan) -> String {
    let text = |value: &str| serde_json::to_string(value).expect("a string serialises");
    format!(
        "---\nname: {name}\nwindows:\n  - tabs:\n      - layout:\n          cwd: {cwd}\n          \
         commands:\n            - exec: {exec}\n",
        name = text("Claudex History resume"),
        cwd = text(&plan.folder.to_string_lossy()),
        exec = text(&plan.command),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Session;

    fn stored(source: &'static str, id: &str, folder: Option<&str>) -> StoredSession {
        let mut session = Session::new(Source::new(source), id, SessionKind::Mine);
        session.folder = folder.map(str::to_owned);
        StoredSession {
            row_id: 1,
            session,
            state: SessionState::SourcePresent,
            project_id: None,
        }
    }

    /// Runs `line` in `sh` with `PATH` holding only a folder of stand-in
    /// `claude` and `codex` commands that print their arguments, and
    /// returns what was printed: what the line would run.
    fn run(line: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let bin = tempfile::tempdir().unwrap();
        for tool in ["claude", "codex"] {
            let path = bin.path().join(tool);
            std::fs::write(
                &path,
                format!("#!/bin/sh\nprintf '{tool} in %s\\n' \"$PWD\"\nfor a in \"$@\"; do printf '[%s]\\n' \"$a\"; done\n"),
            )
            .unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let output = Command::new("/bin/sh")
            .arg("-c")
            .arg(line)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.path().display()))
            .output()
            .unwrap();
        assert!(output.status.success(), "{line}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    #[test]
    fn resume_runs_claude_or_codex_with_the_session_id() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_str().unwrap();
        let claude = plan(
            &stored("claudeCode", "c1a0de00-1", Some(path)),
            Path::new("/"),
        )
        .unwrap();
        assert_eq!(claude.folder, folder.path());
        assert_eq!(claude.command, "claude --resume c1a0de00-1");
        let codex = plan(&stored("codex", "c0de0000-1", Some(path)), Path::new("/")).unwrap();
        assert_eq!(
            codex.command,
            format!("codex resume -C {path} -- c0de0000-1")
        );
    }

    #[test]
    fn an_id_that_could_be_read_as_an_option_is_never_resumed_or_opened() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().to_str();
        let (bin, _cli) = stand_in_cli("#!/bin/sh\nexit 0\n");
        let search = [bin.path().to_owned()];
        for (source, tool) in [("claudeCode", "Claude Code"), ("codex", "Codex")] {
            let reason = format!(
                "Its id is not a plain session id, so {tool} cannot be asked to resume it safely."
            );
            for id in [
                "--dangerously-bypass-approvals-and-sandbox",
                "--last",
                "-C",
                "",
                ".hidden",
                "_x",
                " c0de0000-1",
                "c0de 0000",
                "c0de;rm",
                "c0de/../x",
            ] {
                let session = stored(source, id, path);
                // Resume and Copy command both follow the plan.
                assert_eq!(plan(&session, Path::new("/")), Err(reason.clone()), "{id}");
                assert_eq!(
                    desktop_route(&session, Path::new("/"), &search),
                    Err(reason.clone()),
                    "{id}"
                );
                assert_eq!(
                    blocked(
                        &session.session.source,
                        id,
                        SessionKind::Mine,
                        session.state
                    ),
                    Some(reason.clone()),
                    "the row says so too: {id}"
                );
            }
        }
        // A UUID resumes as it is, after the `--` that ends Codex's options.
        let uuid = "c0de0000-0000-7000-8000-000000000001";
        let codex = plan(&stored("codex", uuid, path), Path::new("/")).unwrap();
        assert_eq!(
            codex.command,
            format!("codex resume -C {} -- {uuid}", quote(path.unwrap()))
        );
        let claude_uuid = "c1a0de00-0000-4000-8000-000000000001";
        let claude = plan(&stored("claudeCode", claude_uuid, path), Path::new("/")).unwrap();
        assert_eq!(claude.command, format!("claude --resume {claude_uuid}"));
        assert!(desktop_route(&stored("codex", uuid, path), Path::new("/"), &[]).is_ok());
        assert!(
            desktop_route(
                &stored("claudeCode", claude_uuid, path),
                Path::new("/"),
                &search
            )
            .is_ok()
        );
        // Names with dots and underscores after the first character are ids too.
        assert!(is_plain_id("agent-a1b2.c3_d4"));
        assert!(is_plain_id("7"));
    }

    #[test]
    fn the_copied_command_changes_to_the_folder_and_resumes_from_anywhere() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().canonicalize().unwrap();
        let line = plan(
            &stored("codex", "c0de0000-1", path.to_str()),
            Path::new("/"),
        )
        .unwrap()
        .anywhere();
        assert_eq!(
            run(&line),
            format!(
                "codex in {path}\n[resume]\n[-C]\n[{path}]\n[--]\n[c0de0000-1]\n",
                path = path.display()
            )
        );
    }

    #[test]
    fn a_folder_named_with_shell_characters_is_quoted_and_runs_nothing_else() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().canonicalize().unwrap();
        for name in [
            "with spaces",
            "it's \"quoted\"",
            "$HOME and $(touch ran)",
            "semi; touch ran",
            "back`touch ran`tick",
            "new\nline",
        ] {
            let folder = root.join(name);
            std::fs::create_dir(&folder).unwrap();
            for source in ["claudeCode", "codex"] {
                let resumed =
                    plan(&stored(source, "id-1", folder.to_str()), Path::new("/")).unwrap();
                let printed = run(&format!(
                    "cd {} && {}",
                    quote(&root.to_string_lossy()),
                    resumed.anywhere()
                ));
                assert!(
                    printed.starts_with(&format!(
                        "{} in {}\n",
                        resumed.command.split(' ').next().unwrap(),
                        folder.display()
                    )),
                    "{name}: {printed}"
                );
                assert!(printed.ends_with("[id-1]\n"), "{name}: {printed}");
                // An injected `touch ran` would leave a file where it ran.
                for place in [&root, &folder] {
                    assert!(!place.join("ran").exists(), "{name} ran something else");
                }
            }
        }
    }

    #[test]
    fn a_word_is_quoted_only_when_it_needs_to_be() {
        assert_eq!(
            quote("c1a0de00-0000-4000-8000-000000000001"),
            "c1a0de00-0000-4000-8000-000000000001"
        );
        assert_eq!(
            quote("/tmp/claudex-fixtures/quartz-app"),
            "/tmp/claudex-fixtures/quartz-app"
        );
        assert_eq!(quote(""), "''");
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote("$HOME;x"), "'$HOME;x'");
    }

    #[test]
    fn a_session_whose_folder_is_gone_resumes_in_the_home_folder() {
        let home = tempfile::tempdir().unwrap();
        let resumed = plan(
            &stored(
                "claudeCode",
                "id-1",
                Some("/tmp/claudex-fixtures/gone-project"),
            ),
            home.path(),
        )
        .unwrap();
        assert_eq!(resumed.folder, home.path());
        let unknown = plan(&stored("codex", "id-2", None), home.path()).unwrap();
        assert_eq!(unknown.folder, home.path());
        assert!(
            unknown
                .command
                .contains(&quote(&home.path().to_string_lossy()))
        );
    }

    #[test]
    fn a_session_left_only_in_the_archive_cannot_be_resumed_and_says_why() {
        let mut deleted = stored("claudeCode", "id-1", None);
        deleted.state = SessionState::SourceDeleted;
        assert_eq!(
            plan(&deleted, Path::new("/")).unwrap_err(),
            "Its source file is gone, so Claude Code cannot resume it: only the archive copy is left."
        );
        let mut subagent = stored("claudeCode", "agent-1", None);
        subagent.session.kind = SessionKind::Subagent;
        assert!(
            plan(&subagent, Path::new("/"))
                .unwrap_err()
                .contains("subagent")
        );
        let mut codex_subagent = stored("codex", "c0de0000-2", None);
        codex_subagent.session.kind = SessionKind::Subagent;
        assert!(plan(&codex_subagent, Path::new("/")).is_ok());
        assert_eq!(
            plan(&stored("cursor", "x", None), Path::new("/")).unwrap_err(),
            "Sessions from cursor cannot be resumed."
        );
        // The rule the library's rows carry is the one Resume follows.
        let reason = |stored: &StoredSession| {
            blocked(
                &stored.session.source,
                &stored.session.id,
                stored.session.kind,
                stored.state,
            )
        };
        assert_eq!(reason(&deleted), plan(&deleted, Path::new("/")).err());
        assert_eq!(reason(&subagent), plan(&subagent, Path::new("/")).err());
        assert_eq!(reason(&codex_subagent), None);
    }

    #[test]
    fn the_scripted_terminals_take_the_command_as_an_argument_never_as_script() {
        let resumed = Plan {
            folder: PathBuf::from("/tmp/a \"b\""),
            command: "claude --resume id-1".into(),
        };
        let home = Path::new("/nowhere");
        for terminal in [Terminal::Terminal, Terminal::ITerm2] {
            let command = launch(terminal, &resumed, home).unwrap();
            let args: Vec<_> = command
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            assert_eq!(command.get_program(), "osascript");
            let (line, statements) = args.split_last().unwrap();
            assert_eq!(line, &resumed.anywhere());
            assert!(statements.chunks(2).all(|pair| pair[0] == "-e"));
            let script: Vec<_> = statements.chunks(2).map(|pair| &pair[1]).collect();
            assert!(
                script.iter().all(|statement| !statement.contains("claude")),
                "{script:?}"
            );
            assert!(
                script
                    .iter()
                    .any(|statement| statement.contains("item 1 of argv"))
            );
        }
    }

    #[test]
    fn warp_reads_the_command_from_a_launch_configuration() {
        let resumed = Plan {
            folder: PathBuf::from("/tmp/a \"b\""),
            command: "codex resume -C '/tmp/a \"b\"' id-1".into(),
        };
        let yaml = warp_launch_configuration(&resumed);
        assert!(yaml.contains("cwd: \"/tmp/a \\\"b\\\"\"\n"), "{yaml}");
        assert!(
            yaml.contains("- exec: \"codex resume -C '/tmp/a \\\"b\\\"' id-1\"\n"),
            "{yaml}"
        );
        assert_eq!(
            warp_launch_file(Path::new("/Users/you")),
            Path::new("/Users/you/.warp/launch_configurations/claudex-history-resume.yaml")
        );
    }

    #[test]
    fn a_refused_automation_permission_says_how_to_allow_it() {
        let refused = failure(
            Terminal::ITerm2,
            "execution error: Not authorized to send Apple events to iTerm. (-1743)",
        );
        assert!(refused.contains("System Settings › Privacy & Security › Automation"));
        assert!(refused.contains("turn on iTerm2 under Claudex History"));
        assert_eq!(failure(Terminal::Warp, ""), "Warp could not be opened.");
    }

    #[test]
    fn every_terminal_is_offered_terminal_first_and_always_installed() {
        let home = tempfile::tempdir().unwrap();
        let choices = terminal_choices(home.path());
        let terminals: Vec<Terminal> = choices.iter().map(|choice| choice.terminal).collect();
        assert_eq!(terminals, Terminal::ALL);
        assert!(choices[0].installed, "Terminal is always installed");
        std::fs::create_dir_all(home.path().join("Applications/Warp.app")).unwrap();
        assert!(Terminal::Warp.installed_in(home.path()));
        let warp = terminal_choices(home.path())
            .into_iter()
            .find(|choice| choice.terminal == Terminal::Warp)
            .unwrap();
        assert!(warp.installed);
        let name = |terminal| serde_json::to_value(terminal).unwrap();
        assert_eq!(name(Terminal::ITerm2), "iTerm2");
        assert_eq!(name(Terminal::Terminal), "terminal");
        // Each is offered with the name the person knows it by, and one that
        // is not installed says so rather than being left out.
        let removed = TerminalChoice {
            terminal: Terminal::ITerm2,
            name: Terminal::ITerm2.name().to_owned(),
            installed: false,
        };
        assert_eq!(
            serde_json::to_value(removed).unwrap(),
            serde_json::json!({ "terminal": "iTerm2", "name": "iTerm2", "installed": false })
        );
    }

    /// `script` as an executable stand-in for `claude` in a folder of its own.
    fn stand_in_cli(script: &str) -> (tempfile::TempDir, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let bin = tempfile::tempdir().unwrap();
        let cli = bin.path().join("claude");
        std::fs::write(&cli, script).unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        (bin, cli)
    }

    fn args(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_desktop_route_passes_the_id_as_one_argument_never_through_a_shell() {
        let (bin, cli) = stand_in_cli("#!/bin/sh\nexit 0\n");
        let folder = tempfile::tempdir().unwrap();
        let route = desktop_route(
            &stored("claudeCode", "id-1", folder.path().to_str()),
            Path::new("/"),
            &[PathBuf::from("/nowhere"), bin.path().to_owned()],
        )
        .unwrap();
        let command = route.command();
        assert_eq!(command.get_program(), cli.as_os_str());
        assert_eq!(args(&command), ["--desktop", "--resume", "id-1"]);
        assert_eq!(command.get_current_dir(), Some(folder.path()));
        // Whatever the id, it would be one argument, never read by a shell.
        let odd = "id-1; rm -rf ~ $(touch x) 'q'";
        let route = DesktopRoute::Claude {
            cli,
            folder: folder.path().to_owned(),
            id: odd.into(),
        };
        assert_eq!(args(&route.command()), ["--desktop", "--resume", odd]);
    }

    #[test]
    fn a_codex_session_opens_its_thread_link() {
        let id = "c0de0000-0000-7000-8000-000000000001";
        let route = desktop_route(&stored("codex", id, None), Path::new("/"), &[]).unwrap();
        assert_eq!(
            route,
            DesktopRoute::Codex {
                link: format!("codex://threads/{id}")
            }
        );
        let command = route.command();
        assert_eq!(command.get_program(), "open");
        assert_eq!(args(&command), [format!("codex://threads/{id}")]);
        // Whatever the id, it would add nothing to the link.
        assert_eq!(link_segment("a b/c?d#e"), "a%20b%2Fc%3Fd%23e");
    }

    #[test]
    fn what_is_missing_for_the_desktop_app_is_named() {
        let missing = desktop_route(
            &stored("claudeCode", "id-1", None),
            Path::new("/"),
            &[PathBuf::from("/nowhere")],
        )
        .unwrap_err();
        assert!(
            missing.contains("The Claude Code CLI (claude) was not found"),
            "{missing}"
        );
        let codex = DesktopRoute::Codex {
            link: "codex://threads/x".into(),
        };
        assert_eq!(
            desktop_failure(
                &codex,
                "LSOpenURLsWithRole() failed with error -10814 for the URL codex://threads/x."
            ),
            "The Codex desktop app is not installed, so it cannot open this session."
        );
        let claude = DesktopRoute::Claude {
            cli: "/x/claude".into(),
            folder: "/".into(),
            id: "id-1".into(),
        };
        assert!(desktop_failure(&claude, "error: unknown option '--desktop'").contains("2.1.285"));
        assert_eq!(
            desktop_failure(&claude, "boom"),
            "The Claude desktop app could not open this session: boom"
        );
    }

    #[test]
    fn the_desktop_app_is_off_when_only_the_archive_copy_is_left() {
        let mut deleted = stored("codex", "c0de0000-1", None);
        deleted.state = SessionState::SourceDeleted;
        let reason = desktop_route(&deleted, Path::new("/"), &[]).unwrap_err();
        assert!(reason.starts_with("Its source file is gone"), "{reason}");
    }

    #[test]
    fn opening_in_the_desktop_app_reports_what_the_cli_said() {
        let (bin, cli) =
            stand_in_cli("#!/bin/sh\necho \"error: unknown option '--desktop'\" >&2\nexit 1\n");
        let route = DesktopRoute::Claude {
            cli,
            folder: bin.path().to_owned(),
            id: "id-1".into(),
        };
        assert!(
            open_in_desktop(&route)
                .unwrap_err()
                .contains("update it to 2.1.285")
        );
        let (bin, cli) = stand_in_cli("#!/bin/sh\n[ \"$3\" = id-1 ] || exit 2\n");
        let route = DesktopRoute::Claude {
            cli,
            folder: bin.path().to_owned(),
            id: "id-1".into(),
        };
        assert_eq!(
            open_in_desktop(&route),
            Ok("Asked the Claude desktop app to open it.".to_owned())
        );
    }

    #[test]
    fn the_resume_command_comes_from_the_session_in_the_library() {
        use tauri::Manager;
        let (_corpus, _data, index) = crate::test_support::indexed_corpus();
        // A rollout whose name holds an option where its id would be.
        let mut odd = Session::new(codex::SOURCE, "--last", SessionKind::Mine);
        odd.folder = Some("/tmp/claudex-fixtures/quartz-app".into());
        index
            .upsert_session(&odd, SessionState::SourcePresent)
            .unwrap();
        let app = crate::test_support::app_with(index);
        let command = |source: &'static str, id: &str| {
            crate::bridge::resume_command(
                app.handle().clone(),
                app.state(),
                Source::new(source),
                id.to_owned(),
            )
        };
        assert_eq!(
            command("claudeCode", "c1a0de00-0000-4000-8000-000000000001").unwrap(),
            "cd /tmp/claudex-fixtures/quartz-app && claude --resume c1a0de00-0000-4000-8000-000000000001"
        );
        assert_eq!(
            command("codex", "c0de0000-0000-7000-8000-000000000001").unwrap(),
            "cd /tmp/claudex-fixtures/quartz-app && codex resume -C /tmp/claudex-fixtures/quartz-app \
             -- c0de0000-0000-7000-8000-000000000001"
        );
        assert_eq!(
            command("codex", "--last").unwrap_err().message,
            "Its id is not a plain session id, so Codex cannot be asked to resume it safely."
        );
        // cc-robust worked in a folder that no longer exists.
        let home = app.path().home_dir().unwrap();
        let gone = command("claudeCode", "c1a0de00-0000-4000-8000-000000000007").unwrap();
        assert!(
            gone.starts_with(&format!(
                "cd {} && claude --resume ",
                quote(&home.to_string_lossy())
            )),
            "{gone}"
        );
        assert_eq!(
            command("claudeCode", "nope").unwrap_err().message,
            "This session is not in the library."
        );
    }

    #[test]
    fn opening_a_terminal_that_is_not_installed_says_so() {
        let home = tempfile::tempdir().unwrap();
        let resumed = Plan {
            folder: home.path().to_owned(),
            command: "claude --resume id-1".into(),
        };
        if !Terminal::Ghostty.installed_in(home.path()) {
            assert_eq!(
                open(Terminal::Ghostty, &resumed, home.path()).unwrap_err(),
                "Ghostty is not installed. Choose another terminal in Settings."
            );
        }
    }
}
