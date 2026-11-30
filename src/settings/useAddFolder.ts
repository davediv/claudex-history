import { useCallback, useState } from "react";

import { useBackend } from "../bridge";
import type { FolderReport } from "../bridge/generated/FolderReport";

/** Where adding a folder has got. */
export type AddFolder = {
  /** Asks for a folder and adds it; nothing when the picker is cancelled. */
  add(): Promise<void>;
  busy: boolean;
  /** Why the last folder could not be added. */
  problem: string | null;
};

/**
 * Adds a folder the person picks to those read beside the stores (US-22,
 * D-67), telling `onAdded` the folders now listed.
 */
export function useAddFolder(
  onAdded?: (folders: FolderReport[]) => void,
): AddFolder {
  const backend = useBackend();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const add = useCallback(async () => {
    setProblem(null);
    setBusy(true);
    try {
      const path = await backend.pickFolder();
      if (path) {
        // Added whether or not anyone is told: an optional call would skip
        // its argument.
        const folders = await backend.addFolder(path);
        onAdded?.(folders);
      }
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [backend, onAdded]);
  return { add, busy, problem };
}
