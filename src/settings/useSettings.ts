import { createContext, useContext } from "react";

import type { Settings } from "../bridge/generated/Settings";

export type SettingsContextValue = {
  /**
   * Every setting as the core holds it, or null until it has answered (or
   * when it cannot, such as a library that cannot be opened).
   */
  settings: Settings | null;
  /** Sets the settings `changes` names; rejects with the core's reason. */
  update(changes: Partial<Settings>): Promise<void>;
};

export const SettingsContext = createContext<SettingsContextValue | null>(null);

/** The window's settings and the way to change them. */
export function useSettings(): SettingsContextValue {
  const value = useContext(SettingsContext);
  if (!value) throw new Error("useSettings needs a SettingsProvider.");
  return value;
}
