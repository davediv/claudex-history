// The find bar's state for one transcript: what is being found, every match
// the core found, and the current one (US-13).

import { useCallback, useEffect, useMemo, useState } from "react";

import { BridgeError, useBackend } from "../bridge";
import type { FindHit } from "../bridge/generated/FindHit";
import type { Source } from "../bridge/generated/Source";
import type { TranscriptView } from "../bridge/generated/TranscriptView";
import type { FindState, Occurrence } from "./find";
import { useLatest } from "../ui/useLatest";

/** How long typing pauses before the transcript is searched. */
const SETTLE_MS = 150;

/**
 * The core's hits for a search, and the running count of matches through
 * each, so a match is found by its number without listing every one.
 */
type Found = {
  key: string;
  hits: FindHit[];
  ends: number[];
  /** Why the search failed, when it did. */
  failed: string | null;
};

/** The `nth` match, from 0, among `found`'s. */
function matchAt({ hits, ends }: Found, nth: number): Occurrence | null {
  let low = 0;
  let high = hits.length - 1;
  if (high < 0 || nth >= ends[high]) return null;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (ends[middle] > nth) high = middle;
    else low = middle + 1;
  }
  const hit = hits[low];
  return {
    index: hit.index,
    order: hit.order,
    part: hit.part,
    nth: nth - (low > 0 ? ends[low - 1] : 0),
  };
}

/**
 * Find within the transcript of the session `id` from `source`, among the
 * messages `view` shows. `onStep` is told each match stepped to, and what
 * is being found (lower case), so the transcript can bring it into view.
 */
export function useFind(
  source: Source,
  id: string,
  view: TranscriptView,
  onStep: (match: Occurrence, needle: string) => void,
) {
  const backend = useBackend();
  const [open, setOpen] = useState(false);
  const [focusRequest, setFocusRequest] = useState(0);
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<Found | null>(null);
  const [current, setCurrent] = useState(0);
  const step = useLatest(onStep);

  // Which search the matches answer: a new query, session or view
  // searches again.
  const key = JSON.stringify([source, id, view, query.toLowerCase()]);
  useEffect(() => {
    if (!open || !query) return;
    let live = true;
    const timer = setTimeout(() => {
      const settle = (hits: FindHit[], failed: string | null = null) => {
        if (!live) return;
        let total = 0;
        const next = {
          key,
          hits,
          ends: hits.map((hit) => (total += hit.count)),
          failed,
        };
        setFound(next);
        setCurrent(0);
        const first = matchAt(next, 0);
        // The term goes with the match: this render's state predates it.
        if (first) step.current(first, query.toLowerCase());
      };
      backend.transcriptFind(source, id, view, query).then(
        (hits) => settle(hits),
        (reason: unknown) =>
          settle([], BridgeError.from("transcriptFind", reason).message),
      );
    }, SETTLE_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [backend, source, id, view, query, open, key, step]);

  const answered = open && query && found?.key === key ? found : null;
  const total = answered ? (answered.ends.at(-1) ?? 0) : null;
  const active = useMemo(
    () => (answered ? matchAt(answered, current) : null),
    [answered, current],
  );
  const needle = answered ? query.toLowerCase() : "";
  /** What the transcript marks: nothing until the matches arrive. */
  const state = useMemo<FindState>(
    () => ({ needle, active }),
    [needle, active],
  );

  return {
    open,
    query,
    setQuery,
    focusRequest,
    /** How many matches there are; null until they arrive. */
    total,
    /** Why the last search failed, when it did. */
    failed: answered?.failed ?? null,
    current,
    state,
    /** Opens the bar, or takes it focus again. */
    show: useCallback(() => {
      setOpen(true);
      setFocusRequest((request) => request + 1);
    }, []),
    close: useCallback(() => setOpen(false), []),
    step: (direction: 1 | -1) => {
      if (!answered || !total) return;
      const next = (current + direction + total) % total;
      setCurrent(next);
      const match = matchAt(answered, next);
      if (match) step.current(match, needle);
    },
  };
}
