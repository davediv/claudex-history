//! What crosses between the core and the interface: the commands the interface
//! calls, the events it hears, and the error a failing command returns (D-92).
//!
//! Every type that crosses — here, in the [model](crate::model) and in the
//! modules whose status the interface shows, such as the indexer — is
//! exported to TypeScript by ts-rs (`bun run bindings`), so the interface's
//! types cannot drift from the core's without `bun run typecheck` failing.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::archive::Archive;
use crate::db::{
    Activity, ChipFilters, DayRange, DbError, ExcludedProject, FindHit, FindPart, Index, Library,
    MarkCounts, ProjectList, ProjectTimeline, RemovedSession, SearchGroup, SearchHit, SearchQuery,
    SearchResults, SessionDetail, SessionFilter, SessionMarks, SessionPage, Settings, StoreOrigin,
    StoredSession, SubagentSummary, SuggestKind, TagName, Theme, TranscriptPage, UsageQuery,
    UsageStats,
};
use crate::export::{self, ExportOptions, SessionMarkdown};
use crate::indexer::stores::{self, FolderReport, Retention};
use crate::indexer::{IndexStatus, Indexing};
use crate::lock;
use crate::model::{Message, Source};
use crate::paths::DataDir;
use crate::resume::{self, TerminalChoice};
use crate::update::{UpdateOffer, Updates};

/// The error a failing command returns to the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    /// What went wrong, in a sentence a person can read.
    pub message: String,
}

impl CommandError {
    /// An error saying `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<DbError> for CommandError {
    fn from(error: DbError) -> Self {
        Self::new(error.to_string())
    }
}

/// What [`Library::read`] and [`Library::write`] fail with: why the library
/// could not be opened, or the read or write failed.
impl From<String> for CommandError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

/// What a command returns.
pub type CommandResult<T> = Result<T, CommandError>;

/// The most rows one page of a list holds, whatever is asked for.
pub const MAX_PAGE: u32 = 500;

/// The app's version and where it keeps its own files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    /// The app's version.
    pub version: String,
    /// The app's data folder.
    pub data_dir: String,
}

/// The app's version and data folder.
#[tauri::command]
pub fn app_info<R: Runtime>(
    app: AppHandle<R>,
    data_dir: State<'_, DataDir>,
) -> CommandResult<AppInfo> {
    let data_dir = data_dir.0.to_str().ok_or_else(|| {
        CommandError::new(format!(
            "The data folder {} is not valid UTF-8.",
            data_dir.0.display()
        ))
    })?;
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: data_dir.to_owned(),
    })
}

/// Why the library could not be opened, if it could not; the interface
/// shows it in place of the library.
#[tauri::command]
pub fn library_problem(library: State<'_, Library>) -> Option<String> {
    library.problem().map(str::to_owned)
}

/// Where indexing stands: the stores found, how far the current run has
/// got, and what the last run did. The interface asks once when it starts and
/// follows the `indexStatus` event from then on.
#[tauri::command]
pub fn index_status(indexing: State<'_, Indexing>) -> IndexStatus {
    indexing.status()
}

/// A page of the library's list: up to `limit` (at most [`MAX_PAGE`]) of
/// the sessions `filter` lists, in `project` or in every project, narrowed
/// by `chips` (US-17), newest first, from `offset` on, and how many it lists
/// in all (US-06, US-07, US-25). It runs off the main thread, so a long list
/// never holds up the window.
#[tauri::command(async)]
pub fn session_page(
    library: State<'_, Library>,
    filter: SessionFilter,
    project: Option<i64>,
    offset: u32,
    limit: u32,
    chips: Option<ChipFilters>,
) -> CommandResult<SessionPage> {
    library
        .read(|index| {
            index.session_page(
                filter,
                project,
                offset,
                limit.min(MAX_PAGE),
                &chips.unwrap_or_default(),
            )
        })
        .map_err(CommandError::new)
}

/// Up to eight values the index holds for the chip `kind` that start with
/// `prefix`, to suggest while an operator is typed (US-17).
#[tauri::command(async)]
pub fn chip_values(
    library: State<'_, Library>,
    kind: SuggestKind,
    prefix: String,
) -> CommandResult<Vec<String>> {
    library
        .read(|index| index.chip_values(kind, &prefix))
        .map_err(CommandError::new)
}

/// The sidebar's projects, most recently active first, each with how many
/// sessions `filter` lists in it, and how many it lists in all (US-08, D-57).
#[tauri::command(async)]
pub fn projects(library: State<'_, Library>, filter: SessionFilter) -> CommandResult<ProjectList> {
    library
        .read(|index| index.project_list(filter))
        .map_err(CommandError::new)
}

/// The error for a session the library does not hold.
fn not_indexed() -> CommandError {
    CommandError::new("This session is not in the library.")
}

/// The error for a message the library does not hold.
fn message_not_indexed() -> CommandError {
    CommandError::new("This message is not in the library.")
}

/// The error for a project the library does not hold.
fn project_not_indexed() -> CommandError {
    CommandError::new("This project is not in the library.")
}

/// The session `id` from `source` as its transcript's header names it
/// (US-09).
#[tauri::command(async)]
pub fn session_detail(
    library: State<'_, Library>,
    source: Source,
    id: String,
) -> CommandResult<SessionDetail> {
    library
        .read(|index| index.session_detail(&source, &id))?
        .ok_or_else(not_indexed)
}

/// A page of the transcript of the session `id` from `source`: up to
/// `limit` (at most [`MAX_PAGE`]) of the messages it shows, with `context`
/// or without (D-77), in recorded order, from `offset` on, and how many it
/// shows in all. Tool output is cut to a size cap (D-79), so a page of a
/// 30 MB session arrives at once (NFR-03).
#[tauri::command(async)]
pub fn transcript_page(
    library: State<'_, Library>,
    source: Source,
    id: String,
    context: bool,
    offset: u32,
    limit: u32,
) -> CommandResult<TranscriptPage> {
    library
        .read(|index| index.transcript_page(&source, &id, context, offset, limit.min(MAX_PAGE)))?
        .ok_or_else(not_indexed)
}

/// The records of the session `id` from `source` that its reader could not
/// read, exactly as recorded, for "View raw" (D-78).
#[tauri::command(async)]
pub fn unrecognised_records(
    library: State<'_, Library>,
    source: Source,
    id: String,
) -> CommandResult<Vec<Message>> {
    library
        .read(|index| index.unrecognised_records(&source, &id))?
        .ok_or_else(not_indexed)
}

/// The message at `order` in the session `id` from `source`, whole: its tool
/// output uncut, for "Show all" (D-79).
#[tauri::command(async)]
pub fn transcript_message(
    library: State<'_, Library>,
    source: Source,
    id: String,
    order: u64,
) -> CommandResult<Message> {
    library
        .read(|index| index.transcript_message(&source, &id, order))?
        .ok_or_else(message_not_indexed)
}

