import type { AppInfo } from "./generated/AppInfo";
import type { EventName } from "./generated/EventName";
import type { Progress } from "./generated/Progress";

/** The payload each event the core sends carries, by event name. */
export type EventPayloads = {
  progress: Progress;
};

// Fails to compile when the core's event names and the payloads above differ.
type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : false) : false;
const eventsMatch: Same<keyof EventPayloads, EventName> = true;
void eventsMatch;

/** Stops a subscription. */
export type Unlisten = () => void;

/**
 * Everything the interface can ask of the core. The real backend calls the
 * Rust core through Tauri; the mock serves the same contract in a plain
 * browser. A failing call rejects with a `BridgeError`.
 */
export interface Backend {
  /** The app's version and data folder. */
  appInfo(): Promise<AppInfo>;

  /** Calls `handler` with each `event` the core sends, until unlistened. */
  listen<E extends EventName>(
    event: E,
    handler: (payload: EventPayloads[E]) => void,
  ): Promise<Unlisten>;
}
