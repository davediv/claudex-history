import type { AppInfo } from "./generated/AppInfo";
import type { ChipFilters } from "./generated/ChipFilters";
import type { ExcludedProject } from "./generated/ExcludedProject";
import type { ExportOptions } from "./generated/ExportOptions";
import type { PanelHit } from "./generated/PanelHit";
import type { FindHit } from "./generated/FindHit";
import type { FindPart } from "./generated/FindPart";
import type { FolderReport } from "./generated/FolderReport";
import type { CoreEvent } from "./generated/CoreEvent";
import type { IndexStatus } from "./generated/IndexStatus";
import type { Message } from "./generated/Message";
import type { ProjectList } from "./generated/ProjectList";
import type { RemovedSession } from "./generated/RemovedSession";
import type { SearchQuery } from "./generated/SearchQuery";
import type { SearchResults } from "./generated/SearchResults";
import type { Activity } from "./generated/Activity";
import type { DayRange } from "./generated/DayRange";
import type { MarkCounts } from "./generated/MarkCounts";
import type { ProjectTimeline } from "./generated/ProjectTimeline";
import type { SessionDetail } from "./generated/SessionDetail";
import type { SessionMarks } from "./generated/SessionMarks";
import type { SessionFilter } from "./generated/SessionFilter";
import type { SessionPage } from "./generated/SessionPage";
import type { Retention } from "./generated/Retention";
import type { Settings } from "./generated/Settings";
import type { Storage } from "./generated/Storage";
import type { TerminalChoice } from "./generated/TerminalChoice";
import type { Source } from "./generated/Source";
import type { SubagentSummary } from "./generated/SubagentSummary";
import type { SuggestKind } from "./generated/SuggestKind";
import type { TranscriptPage } from "./generated/TranscriptPage";
import type { TranscriptView } from "./generated/TranscriptView";
import type { UsageQuery } from "./generated/UsageQuery";
import type { UsageStats } from "./generated/UsageStats";
import type { UpdateOffer } from "./generated/UpdateOffer";

/** The name of each event the core sends. */
export type EventName = CoreEvent["event"];

/** The payload each event carries, by event name, as the core declares it. */
export type EventPayloads = {
  [E in CoreEvent as E["event"]]: E["payload"];
};

/** Stops a subscription. */
export type Unlisten = () => void;

/**
 * Everything the interface can ask of the core. The real backend calls the
 * Rust core through Tauri; the mock serves the same contract in a plain
 * browser. A failing call rejects with a `BridgeError` naming the core's
 * command.
 */
export interface Backend {
  /** The app's version and data folder. */
  appInfo(): Promise<AppInfo>;

  /** Why the library could not be opened, or null when it is open. */
  libraryProblem(): Promise<string | null>;

  /**
   * Where indexing stands: the stores found, how far the current run has got,
   * and what the last run did. The `indexStatus` event carries the same.
   */
  indexStatus(): Promise<IndexStatus>;

  /**
   * Up to `limit` of the sessions `filter` lists, in `project` (a project's
   * id) or in every project when null, narrowed by `chips` when given,
   * newest first, from `offset` on, and how many it lists in all. The core
   * caps the rows a call serves.
   */
  sessionPage(
    filter: SessionFilter,
    project: number | null,
    offset: number,
    limit: number,
    chips?: ChipFilters,
  ): Promise<SessionPage>;

  /**
   * Up to eight values the index holds for a chip (`project`, `branch` or
   * `model`) that start with `prefix`, to suggest while it is typed.
   */
  chipValues(kind: SuggestKind, prefix: string): Promise<string[]>;

  /**
   * Says the quick-search panel is on screen, drawn, so the core logs how
   * long it took after the hotkey (NFR-04).
   */
  panelShown(): Promise<void>;

  /**
   * Puts the quick-search panel away, the focus back where it was, as the
   * registry's `panelHide` shortcut does.
   */
  hidePanel(): Promise<void>;

  /**
   * Puts the quick-search panel away and opens the main window on `hit`,
   * highlighted (US-19).
   */
  openHit(hit: PanelHit): Promise<void>;

  /**
   * The sidebar's projects, most recently active first, each with how many
   * sessions `filter` lists in it, and how many it lists in all.
   */
  projects(filter: SessionFilter): Promise<ProjectList>;