/// The subagents the session `id` from `source` started, each tied to the
/// call that spawned it and with its message count, so that call's chip can
/// open its transcript in place (US-11, D-80).
#[tauri::command(async)]
pub fn subagents(
    library: State<'_, Library>,
    source: Source,
    id: String,
) -> CommandResult<Vec<SubagentSummary>> {
    library
        .read(|index| index.subagents(&source, &id))?
        .ok_or_else(not_indexed)
}

/// Every place `query` occurs, ignoring case, in the transcript of the
/// session `id` from `source`, shown with `context` or without: each message
/// part it occurs in, collapsed or off screen, and how often (US-13).
#[tauri::command(async)]
pub fn transcript_find(
    library: State<'_, Library>,
    source: Source,
    id: String,
    context: bool,
    query: String,
) -> CommandResult<Vec<FindHit>> {
    library
        .read(|index| index.transcript_find(&source, &id, context, &query))?
        .ok_or_else(not_indexed)
}

/// The message at `order` in the session `id` from `source` as Markdown, for
/// its copy action (US-30): what was said as written, or a tool call with its
/// input and output, and context labelled as what it is.
#[tauri::command(async)]
pub fn message_markdown(
    library: State<'_, Library>,
    source: Source,
    id: String,
    order: u64,
) -> CommandResult<String> {
    library
        .read(|index| export::message_markdown(index, &source, &id, order))?
        .ok_or_else(message_not_indexed)
}

/// What the quick-search panel copies from the message at `order` in the
/// session `id` from `source` (US-19): the text of the part `part` its hit
/// is in, with likely secrets masked (US-32, NFR-13); the message it came
/// from is unchanged.
#[tauri::command(async)]
pub fn panel_copy(
    library: State<'_, Library>,
    source: Source,
    id: String,
    order: u64,
    part: FindPart,
) -> CommandResult<String> {
    library
        .read(|index| export::panel_copy(index, &source, &id, order, part))?
        .ok_or_else(message_not_indexed)
}

/// Tokens and their estimated cost over `query`'s period by day, week or
/// month, split by source and model, with each project's (US-35, US-36).
/// Every session counts, whatever the list filter (D-57).
#[tauri::command(async)]
pub fn usage_stats(library: State<'_, Library>, query: UsageQuery) -> CommandResult<UsageStats> {
    library
        .read(|index| index.usage_stats(&query))
        .map_err(CommandError::new)
}

/// When the person worked over the period `range` (US-37): sessions and
/// prompts per local day, and the hours and weekdays the prompts fall on.
#[tauri::command(async)]
pub fn activity(library: State<'_, Library>, range: DayRange) -> CommandResult<Activity> {
    library
        .read(|index| index.activity(&range))
        .map_err(CommandError::new)
}

/// The project at `project` as its timeline's header shows it (US-26): its
/// counts under `filter`, its branches, and every session's cost (D-57).
#[tauri::command(async)]
pub fn project_timeline(
    library: State<'_, Library>,
    filter: SessionFilter,
    project: i64,
) -> CommandResult<ProjectTimeline> {
    library
        .read(|index| index.project_timeline(filter, project))?
        .ok_or_else(project_not_indexed)
}

/// Stars the session `id` from `source`, or takes its star away (US-33), and
/// returns its marks. It is kept in the app's own data, never in a vendor's
/// files (D-26).
#[tauri::command(async)]
pub fn set_starred<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    source: Source,
    id: String,
    starred: bool,
) -> CommandResult<SessionMarks> {
    mark(&app, &library, &indexing, |index| {
        index.set_starred(&source, &id, starred)
    })
}

/// Gives the session `id` from `source` the tag `tag`, free-form, unless it
/// holds it already, case aside (US-34), and returns its marks.
#[tauri::command(async)]
pub fn add_tag<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    source: Source,
    id: String,
    tag: String,
) -> CommandResult<SessionMarks> {
    let name = TagName::parse(&tag).map_err(CommandError::new)?;
    mark(&app, &library, &indexing, |index| {
        index.add_tag(&source, &id, &name)
    })
}

/// Takes the tag `tag`, case aside, off the session `id` from `source`, and
/// returns its marks.
#[tauri::command(async)]
pub fn remove_tag<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    source: Source,
    id: String,
    tag: String,
) -> CommandResult<SessionMarks> {
    let name = TagName::parse(&tag).map_err(CommandError::new)?;
    mark(&app, &library, &indexing, |index| {
        index.remove_tag(&source, &id, &name)
    })
}

/// Makes `change` to a session's marks, and returns them, or says the
/// session is not in the library; then has every window showing marks
/// fetch them again.
fn mark<R: Runtime>(
    app: &AppHandle<R>,
    library: &Library,
    indexing: &Indexing,
    change: impl FnOnce(&mut Index) -> Result<Option<SessionMarks>, DbError>,
) -> CommandResult<SessionMarks> {
    let marks = library.write(change)?.ok_or_else(not_indexed)?;
    indexing.marks_changed(app);
    Ok(marks)
}

/// How many sessions the filter lists are starred, and each tag in use with
/// how many it holds, for the sidebar (US-08).
#[tauri::command(async)]
pub fn mark_counts(
    library: State<'_, Library>,
    filter: SessionFilter,
) -> CommandResult<MarkCounts> {
    library
        .read(|index| index.mark_counts(filter))
        .map_err(CommandError::new)
}

/// Every terminal Resume knows (D-82) — Terminal, iTerm2, Ghostty and Warp —
/// each with its name and whether it is installed on this Mac: Terminal
/// always is. One since removed can still be named as the one chosen.
#[tauri::command(async)]
pub fn terminals<R: Runtime>(app: AppHandle<R>) -> CommandResult<Vec<TerminalChoice>> {
    Ok(resume::terminal_choices(&home_dir(&app)?))
}

/// Resumes the session `id` from `source` in the terminal chosen in settings,
/// opened in its folder (US-27, D-53); or says why it could not, such as its
/// source file being gone or macOS refusing the terminal's automation.
#[tauri::command(async)]
pub fn resume_session<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    source: Source,
    id: String,
) -> CommandResult<()> {
    let plan = resume_plan(&app, &library, &source, &id)?;
    let terminal = library.read(Index::settings)?.terminal;
    eprintln!(
        "Claudex History: resuming {id} in {} from {}: {}",
        terminal.name(),
        plan.folder.display(),
        plan.command
    );
    resume::open(terminal, &plan, &home_dir(&app)?).map_err(CommandError::new)
}

/// The one command that resumes the session `id` from `source` from any
/// folder, for Copy command (US-29).
#[tauri::command(async)]
pub fn resume_command<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    source: Source,
    id: String,
) -> CommandResult<String> {
    Ok(resume_plan(&app, &library, &source, &id)?.anywhere())
}

/// How the session `id` from `source` resumes, its folder looked up in the
/// person's home folder once it is gone; or why it cannot, or the error for
/// one the library does not hold.
fn resume_plan<R: Runtime>(
    app: &AppHandle<R>,
    library: &Library,
    source: &Source,
    id: &str,
) -> CommandResult<resume::Plan> {
    let stored = stored_session(library, source, id)?;
    resume::plan(&stored, &home_dir(app)?).map_err(CommandError::new)
}

