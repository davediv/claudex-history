import { useEffect, useRef, useState } from "react";

import { BridgeError, useBackend } from "../bridge";
import type { ChipFilters } from "../bridge/generated/ChipFilters";
import type { SearchOrder } from "../bridge/generated/SearchOrder";
import type { SearchResults } from "../bridge/generated/SearchResults";
import type { SessionFilter } from "../bridge/generated/SessionFilter";

/** Where a search has got. */
export type SearchState =
  | { status: "idle" }
  | {
      status: "searching";
      /** What the last search found, shown until the new one answers. */
      results: SearchResults | null;
    }
  | { status: "done"; results: SearchResults }
  | { status: "failed"; error: BridgeError };

/** The last answer, and the question it answered. */
type Answer =
  | { asked: string; results: SearchResults }
  | { asked: string; error: BridgeError };

/**
 * Searches for `text` as it is typed (US-14): each change asks again, and
 * only the newest question's answer is shown, so a slow answer to an older
 * keystroke never replaces a newer one (NFR-02).
 */
export function useSearch(
  text: string,
  filter: SessionFilter,
  order: SearchOrder,
  chips: ChipFilters,
  includeTools: boolean,
): SearchState {
  const backend = useBackend();
  const [answer, setAnswer] = useState<Answer | null>(null);
  const latest = useRef("");
  const asked = JSON.stringify([text, filter, order, chips, includeTools]);
  const empty = text.trim() === "";

  useEffect(() => {
    if (empty) return;
    latest.current = asked;
    backend.search({ text, filter, order, chips, includeTools }).then(
      (results) => {
        // A newer question was asked, or this one was replaced in the core.
        if (latest.current !== asked || results === null) return;
        setAnswer({ asked, results });
      },
      (reason: unknown) => {
        if (latest.current !== asked) return;
        setAnswer({ asked, error: BridgeError.from("search", reason) });
      },
    );
  }, [backend, asked, empty, text, filter, order, chips, includeTools]);

  if (empty) return { status: "idle" };
  if (answer?.asked === asked) {
    return "results" in answer
      ? { status: "done", results: answer.results }
      : { status: "failed", error: answer.error };
  }
  return {
    status: "searching",
    results: answer && "results" in answer ? answer.results : null,
  };
}