  /** The session `id` from `source` as its transcript's header names it. */
  sessionDetail(source: Source, id: string): Promise<SessionDetail>;

  /**
   * Up to `limit` of the messages the transcript of the session `id` from
   * `source` shows in `view`, in recorded order, from `offset` on, and how
   * many it shows in all: the person's and the agent's messages and the
   * markers between them, those and the context, or only the prompts the
   * person typed. Tool output arrives cut to the core's size cap.
   */
  transcriptPage(
    source: Source,
    id: string,
    view: TranscriptView,
    offset: number,
    limit: number,
  ): Promise<TranscriptPage>;

  /**
   * The records of the session `id` from `source` that its reader could not
   * read, exactly as recorded, for "View raw".
   */
  unrecognisedRecords(source: Source, id: string): Promise<Message[]>;

  /**
   * Every place `query` occurs, ignoring case, in the transcript of the
   * session `id` from `source` as `view` shows it: each part of a message it
   * occurs in, collapsed or off screen, and how often.
   */
  transcriptFind(
    source: Source,
    id: string,
    view: TranscriptView,
    query: string,
  ): Promise<FindHit[]>;

  /**
   * Where the message at `order` in the session `id` from `source` is among
   * those its transcript shows in `view`: how many come before it.
   */
  transcriptPosition(
    source: Source,
    id: string,
    view: TranscriptView,
    order: number,
  ): Promise<number>;

  /**
   * The subagents the session `id` from `source` started, each tied to the
   * call that spawned it when found, with its message count.
   */
  subagents(source: Source, id: string): Promise<SubagentSummary[]>;

  /**
   * The message at `order` in the session `id` from `source`, whole: its
   * tool output uncut, for "Show all".
   */
  transcriptMessage(
    source: Source,
    id: string,
    order: number,
  ): Promise<Message>;

  /**
   * The message at `order` in the session `id` from `source` as Markdown,
   * for its copy action: what was said as written, or a tool call with its
   * input and output, and context labelled as what it is.
   */
  messageMarkdown(source: Source, id: string, order: number): Promise<string>;

  /**
   * What the quick-search panel copies from the message at `order` in the
   * session `id` from `source`: the text of the part `part` its hit is in,
   * with likely secrets masked; the message it came from is unchanged.
   */
  panelCopy(
    source: Source,
    id: string,
    order: number,
    part: FindPart,
  ): Promise<string>;

  /**
   * Tokens and their estimated cost over `query`'s period by day, week or
   * month, split by source and model, with each project's. Every session
   * counts, whatever the list filter.
   */
  usageStats(query: UsageQuery): Promise<UsageStats>;

  /**
   * When the person worked over the period `range`: sessions and prompts
   * per local day, and the hours and weekdays the prompts fall on.
   */
  activity(range: DayRange): Promise<Activity>;

  /**
   * The project at `project` as its timeline's header shows it: its counts
   * under `filter`, the branches its sessions started on, and what every one
   * of its sessions cost, whatever the filter.
   */
  projectTimeline(
    filter: SessionFilter,
    project: number,
  ): Promise<ProjectTimeline>;

  /**
   * Stars the session `id` from `source`, or takes its star away. Like
   * `addTag` and `removeTag`, it rejects for a session not in the library,
   * and once it is made, `indexStatus` brings a new `marks`.
   */
  setStarred(
    source: Source,
    id: string,
    starred: boolean,
  ): Promise<SessionMarks>;

  /**
   * Gives the session `id` from `source` the free-form tag `tag`, unless it
   * holds it already, case aside; rejects with why a tag cannot be one.
   */
  addTag(source: Source, id: string, tag: string): Promise<SessionMarks>;

  /** Takes the tag `tag`, case aside, off the session `id` from `source`. */
  removeTag(source: Source, id: string, tag: string): Promise<SessionMarks>;

  /**
   * How many sessions the filter lists are starred, and each tag they hold
   * with how many hold it, for the sidebar.
   */
  markCounts(filter: SessionFilter): Promise<MarkCounts>;

  /**
   * Every terminal Resume can open, each with its name and whether it is
   * installed on this Mac: Terminal, always installed, then iTerm2,
   * Ghostty and Warp.
   */
  terminals(): Promise<TerminalChoice[]>;