/// Opens the session `id` from `source` in its vendor's desktop app, by the
/// vendor's own route (US-28, D-44, D-49), and says it asked, as the
/// interface shows it; or says what is missing or what failed.
#[tauri::command(async)]
pub fn open_in_desktop<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    source: Source,
    id: String,
) -> CommandResult<String> {
    let home = home_dir(&app)?;
    let stored = stored_session(&library, &source, &id)?;
    let route = resume::desktop_route(&stored, &home, &resume::cli_search_path(&home))
        .map_err(CommandError::new)?;
    eprintln!(
        "Claudex History: opening {id} in the desktop app: {:?}",
        route.command()
    );
    resume::open_in_desktop(&route).map_err(CommandError::new)
}

/// The session `id` from `source` as the index holds it, or the error for
/// one it does not.
fn stored_session(library: &Library, source: &Source, id: &str) -> CommandResult<StoredSession> {
    library
        .read(|index| index.session(source, id))?
        .ok_or_else(not_indexed)
}

/// The person's home folder.
fn home_dir<R: Runtime>(app: &AppHandle<R>) -> CommandResult<std::path::PathBuf> {
    app.path()
        .home_dir()
        .map_err(|error| CommandError::new(format!("The home folder could not be found: {error}")))
}

/// The session `id` from `source` as Markdown, for Export's Copy (US-31): a
/// header naming it, then each message under its author, with the tool
/// calls and thinking `options` asks for. Markdown is the only format (D-83).
#[tauri::command(async)]
pub fn session_markdown(
    library: State<'_, Library>,
    source: Source,
    id: String,
    options: ExportOptions,
) -> CommandResult<String> {
    Ok(exported(&library, &source, &id, options)?.markdown)
}

/// Saves the session `id` from `source` as Markdown, as `options` asks, to a
/// file the person picks in the system's save panel, which proposes a name
/// from its title and date (US-31). Returns where it saved, or `None` when
/// they cancel; a file that cannot be written is the error, saying why.
#[tauri::command(async)]
pub fn save_session_markdown<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    source: Source,
    id: String,
    options: ExportOptions,
) -> CommandResult<Option<String>> {
    // Written before the panel opens, so the index is not held while it is.
    let export = exported(&library, &source, &id, options)?;
    let Some(path) = pick_save_path(&app, &export.file_name)? else {
        return Ok(None);
    };
    export::save(&path, &export.markdown).map_err(CommandError::new)?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// The session `id` from `source` as Markdown, as `options` asks, its times
/// in the Mac's time zone; or the error for a session not in the library.
fn exported(
    library: &Library,
    source: &Source,
    id: &str,
    options: ExportOptions,
) -> CommandResult<SessionMarkdown> {
    library
        .read(|index| export::session_markdown(index, source, id, options, export::local))?
        .ok_or_else(not_indexed)
}

/// Asks the person where to save a Markdown file with the system's save
/// panel, proposing `name`; `None` when they cancel.
fn pick_save_path<R: Runtime>(
    app: &AppHandle<R>,
    name: &str,
) -> CommandResult<Option<std::path::PathBuf>> {
    // The panel is macOS's: elsewhere there is none to show.
    #[cfg(target_os = "macos")]
    let pick = {
        let name = name.to_owned();
        move || {
            rfd::FileDialog::new()
                .set_title("Save the session as Markdown")
                .set_file_name(name)
                .add_filter("Markdown", &["md"])
                .save_file()
        }
    };
    #[cfg(not(target_os = "macos"))]
    let pick = {
        let _ = name;
        || None
    };
    on_main_thread(app, "The save panel", pick)
}

/// Runs `pick`, which shows one of the system's panels, on the main thread
/// the panels belong to, and returns what it picked; `what` names the panel,
/// such as "The save panel", when it fails. Only macOS has the panels.
fn on_main_thread<R: Runtime, T: Send + 'static>(
    app: &AppHandle<R>,
    what: &str,
    pick: impl FnOnce() -> T + Send + 'static,
) -> CommandResult<T> {
    #[cfg(target_os = "macos")]
    {
        let (sender, picked) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let _ = sender.send(pick());
        })
        .map_err(|error| CommandError::new(format!("{what} failed: {error}")))?;
        picked
            .recv()
            .map_err(|_| CommandError::new(format!("{what} closed unexpectedly.")))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, pick);
        Err(CommandError::new(format!(
            "{what} is not available on this system yet."
        )))
    }
}

/// Rebuilds the index: every session is read again from the start, from its
/// store or, once its source is deleted, from its archive copy, while the
/// library stays usable with what it holds (NFR-10, D-93). The person's own
/// data is kept. It goes on across a relaunch until done, and pauses with
/// indexing.
#[tauri::command(async)]
pub fn rebuild_index(
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
) -> CommandResult<()> {
    library.write(|index| index.reread_all())?;
    indexing.rescan();
    Ok(())
}

/// Searches, on a connection to the index of their own, so a newer search
/// stops the one in flight without touching any other command (NFR-02).
#[derive(Default)]
pub struct Searching {
    /// The number of the newest search asked for.
    latest: std::sync::atomic::AtomicU64,
    /// The search connection, opened on the first search and kept.
    connection: std::sync::Mutex<Option<Index>>,
    /// What stops the search running on it, for a newer one.
    interrupt: std::sync::Mutex<Option<rusqlite::InterruptHandle>>,
}

