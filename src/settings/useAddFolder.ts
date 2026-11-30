import { useCallback } from "react";

import { useBackend } from "../bridge";
import type { FolderReport } from "../bridge/generated/FolderReport";
import { useAction } from "../ui/useAction";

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
  const { busy, problem, run } = useAction();
  const add = useCallback(
    () =>
      run(
        backend
          .pickFolder()
          .then((path) => (path ? backend.addFolder(path) : null)),
        (folders) => {
          if (folders) onAdded?.(folders);
        },
      ),
    [backend, onAdded, run],
  );
  return { add, busy, problem };
}