  /**
   * Resumes the session `id` from `source` in the terminal chosen in
   * settings, opened in its folder; rejects with the reason when it cannot,
   * such as its source file being gone or macOS refusing the automation.
   */
  resumeSession(source: Source, id: string): Promise<void>;

  /** The one command that resumes the session `id` from any folder. */
  resumeCommand(source: Source, id: string): Promise<string>;

  /**
   * Opens the session `id` from `source` in its vendor's desktop app, by
   * the vendor's own route, and resolves to the sentence that says it asked;
   * rejects naming what is missing or what failed.
   */
  openInDesktop(source: Source, id: string): Promise<string>;

  /**
   * The session `id` from `source` as Markdown, for Export's Copy: a header
   * with its title, source, project, branch, dates and models, then each
   * message under its author, with the tool calls and thinking `options`
   * asks for, and its likely secrets masked unless it asks otherwise.
   * Markdown is the only format.
   */
  sessionMarkdown(
    source: Source,
    id: string,
    options: ExportOptions,
  ): Promise<string>;

  /**
   * Saves the session `id` from `source` as Markdown, as `options` asks, to
   * a file the person picks in the system's save panel, which proposes a
   * name from its title and date. Resolves to where it saved, or null when
   * they cancel; rejects with the reason when the file cannot be written.
   */
  saveSessionMarkdown(
    source: Source,
    id: string,
    options: ExportOptions,
  ): Promise<string | null>;

  /**
   * Rebuilds the index: every session is read again from its store or, once
   * its source is deleted, its archive copy, while the library stays usable.
   * The person's own data is kept. Progress shows in `indexStatus`.
   */
  rebuildIndex(): Promise<void>;

  /**
   * The space the archive, by source, and the index take, and how many
   * sessions only the archive keeps: those whose source was deleted.
   */
  storage(): Promise<Storage>;

  /**
   * Diagnostics for a bug report, as text to paste (US-44, D-96): the app's,
   * macOS's and the sources' CLI versions, the machine's architecture, the
   * stores and sessions by source and kind, the records not recognised by
   * CLI version, and the space the index and the archive take. It holds no
   * message, title, project name or folder path.
   */
  diagnostics(): Promise<string>;

  /**
   * Purges the archive: turns it off, takes the sessions only it kept out of
   * the library, deletes every copy, and returns the space taken after.
   */
  purgeArchive(): Promise<Storage>;

  /**
   * How long Claude Code keeps sessions, read from its settings file, which
   * the app never writes.
   */
  vendorRetention(): Promise<Retention>;

  /** Asks for a folder with the system's picker; null when cancelled. */
  pickFolder(): Promise<string | null>;

  /** The folders the person added beside the stores, with what each holds. */
  extraFolders(): Promise<FolderReport[]>;

  /**
   * Adds the folder at `path` to those read and watched beside the stores,
   * and returns every folder added. A missing folder, one already listed, or
   * a store already read is refused.
   */
  addFolder(path: string): Promise<FolderReport[]>;

  /**
   * Takes the folder at `path` out of those read; its sessions are kept,
   * marked source deleted, while the archive is on. Returns those left.
   */
  removeFolder(path: string): Promise<FolderReport[]>;

  /**
   * Takes the session `id` from `source` out of the app with its subagents:
   * index entries and archive copies go, the vendor's file stays, and it is
   * not indexed again until restored.
   */
  removeSession(source: Source, id: string): Promise<void>;

  /** The sessions removed, most recently first, and whether each can be restored. */
  removedSessions(): Promise<RemovedSession[]>;

  /** Indexes a removed session again from its source file. */
  restoreSession(source: Source, id: string): Promise<void>;

  /**
   * How many sessions the project `project` holds, subagents included: the
   * copies excluding it deletes.
   */
  projectSessionCount(project: number): Promise<number>;

  /**
   * Keeps the project `project` out of the app: the app's copies of its
   * sessions are deleted, and no session from its repository is indexed or
   * archived again until it is included.
   */
  excludeProject(project: number): Promise<void>;

  /** The projects excluded, most recently first. */
  excludedProjects(): Promise<ExcludedProject[]>;

  /** Includes the excluded project rooted at `root` again. */
  includeProject(root: string): Promise<void>;