/// The messages `query` matches across both sources and every project,
/// grouped by session and ranked (US-14). `None` when a newer search
/// replaced it before it finished: its answer would be stale.
#[tauri::command(async)]
pub fn search(
    searching: State<'_, Searching>,
    library: State<'_, Library>,
    data_dir: State<'_, DataDir>,
    query: SearchQuery,
) -> CommandResult<Option<SearchResults>> {
    use std::sync::atomic::Ordering;
    if let Library::Unavailable(reason) = &*library {
        return Err(CommandError::new(reason.clone()));
    }
    let mine = searching.latest.fetch_add(1, Ordering::SeqCst) + 1;
    // The search in flight, if any, is stale now.
    if let Some(interrupt) = lock(&searching.interrupt).as_ref() {
        interrupt.interrupt();
    }
    let mut connection = lock(&searching.connection);
    if searching.latest.load(Ordering::SeqCst) != mine {
        return Ok(None);
    }
    if connection.is_none() {
        let index = Index::open_in(&data_dir.0)?;
        *lock(&searching.interrupt) = Some(index.interrupt_handle());
        *connection = Some(index);
    }
    let index = connection.as_ref().expect("opened above");
    match index.search(&query) {
        Ok(results) => Ok(Some(results)),
        Err(DbError::Sqlite(error))
            if error.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted) =>
        {
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

/// Every setting, each at its stored value or its default (US-43).
#[tauri::command(async)]
pub fn settings(library: State<'_, Library>) -> CommandResult<Settings> {
    library.read(Index::settings).map_err(CommandError::new)
}

/// Sets each setting `changes` names to its value, all or none, and returns
/// every setting as it now stands. The app follows the change at once, and
/// every window hears it in the `settings` event.
#[tauri::command(async)]
pub fn update_settings<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    changes: Map<String, Value>,
) -> CommandResult<Settings> {
    let hotkey = match changes.get("quickSearchHotkey") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(hotkey)) => Some(Some(hotkey.as_str())),
        Some(_) => return Err(CommandError::new("A hotkey is a shortcut or none.")),
    };
    let login = match changes.get("launchAtLogin") {
        Some(Value::Bool(enabled)) => Some(*enabled),
        _ => None,
    };
    // As saved, to put back what is changed at once should the change not be
    // saved. An unavailable library saves nothing, so nothing is changed.
    let saved = library.read(Index::settings)?;
    // Changed at once, before it is saved: a shortcut that cannot be
    // registered leaves the setting as it was.
    let replaced = hotkey
        .map(|wanted| crate::panel::change_hotkey(&app, wanted))
        .transpose()?;
    // Turned on or off at once too: a login item that cannot be registered
    // leaves the setting as it was.
    let written = match login.map(crate::tray::login::set_for_this_app).transpose() {
        Ok(_) => library.write(|index| index.update_settings(&changes)),
        Err(error) => Err(error.to_string()),
    };
    let settings = match written {
        Ok(settings) => settings,
        Err(error) => {
            // Nothing was saved: what was changed at once is put back, as far
            // as it can be.
            if let Some(replaced) = replaced {
                crate::panel::restore_hotkey(&app, replaced);
            }
            if login.is_some_and(|enabled| enabled != saved.launch_at_login) {
                let _ = crate::tray::login::set_for_this_app(saved.launch_at_login);
            }
            return Err(CommandError::new(error));
        }
    };
    announce_settings(&app, &settings);
    // Turned on, the archive copies every session soon, not on its next
    // change.
    if changes.get("archiveEnabled") == Some(&Value::Bool(true))
        && let Some(indexing) = app.try_state::<Indexing>()
    {
        indexing.rescan();
    }
    Ok(settings)
}

/// Why the quick-search hotkey the settings hold is not registered, when it
/// could not be, as the app started or again after another could not be, and
/// none has been since; none when it is, or when there is none (US-41, D-85).
#[tauri::command]
pub fn hotkey_problem<R: Runtime>(app: AppHandle<R>) -> Option<String> {
    crate::panel::hotkey_problem(&app)
}

/// Says the quick-search panel is on screen, drawn, so the core logs how
/// long it took after it was asked for (NFR-04).
#[tauri::command]
pub fn panel_shown<R: Runtime>(app: AppHandle<R>) {
    crate::panel::shown(&app);
}

/// Puts the quick-search panel away, the focus back on the app that was in
/// front, as the panel's Hide the panel shortcut asks.
#[tauri::command]
pub fn hide_panel<R: Runtime>(app: AppHandle<R>) {
    crate::panel::dismiss(&app);
}

/// Puts the quick-search panel away and opens the main window on `hit`,
/// highlighted (US-19).
#[tauri::command]
pub fn open_hit<R: Runtime>(app: AppHandle<R>, hit: PanelHit) -> CommandResult<()> {
    crate::panel::hide(&app);
    crate::tray::show_main_window(&app);
    emit(&app, &CoreEvent::OpenHit(hit))
        .map_err(|error| CommandError::new(format!("The hit could not be opened: {error}")))
}

/// The update on offer: the newer version the last check found, with its
/// notes, unless the person put it off with Later (US-43, D-66). The
/// `updateOffer` event carries the same as it changes.
#[tauri::command]
pub fn update_offer(updates: State<'_, Updates>) -> Option<UpdateOffer> {
    updates.offer()
}

/// Checks the release feed now, as Settings' Check now asks, whether or not
/// the scheduled check is on, and returns the newer version it lists, or
/// none when this is the newest; a newer one is offered in every window
/// again. A feed that cannot be read is the error, saying why.
#[tauri::command]
pub async fn check_for_update<R: Runtime>(app: AppHandle<R>) -> CommandResult<Option<UpdateOffer>> {
    crate::update::check(&app)
        .await
        .map_err(|error| CommandError::new(format!("The release feed could not be read: {error}")))
}

/// Puts the update on offer off until the next check (Later), in every
/// window.
#[tauri::command]
pub fn dismiss_update<R: Runtime>(app: AppHandle<R>) {
    crate::update::dismiss(&app);
}

/// Downloads the update on offer, verifies its signature against the app's
/// updater key, installs it and relaunches the app (US-43, D-66); or says why
/// it did not, such as a download whose signature does not verify, which is
/// refused. The download's progress is the `progress` event's `update` job.
#[tauri::command]
pub async fn install_update<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    crate::update::install(&app)
        .await
        .map_err(CommandError::new)
}

/// Pauses or resumes indexing as the settings screen does, for the menu bar
/// menu: the choice is saved, holds across a relaunch, and every window
/// hears it (D-94).
pub fn set_indexing_paused<R: Runtime>(app: &AppHandle<R>, paused: bool) -> CommandResult<()> {
    let library = app.state::<Library>();
    let settings = library.write(|index| index.set_setting("indexingPaused", paused))?;
    announce_settings(app, &settings);
    Ok(())
}

/// Makes the app follow `settings`, and tells every window.
fn announce_settings<R: Runtime>(app: &AppHandle<R>, settings: &Settings) {
    apply_settings(app, settings);
    let _ = emit(app, &CoreEvent::Settings(settings.clone()));
}

/// How much space one source's archive copies take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SourceBytes {
    /// The source.
    pub source: Source,
    /// The bytes its copies take.
    pub bytes: u64,
}

/// The space the app's own copies take, and what a purge would take out of
/// the library (US-23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Storage {
    /// The archive's size, by source, every source that has copies.
    pub archive: Vec<SourceBytes>,
    /// The index's size, in bytes.
    pub index: u64,
    /// How many sessions the library lists only because the archive kept
    /// them: those whose source was deleted.
    pub source_deleted: u32,
}

/// The space the archive in `data_dir` takes, by source.
fn archive_sizes(data_dir: &std::path::Path) -> CommandResult<Vec<SourceBytes>> {
    Ok(Archive::in_data_dir(data_dir)
        .sizes()
        .map_err(|error| CommandError::new(format!("The archive could not be measured: {error}")))?
        .into_iter()
        .map(|(source, bytes)| SourceBytes {
            source: Source::from(source),
            bytes,
        })
        .collect())
}

/// The space the index and the archive in `data_dir` take, and how many
/// sessions the archive alone keeps.
fn storage_in(library: &Library, data_dir: &std::path::Path) -> CommandResult<Storage> {
    Ok(Storage {
        archive: archive_sizes(data_dir)?,
        index: crate::db::index_bytes(data_dir),
        source_deleted: library.read(Index::source_deleted_count)?,
    })
}

