import { createContext, useContext } from "react";

import type { Settings } from "../bridge/generated/Settings";

type SettingsContextValue = {
  /**
   * Every setting as the core holds it, or null until it has answered (or
   * when it cannot, such as a library that cannot be opened).
   */
  settings: Settings | null;
  /** Sets the settings `changes` names; rejects with the core's reason. */
  update(changes: Partial<Settings>): Promise<void>;
};

export const SettingsContext = createContext<SettingsContextValue | null>(null);

/**
 * The settings a switch turns on and off: how each shows until the
 * settings load, and what its error says when a change to it fails.
 */
export const SWITCHED = {
  launchAtLogin: {
    initial: false,
    failed: "Launch at login could not be changed",
  },
  indexingPaused: {
    initial: false,
    failed: "Indexing could not be paused or resumed",
  },
  updateCheck: {
    initial: true,
    failed: "The update check could not be changed",
  },
  archiveEnabled: {
    initial: true,
    failed: "The archive could not be changed",
  },
} as const satisfies Partial<
  Record<keyof Settings, { initial: boolean; failed: string }>
>;

/** The window's settings and the way to change them. */
export function useSettings(): SettingsContextValue {
  const value = useContext(SettingsContext);
  if (!value) throw new Error("useSettings needs a SettingsProvider.");
  return value;
}
