// What a transcript opens showing: whether the person last asked for their
// prompts alone, remembered from one session to the next and between
// launches, as the pane layout is.

const STORAGE_KEY = "claudex.promptsOnly";

/** Whether the person last chose to see only their prompts; not at first. */
export function loadPromptsOnly(storage: Storage = localStorage): boolean {
  try {
    return storage.getItem(STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

export function savePromptsOnly(
  promptsOnly: boolean,
  storage: Storage = localStorage,
): void {
  try {
    storage.setItem(STORAGE_KEY, String(promptsOnly));
  } catch {
    // Storage full or unavailable: the choice just isn't remembered.
  }
}