/// Diagnostics for a bug report (US-44, D-96): the app's, macOS's and the
/// CLIs' versions, and counts of stores, sessions and unrecognised records,
/// and the space the app takes. None of the person's conversations, titles,
/// projects or folders; the interface copies it to the clipboard. A library
/// that cannot be opened, when a report is wanted most, leaves out the
/// sessions and says why.
#[tauri::command(async)]
pub fn diagnostics<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    data_dir: State<'_, DataDir>,
) -> CommandResult<String> {
    let system = crate::diagnostics::System::current(&app.package_info().version.to_string());
    let sessions = library
        .read(Index::session_tallies)
        .map_err(|reason| crate::diagnostics::without_folder(&reason, &data_dir.0));
    // Nothing is indexed without the library, so its stores are found now.
    let stores = if library.problem().is_some() {
        stores::locate(&stores::Environment::current())
            .iter()
            .map(|store| stores::survey(store).0)
            .collect()
    } else {
        indexing.status().stores
    };
    let archive = archive_sizes(&data_dir.0)?;
    Ok(crate::diagnostics::report(
        &system,
        &stores,
        sessions.as_deref().map_err(String::as_str),
        &archive,
        crate::db::index_bytes(&data_dir.0),
    ))
}

/// The space the archive, by source, and the index take, and how many
/// sessions only the archive keeps (US-23, D-86).
#[tauri::command(async)]
pub fn storage(
    library: State<'_, Library>,
    data_dir: State<'_, DataDir>,
) -> CommandResult<Storage> {
    storage_in(&library, &data_dir.0)
}

/// Purges the archive (D-86): turns it off, so no new copy is made, takes
/// the sessions only it kept out of the library, and deletes every copy.
/// Returns the space taken afterwards.
#[tauri::command(async)]
pub fn purge_archive<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    data_dir: State<'_, DataDir>,
) -> CommandResult<Storage> {
    let purge = || {
        let settings = library.write(|index| {
            let settings = index.set_setting("archiveEnabled", false)?;
            index.purge_archived()?;
            Ok(settings)
        })?;
        Archive::in_data_dir(&data_dir.0).purge().map_err(|error| {
            CommandError::new(format!("The archive could not be purged: {error}"))
        })?;
        Ok::<_, CommandError>(settings)
    };
    // A run in progress stops before archiving another session.
    let settings = match app.try_state::<Indexing>() {
        Some(indexing) => indexing.change(&app, purge),
        None => purge(),
    }?;
    announce_settings(&app, &settings);
    storage_in(&library, &data_dir.0)
}

/// Asks the person for a folder with the system's folder picker (D-67);
/// `None` when they cancel.
#[tauri::command(async)]
pub fn pick_folder<R: Runtime>(app: AppHandle<R>) -> CommandResult<Option<String>> {
    // The picker is macOS's: elsewhere there is none to show.
    #[cfg(target_os = "macos")]
    let pick = || {
        rfd::FileDialog::new()
            .set_title("Add a folder of sessions")
            .pick_folder()
    };
    #[cfg(not(target_os = "macos"))]
    let pick = || None::<std::path::PathBuf>;
    let folder = on_main_thread(&app, "The folder picker", pick)?;
    Ok(folder.map(|folder| folder.to_string_lossy().into_owned()))
}

/// The folders the person added (D-67), each with what it holds.
#[tauri::command(async)]
pub fn extra_folders(library: State<'_, Library>) -> CommandResult<Vec<FolderReport>> {
    let settings = library.read(Index::settings)?;
    Ok(folder_reports(&settings))
}

/// What each folder `settings` adds beside the stores holds, in their order.
fn folder_reports(settings: &Settings) -> Vec<FolderReport> {
    settings
        .extra_folders
        .iter()
        .map(|folder| stores::folder_report(std::path::Path::new(folder)))
        .collect()
}

/// Adds the folder at `path` to those read and watched beside the stores
/// (US-22, D-67): its sessions are indexed, those already known kept once
/// (D-75). Returns every folder added. A folder that is not there, is
/// already listed, or is a store already read is refused.
#[tauri::command(async)]
pub fn add_folder<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    path: String,
) -> CommandResult<Vec<FolderReport>> {
    let folder =
        crate::paths::folder_from(std::ffi::OsStr::new(&path), std::env::home_dir().as_deref())
            .filter(|folder| folder.is_dir())
            .ok_or_else(|| CommandError::new(format!("There is no folder at {path}.")))?;
    let text = folder.to_string_lossy().into_owned();
    if let Some(store) = indexing
        .status()
        .stores
        .into_iter()
        .find(|store| store.origin != StoreOrigin::ExtraFolder && store.path == text)
    {
        return Err(CommandError::new(format!(
            "{text} is already read as the {} store.",
            store.name
        )));
    }
    change_folders(&app, &library, &indexing, |folders| {
        if folders.contains(&text) {
            return Err(DbError::InvalidSetting(format!(
                "{text} is already in the list."
            )));
        }
        folders.push(text);
        Ok(())
    })
}

/// Changes the folders read beside the stores with `edit`, tells every
/// window, and reads the stores again for the change.
fn change_folders<R: Runtime>(
    app: &AppHandle<R>,
    library: &Library,
    indexing: &Indexing,
    edit: impl FnOnce(&mut Vec<String>) -> Result<(), DbError>,
) -> CommandResult<Vec<FolderReport>> {
    let settings = library.write(|index| {
        let mut folders = index.settings()?.extra_folders;
        edit(&mut folders)?;
        index.set_setting("extraFolders", folders)
    })?;
    announce_settings(app, &settings);
    indexing.rescan();
    Ok(folder_reports(&settings))
}

/// Takes the folder at `path` out of those read beside the stores. Its
/// sessions have lost their source: kept, marked source deleted, while the
/// archive is on (D-22). Returns the folders left.
#[tauri::command(async)]
pub fn remove_folder<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    path: String,
) -> CommandResult<Vec<FolderReport>> {
    change_folders(&app, &library, &indexing, |folders| {
        folders.retain(|folder| folder != &path);
        Ok(())
    })
}

/// Takes the session `id` from `source` out of the app (US-38, D-51): its
/// index entries and archive copy are deleted, with its subagents', and it
/// is not indexed again while it is listed as removed. The vendor's file is
/// not touched (D-20).
#[tauri::command(async)]
pub fn remove_session<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    data_dir: State<'_, DataDir>,
    indexing: State<'_, Indexing>,
    source: Source,
    id: String,
) -> CommandResult<()> {
    indexing.change(&app, || {
        let removed = library
            .write(|index| index.remove_session(&source, &id))?
            .ok_or_else(not_indexed)?;
        Archive::in_data_dir(&data_dir.0)
            .remove_all(removed.iter().map(|id| (&source, id.as_str())))
            .map_err(|error| {
                CommandError::new(format!(
                    "The session was removed, but its archive copy could not be deleted: {error}"
                ))
            })
    })
}

