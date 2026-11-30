import type { AppInfo } from "./generated/AppInfo";
import type { CoreEvent } from "./generated/CoreEvent";
import type { IndexStatus } from "./generated/IndexStatus";
import type { ProjectList } from "./generated/ProjectList";
import type { SessionFilter } from "./generated/SessionFilter";
import type { SessionPage } from "./generated/SessionPage";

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
   * id) or in every project when null, newest first, from `offset` on, and
   * how many it lists in all. The core serves at most `MAX_PAGE` rows a call.
   */
  sessionPage(
    filter: SessionFilter,
    project: number | null,
    offset: number,
    limit: number,
  ): Promise<SessionPage>;

  /**
   * The sidebar's projects, most recently active first, each with how many
   * sessions `filter` lists in it, and how many it lists in all.
   */
  projects(filter: SessionFilter): Promise<ProjectList>;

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
};

/** The most rows one page of a list holds, as the core caps it. */
export const MAX_PAGE = 500;
