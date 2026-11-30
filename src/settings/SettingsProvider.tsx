import { type ReactNode, useCallback, useEffect, useMemo } from "react";

import { type Backend, useBackend, useFollowed } from "../bridge";
import type { Settings } from "../bridge/generated/Settings";
import { cachedTheme, followTheme } from "./theme";
import { SettingsContext } from "./useSettings";

const askSettings = (backend: Backend) => backend.settings();

/**
 * Holds the person's settings for the window, following every change the
 * core announces, from this window or another, and applies the ones the
 * interface acts on, such as the theme.
 */
export function SettingsProvider({ children }: { children: ReactNode }) {
  const backend = useBackend();
  // Without settings the window keeps the theme it last had.
  const [settings, setSettings] = useFollowed("settings", askSettings);

  const theme = settings?.theme ?? cachedTheme();
  useEffect(() => followTheme(theme), [theme]);

  // Both backends reject with a BridgeError already.
  const update = useCallback(
    async (changes: Partial<Settings>) =>
      setSettings(await backend.updateSettings(changes)),
    [backend, setSettings],
  );

  const value = useMemo(() => ({ settings, update }), [settings, update]);
  return <SettingsContext value={value}>{children}</SettingsContext>;
}