/// The sessions the person removed, most recently first, each saying
/// whether its source file is still there to restore it from (US-40, D-108).
#[tauri::command(async)]
pub fn removed_sessions(library: State<'_, Library>) -> CommandResult<Vec<RemovedSession>> {
    library
        .read(Index::removed_sessions)
        .map_err(CommandError::new)
}

/// Restores the session `id` from `source` the person removed: it is
/// indexed and archived again from its source file, if that is still there
/// (US-40).
#[tauri::command(async)]
pub fn restore_session(
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    source: Source,
    id: String,
) -> CommandResult<()> {
    if !library.write(|index| index.restore_session(&source, &id))? {
        return Err(CommandError::new(
            "This session is not among those removed.",
        ));
    }
    indexing.rescan();
    Ok(())
}

/// How many sessions the project `project` holds, subagents included: the
/// copies excluding it would delete (D-108).
#[tauri::command(async)]
pub fn project_session_count(library: State<'_, Library>, project: i64) -> CommandResult<u32> {
    library
        .read(|index| index.project_session_count(project))
        .map_err(CommandError::new)
}

/// Keeps the project `project` out of the app (US-39, D-51): the app's
/// copies of its sessions are deleted, index entries and archive copies
/// alike, and no session started in its repository, from either source, is
/// indexed or archived again until it is included. The vendors' files are
/// not touched (D-20).
#[tauri::command(async)]
pub fn exclude_project<R: Runtime>(
    app: AppHandle<R>,
    library: State<'_, Library>,
    data_dir: State<'_, DataDir>,
    indexing: State<'_, Indexing>,
    project: i64,
) -> CommandResult<()> {
    indexing.change(&app, || {
        let left = library
            .write(|index| index.exclude_project(project))?
            .ok_or_else(project_not_indexed)?;
        Archive::in_data_dir(&data_dir.0)
            .remove_all(left.iter().map(|(source, id)| (source, id.as_str())))
            .map_err(|error| {
                CommandError::new(format!(
                    "The project was excluded, but an archive copy could not be deleted: {error}"
                ))
            })
    })
}

/// The projects the person excluded, most recently first (US-40).
#[tauri::command(async)]
pub fn excluded_projects(library: State<'_, Library>) -> CommandResult<Vec<ExcludedProject>> {
    library
        .read(Index::excluded_projects)
        .map_err(CommandError::new)
}

/// Includes the excluded project rooted at `root` again: its sessions are
/// indexed again from the source files that still exist (US-40, D-108).
#[tauri::command(async)]
pub fn include_project(
    library: State<'_, Library>,
    indexing: State<'_, Indexing>,
    root: String,
) -> CommandResult<()> {
    if !library.write(|index| index.include_project(&root))? {
        return Err(CommandError::new(
            "This project is not among those excluded.",
        ));
    }
    indexing.rescan();
    Ok(())
}

/// How long Claude Code keeps sessions, read from its settings file and
/// never written (US-24, D-42, D-56): the file in the Claude Code store
/// indexing found, or in `~/.claude` before it has.
#[tauri::command(async)]
pub fn vendor_retention(indexing: State<'_, Indexing>) -> Retention {
    let store = indexing
        .status()
        .stores
        .into_iter()
        .find(|store| store.source == crate::reader::claude::SOURCE)
        .map(|store| std::path::PathBuf::from(store.path))
        .or_else(|| std::env::home_dir().map(|home| home.join(".claude")))
        .unwrap_or_default();
    stores::retention(&store)
}

/// Makes the app follow the settings the core acts on: the windows' own
/// theme, so their title bars match the interface's (D-109), and whether
/// indexing is paused (D-94).
pub fn apply_settings<R: Runtime>(app: &AppHandle<R>, settings: &Settings) {
    crate::indexer::follow_settings(app, settings);
    let theme = match settings.theme {
        Theme::Dark => Some(tauri::Theme::Dark),
        Theme::Light => Some(tauri::Theme::Light),
        Theme::System => None,
    };
    for window in app.webview_windows().values() {
        let _ = window.set_theme(theme);
    }
}

/// Where the message at `order` in the session `id` from `source` is among
/// those its transcript shows, with `context` or without: how many come
/// before it, so a search hit opens on it (US-15).
#[tauri::command(async)]
pub fn transcript_position(
    library: State<'_, Library>,
    source: Source,
    id: String,
    context: bool,
    order: u64,
) -> CommandResult<u32> {
    library
        .read(|index| index.transcript_position(&source, &id, context, order))?
        .ok_or_else(not_indexed)
}

/// The events the core sends the interface, each named by its tag and
/// carrying its payload. The interface's event names and payload types are
/// generated from this one declaration.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(tag = "event", content = "payload", rename_all = "camelCase")]
pub enum CoreEvent {
    /// A long-running job moved on.
    Progress(Progress),
    /// Indexing moved on: where it stands now, whole.
    IndexStatus(IndexStatus),
    /// A setting changed: every setting as it now stands.
    Settings(Settings),
    /// The main window should show a view, such as settings chosen from
    /// the menu bar menu (D-109).
    Show(View),
    /// The main window should open a hit chosen in the quick-search panel,
    /// on its message (US-19).
    OpenHit(PanelHit),
    /// The update on offer changed: the newer version a check found, or
    /// none, once put off with Later or when a check finds none (D-66).
    UpdateOffer(Option<UpdateOffer>),
}

/// A hit chosen in the quick-search panel, with the session it is listed
/// under.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct PanelHit {
    pub group: SearchGroup,
    pub hit: SearchHit,
}

/// A view of the main window the core can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum View {
    /// The settings screen.
    Settings,
}

/// How far a long-running job has got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Which job, such as `index`.
    pub job: String,
    /// How many steps are done.
    pub done: u64,
    /// How many steps there are, when known.
    pub total: Option<u64>,
}

