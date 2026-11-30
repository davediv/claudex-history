import {
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";

import { BridgeError, useBackend } from "../bridge";
import type { Settings } from "../bridge/generated/Settings";
import { cachedTheme, followTheme } from "./theme";
import { SettingsContext } from "./useSettings";

/**
 * Holds the person's settings for the window, following every change the
 * core announces, from this window or another, and applies the ones the
 * interface acts on, such as the theme.
 */
export function SettingsProvider({ children }: { children: ReactNode }) {
  const backend = useBackend();
  const [settings, setSettings] = useState<Settings | null>(null);

  useEffect(() => {
    let live = true;
    let heard = false;
    let unlisten: (() => void) | undefined;
    // Subscribe before asking, so a change made meanwhile is not missed.
    backend
      .listen("settings", (next) => {
        heard = true;
        if (live) setSettings(next);
      })
      .then((stop) => {
        if (!live) return stop();
        unlisten = stop;
        return backend.settings().then((current) => {
          if (live && !heard) setSettings(current);
        });
      })
      // Without settings the window keeps the theme it last had.
      .catch(() => undefined);
    return () => {
      live = false;
      unlisten?.();
    };
  }, [backend]);

  const theme = settings?.theme ?? cachedTheme();
  useEffect(() => followTheme(theme), [theme]);

  const update = useCallback(
    async (changes: Partial<Settings>) => {
      try {
        setSettings(await backend.updateSettings(changes));
      } catch (reason) {
        throw BridgeError.from("update_settings", reason);
      }
    },
    [backend],
  );

  const value = useMemo(() => ({ settings, update }), [settings, update]);
  return <SettingsContext value={value}>{children}</SettingsContext>;
}