  /**
   * The messages `query` matches across both sources and every project,
   * grouped by the session the library lists and ranked; null when a newer
   * search replaced it before it finished.
   */
  search(query: SearchQuery): Promise<SearchResults | null>;

  /** Every setting, each at its stored value or its default. */
  settings(): Promise<Settings>;

  /**
   * Sets each setting `changes` names, all or none, and returns every setting
   * as it now stands. Every window hears the change in the `settings` event.
   */
  updateSettings(changes: Partial<Settings>): Promise<Settings>;

  /**
   * Why the quick-search hotkey the settings hold is not registered: it could
   * not be as the app started, and no other has been since. Null when it is,
   * or when there is none.
   */
  hotkeyProblem(): Promise<string | null>;

  /**
   * The update on offer: the newer version the last check found, with its
   * notes, unless it was put off with Later; null when there is none. The
   * `updateOffer` event carries the same as it changes.
   */
  updateOffer(): Promise<UpdateOffer | null>;

  /**
   * Checks the release feed now, whether or not the scheduled check is on,
   * and resolves to the newer version it lists, or null when this one is the
   * newest; a newer one is offered in every window again. Rejects saying why
   * when the feed cannot be read.
   */
  checkForUpdate(): Promise<UpdateOffer | null>;

  /** Puts the update on offer off until the next check (Later). */
  dismissUpdate(): Promise<void>;

  /**
   * Downloads the update on offer, verifies its signature against the app's
   * updater key, installs it and relaunches the app. Rejects saying why it
   * did not, such as a download whose signature does not verify, which is
   * refused. The download's progress comes in the `progress` event, as the
   * `update` job.
   */
  installUpdate(): Promise<void>;

  /**
   * Opens `url` in the default browser. Only ever called when the person
   * clicks a link: nothing in a transcript is fetched on its own (NFR-07).
   */
  openUrl(url: string): Promise<void>;

  /** Calls `handler` with each `event` the core sends, until unlistened. */
  listen<E extends EventName>(
    event: E,
    handler: (payload: EventPayloads[E]) => void,
  ): Promise<Unlisten>;
}

/** A call the interface can make. */
export type Command = Exclude<keyof Backend, "listen">;

/** The core's name for each call, as both backends report it. */
export const COMMANDS: Record<Command, string> = {
  appInfo: "app_info",
  libraryProblem: "library_problem",
  indexStatus: "index_status",
  sessionPage: "session_page",
  projects: "projects",
  sessionDetail: "session_detail",
  transcriptPage: "transcript_page",
  transcriptMessage: "transcript_message",
  unrecognisedRecords: "unrecognised_records",
  subagents: "subagents",
  transcriptFind: "transcript_find",
  messageMarkdown: "message_markdown",
  panelCopy: "panel_copy",
  projectTimeline: "project_timeline",
  usageStats: "usage_stats",
  activity: "activity",
  setStarred: "set_starred",
  addTag: "add_tag",
  removeTag: "remove_tag",
  markCounts: "mark_counts",
  terminals: "terminals",
  resumeSession: "resume_session",
  resumeCommand: "resume_command",
  openInDesktop: "open_in_desktop",
  sessionMarkdown: "session_markdown",
  saveSessionMarkdown: "save_session_markdown",
  rebuildIndex: "rebuild_index",
  storage: "storage",
  diagnostics: "diagnostics",
  purgeArchive: "purge_archive",
  vendorRetention: "vendor_retention",
  pickFolder: "pick_folder",
  extraFolders: "extra_folders",
  addFolder: "add_folder",
  removeFolder: "remove_folder",
  removeSession: "remove_session",
  removedSessions: "removed_sessions",
  restoreSession: "restore_session",
  projectSessionCount: "project_session_count",
  excludeProject: "exclude_project",
  excludedProjects: "excluded_projects",
  includeProject: "include_project",
  search: "search",
  transcriptPosition: "transcript_position",
  chipValues: "chip_values",
  panelShown: "panel_shown",
  hidePanel: "hide_panel",
  openHit: "open_hit",
  settings: "settings",
  updateSettings: "update_settings",
  hotkeyProblem: "hotkey_problem",
  updateOffer: "update_offer",
  checkForUpdate: "check_for_update",
  dismissUpdate: "dismiss_update",
  installUpdate: "install_update",
  openUrl: "plugin:opener|open_url",
};