/// Sends `event` to every window, under its name and with its payload.
pub fn emit<R: Runtime>(app: &AppHandle<R>, event: &CoreEvent) -> tauri::Result<()> {
    let tagged = serde_json::to_value(event)?;
    let name = tagged["event"]
        .as_str()
        .expect("a core event serialises with its name");
    app.emit(name, &tagged["payload"])
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tauri::Manager;
    use tauri::test::MockRuntime;

    use super::*;
    use crate::test_support::{app_with, heard, mock_app};

    /// A mock app with its data folder at `data_dir`, and no library.
    fn app(data_dir: &str) -> tauri::App<MockRuntime> {
        let app = mock_app();
        app.manage(DataDir(PathBuf::from(data_dir)));
        app
    }

    /// A mock app whose library is `index`, with its data folder at
    /// `data_dir`.
    fn app_on(index: Index, data_dir: &str) -> tauri::App<MockRuntime> {
        let app = app_with(index);
        app.manage(DataDir(PathBuf::from(data_dir)));
        app
    }

    #[test]
    fn a_core_event_serialises_tagged_with_its_name_and_payload() {
        let event = CoreEvent::Progress(Progress {
            job: "index".into(),
            done: 1,
            total: None,
        });
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "event": "progress",
                "payload": { "job": "index", "done": 1, "total": null }
            })
        );
    }

    #[test]
    fn app_info_reports_the_version_and_data_folder() {
        let app = app("/tmp/claudex-bridge-test");
        let info = app_info(app.handle().clone(), app.state::<DataDir>()).unwrap();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.data_dir, "/tmp/claudex-bridge-test");
    }

    #[test]
    fn library_problem_reports_why_the_library_is_unavailable() {
        let app = app("/tmp/claudex-bridge-test");
        app.manage(Library::Unavailable("The library is newer.".into()));
        assert_eq!(
            library_problem(app.state::<Library>()).as_deref(),
            Some("The library is newer.")
        );
    }

    #[test]
    fn the_library_page_command_serves_the_index_in_pages() {
        let (_corpus, _data, index) = crate::test_support::indexed_corpus();
        let app = app_on(index, "/tmp/claudex-bridge-test");
        let page = session_page(
            app.state::<Library>(),
            SessionFilter::Mine,
            None,
            2,
            5,
            None,
        )
        .unwrap();
        assert_eq!((page.rows.len(), page.total), (5, 13));
        let json = serde_json::to_value(&page.rows[0]).unwrap();
        for field in [
            "source",
            "id",
            "kind",
            "title",
            "folder",
            "projectId",
            "project",
            "branch",
            "lastActive",
            "subagents",
        ] {
            assert!(json.get(field).is_some(), "a row carries {field}");
        }
        let capped = session_page(
            app.state::<Library>(),
            SessionFilter::Everything,
            None,
            0,
            u32::MAX,
            None,
        );
        assert_eq!(capped.unwrap().rows.len(), 17);
    }

    #[test]
    fn the_projects_command_counts_each_project_under_the_filter() {
        let (_corpus, _data, index) = crate::test_support::indexed_corpus();
        let app = app_on(index, "/tmp/claudex-bridge-test");
        let mine = projects(app.state::<Library>(), SessionFilter::Mine).unwrap();
        let everything = projects(app.state::<Library>(), SessionFilter::Everything).unwrap();
        assert_eq!((mine.all, everything.all), (13, 17));
        let quartz = |list: &ProjectList| {
            list.projects
                .iter()
                .find(|project| project.name == "quartz-app")
                .unwrap()
                .clone()
        };
        let (mine_quartz, all_quartz) = (quartz(&mine), quartz(&everything));
        assert_eq!((mine_quartz.sessions, all_quartz.sessions), (6, 8));
        let narrowed = session_page(
            app.state::<Library>(),
            SessionFilter::Everything,
            Some(all_quartz.id),
            0,
            100,
            None,
        )
        .unwrap();
        assert_eq!(narrowed.total, 8);
        assert!(
            narrowed
                .rows
                .iter()
                .all(|row| row.project.as_deref() == Some("quartz-app"))
        );
    }

    #[test]
    fn the_transcript_commands_serve_a_session_header_and_pages() {
        let (_corpus, _data, index) = crate::test_support::indexed_corpus();
        let app = app_on(index, "/tmp/claudex-bridge-test");
        let source = || Source::from("claudeCode".to_owned());
        let id = || "c1a0de00-0000-4000-8000-000000000001".to_owned();
        let detail = session_detail(app.state::<Library>(), source(), id()).unwrap();
        assert_eq!(detail.title.as_deref(), Some("Fix search ranking"));
        let page = transcript_page(app.state::<Library>(), source(), id(), false, 0, 5).unwrap();
        assert_eq!((page.rows.len(), page.total), (5, 14));
        let missing = transcript_page(app.state::<Library>(), source(), "nope".into(), false, 0, 5);
        assert_eq!(
            missing.unwrap_err().message,
            "This session is not in the library."
        );
    }

    #[test]
    fn the_library_page_command_reports_an_unavailable_library() {
        let app = app("/tmp/claudex-bridge-test");
        app.manage(Library::Unavailable("The library is newer.".into()));
        let error = session_page(
            app.state::<Library>(),
            SessionFilter::Mine,
            None,
            0,
            10,
            None,
        )
        .unwrap_err();
        assert_eq!(error.message, "The library is newer.");
    }

    #[test]
    fn the_settings_commands_read_and_write_settings_and_announce_the_change() {
        let (_data, index) = crate::test_support::temp_index();
        let app = app_on(index, "/tmp/claudex-bridge-test");
        assert_eq!(settings(app.state::<Library>()).unwrap().theme, Theme::Dark);
        let received = heard(&app, "settings");
        let changes = serde_json::json!({ "theme": "light" });
        let changed = update_settings(
            app.handle().clone(),
            app.state::<Library>(),
            changes.as_object().unwrap().clone(),
        )
        .unwrap();
        assert_eq!(changed.theme, Theme::Light);
        assert_eq!(settings(app.state::<Library>()).unwrap(), changed);
        assert_eq!(
            received.recv().unwrap(),
            serde_json::json!({
                "theme": "light",
                "archiveEnabled": true,
                "indexingPaused": false,
                "extraFolders": [],
                "launchAtLogin": false,
                "quickSearchHotkey": "Alt+Shift+Space",
                "terminal": "terminal",
                "updateCheck": true,
                "firstRunDone": false
            })
        );

        let refused = update_settings(
            app.handle().clone(),
            app.state::<Library>(),
            serde_json::json!({ "theme": 3 })
                .as_object()
                .unwrap()
                .clone(),
        );
        assert!(refused.is_err());
    }

    #[test]
    fn a_hotkey_that_is_not_one_leaves_the_setting_as_it_was() {
        let (_data, index) = crate::test_support::temp_index();
        let app = app_on(index, "/tmp/claudex-bridge-test");
        let change = |value: serde_json::Value| {
            update_settings(
                app.handle().clone(),
                app.state::<Library>(),
                serde_json::json!({ "quickSearchHotkey": value })
                    .as_object()
                    .unwrap()
                    .clone(),
            )
        };
        let refused = change(serde_json::json!("KeyK")).unwrap_err();
        assert!(
            refused.message.contains("needs Command, Control or Option"),
            "{}",
            refused.message
        );
        assert_eq!(
            settings(app.state::<Library>())
                .unwrap()
                .quick_search_hotkey
                .as_deref(),
            Some(crate::panel::DEFAULT_HOTKEY)
        );
        let changed = change(serde_json::json!("Alt+KeyK")).unwrap();
        assert_eq!(changed.quick_search_hotkey.as_deref(), Some("Alt+KeyK"));
        let cleared = change(serde_json::Value::Null).unwrap();
        assert_eq!(
            cleared.quick_search_hotkey, None,
            "the hotkey can be cleared"
        );
    }

    #[test]
    fn a_hotkey_change_that_cannot_be_saved_says_why_and_changes_nothing() {
        let (_data, index) = crate::test_support::temp_index();
        let app = app_on(index, "/tmp/claudex-bridge-test");
        app.manage(crate::panel::Panel::default());
        let changes = serde_json::json!({ "quickSearchHotkey": "Alt+KeyK", "theme": "blue" });
        let refused = update_settings(
            app.handle().clone(),
            app.state::<Library>(),
            changes.as_object().unwrap().clone(),
        )
        .unwrap_err();
        assert!(
            refused.message.contains("is not a value theme can take"),
            "the write's error: {}",
            refused.message
        );
        assert_eq!(
            settings(app.state::<Library>()).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn purging_the_archive_turns_it_off_and_takes_out_the_sessions_only_it_kept() {
        let corpus = crate::test_support::Corpus::new();
        let (data, mut index) = corpus.indexed();
        let gone = corpus
            .codex()
            .join("sessions/2026/11/26/rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl");
        std::fs::remove_file(gone).unwrap();
        crate::test_support::run(&mut index, &corpus.stores());
        let app = app_on(index, data.path().to_str().unwrap());

        let before = storage(app.state::<Library>(), app.state::<DataDir>()).unwrap();
        assert_eq!(before.source_deleted, 1);
        let sources: Vec<&str> = before.archive.iter().map(|size| size.source.id()).collect();
        assert_eq!(sources, ["claudeCode", "codex"]);
        assert!(before.archive.iter().all(|size| size.bytes > 0));
        assert!(before.index > 0);

        let after = purge_archive(
            app.handle().clone(),
            app.state::<Library>(),
            app.state::<DataDir>(),
        )
        .unwrap();
        assert_eq!((after.archive.len(), after.source_deleted), (0, 0));
        assert!(
            !data.path().join(crate::archive::FOLDER).exists(),
            "every copy deleted"
        );
        assert!(!settings(app.state::<Library>()).unwrap().archive_enabled);
        let listed = session_page(
            app.state::<Library>(),
            SessionFilter::Everything,
            None,
            0,
            100,
            None,
        )
        .unwrap();
        assert_eq!(
            listed.total, 16,
            "the session only the archive kept is gone"
        );
    }

    #[test]
    fn adding_and_removing_extra_folders_keeps_the_list_in_settings() {
        let (data, index) = crate::test_support::temp_index();
        let app = app_on(index, data.path().to_str().unwrap());
        app.manage(Indexing::default());
        let flat = tempfile::tempdir().unwrap();
        let rollout = crate::test_support::fixtures()
            .join("codex/sessions/2026/11/26/rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl");
        std::fs::copy(&rollout, flat.path().join(rollout.file_name().unwrap())).unwrap();
        let path = flat.path().to_string_lossy().into_owned();
        let add = |path: &str| {
            add_folder(
                app.handle().clone(),
                app.state::<Library>(),
                app.state::<Indexing>(),
                path.to_owned(),
            )
        };

        let added = add(&path).unwrap();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].sources, [crate::reader::codex::SOURCE]);
        assert!(
            add(&path)
                .unwrap_err()
                .message
                .contains("already in the list")
        );
        assert!(
            add("/no/such/folder")
                .unwrap_err()
                .message
                .contains("no folder")
        );
        let empty = tempfile::tempdir().unwrap();
        let reports = add(&empty.path().to_string_lossy()).unwrap();
        assert!(reports[1].sources.is_empty(), "added, and reported empty");
        assert_eq!(
            settings(app.state::<Library>())
                .unwrap()
                .extra_folders
                .len(),
            2
        );

        let left = remove_folder(
            app.handle().clone(),
            app.state::<Library>(),
            app.state::<Indexing>(),
            path,
        )
        .unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(extra_folders(app.state::<Library>()).unwrap(), left);
    }

    #[test]
    fn the_remove_commands_delete_a_sessions_copies_and_restore_lists_it_no_more() {
        let corpus = crate::test_support::Corpus::new();
        let (data, index) = corpus.indexed();
        let app = app_on(index, data.path().to_str().unwrap());
        app.manage(Indexing::default());
        let source = || Source::from("claudeCode".to_owned());
        let id = || "c1a0de00-0000-4000-8000-000000000001".to_owned();
        let archive = Archive::in_data_dir(data.path());
        assert!(archive.has(&source(), &id()));

        remove_session(
            app.handle().clone(),
            app.state::<Library>(),
            app.state::<DataDir>(),
            app.state::<Indexing>(),
            source(),
            id(),
        )
        .unwrap();
        assert!(!archive.has(&source(), &id()));
        assert!(
            !archive.has(&source(), "ac0ffee0000000001"),
            "its subagents' too"
        );
        let removed = removed_sessions(app.state::<Library>()).unwrap();
        assert_eq!(removed[0].id, id());
        let again = remove_session(
            app.handle().clone(),
            app.state::<Library>(),
            app.state::<DataDir>(),
            app.state::<Indexing>(),
            source(),
            id(),
        );
        assert_eq!(
            again.unwrap_err().message,
            "This session is not in the library."
        );

        restore_session(
            app.state::<Library>(),
            app.state::<Indexing>(),
            source(),
            id(),
        )
        .unwrap();
        assert!(removed_sessions(app.state::<Library>()).unwrap().is_empty());
        assert!(
            restore_session(
                app.state::<Library>(),
                app.state::<Indexing>(),
                source(),
                id()
            )
            .is_err()
        );
    }

    #[test]
    fn the_search_command_answers_on_a_connection_of_its_own() {
        let (_corpus, data, index) = crate::test_support::indexed_corpus();
        let app = app_on(index, data.path().to_str().unwrap());
        app.manage(Searching::default());
        let ask = |text: &str| {
            search(
                app.state::<Searching>(),
                app.state::<Library>(),
                app.state::<DataDir>(),
                SearchQuery {
                    text: text.into(),
                    filter: SessionFilter::Everything,
                    order: crate::db::SearchOrder::Relevance,
                    chips: ChipFilters::default(),
                    include_tools: false,
                },
            )
        };
        let found = ask("cobalt heron").unwrap().unwrap();
        assert!(found.groups.len() >= 2);
        assert!(ask("zzyzx nothing").unwrap().unwrap().groups.is_empty());
        let json = serde_json::to_value(&found.groups[0]).unwrap();
        for field in ["session", "hits", "hitCount"] {
            assert!(json.get(field).is_some(), "a group carries {field}");
        }
    }

    #[test]
    fn a_command_error_serialises_with_its_message() {
        assert_eq!(
            serde_json::to_value(CommandError::new("No such session.")).unwrap(),
            serde_json::json!({ "message": "No such session." })
        );
    }

    #[test]
    fn progress_is_emitted_under_its_name() {
        let app = app("/tmp/claudex-bridge-test");
        let received = heard(&app, "progress");
        let progress = Progress {
            job: "index".into(),
            done: 3,
            total: Some(10),
        };
        emit(app.handle(), &CoreEvent::Progress(progress)).unwrap();
        assert_eq!(
            received.recv().unwrap(),
            serde_json::json!({ "job": "index", "done": 3, "total": 10 })
        );
    }
}
