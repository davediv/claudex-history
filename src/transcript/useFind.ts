// The find bar's state for one transcript: what is being found, every match
// the core found, and the current one (US-13).

import { useCallback, useEffect, useRef, useState } from "react";

import { useBackend } from "../bridge";
import type { Source } from "../bridge/generated/Source";
import type { FindState, Occurrence } from "./find";

/** How long typing pauses before the transcript is searched. */
const SETTLE_MS = 150;

/**
 * Find within the transcript of the session `id` from `source`, shown with
 * `context` or without. `onStep` is told each match stepped to, so the
 * transcript can bring it into view.
 */
export function useFind(
  source: Source,
  id: string,
  context: boolean,
  onStep: (match: Occurrence) => void,
) {
  const backend = useBackend();
  const [open, setOpen] = useState(false);
  const [focusRequest, setFocusRequest] = useState(0);
  const [query, setQuery] = useState("");
  const [found, setFound] = useState<{
    key: string;
    matches: Occurrence[];
  } | null>(null);
  const [current, setCurrent] = useState(0);
  const step = useRef(onStep);
  useEffect(() => {
    step.current = onStep;
  });

  // Which search the matches answer: a new query, session or context
  // switch searches again.
  const key = JSON.stringify([source, id, context, query.toLowerCase()]);
  useEffect(() => {
    if (!open || !query) return;
    let live = true;
    const timer = setTimeout(() => {
      backend.transcriptFind(source, id, context, query).then(
        (hits) => {
          if (!live) return;
          const matches = hits.flatMap((hit) =>
            Array.from({ length: hit.count }, (_, nth) => ({
              index: hit.index,
              order: hit.order,
              part: hit.part,
              nth,
            })),
          );
          setFound({ key, matches });
          setCurrent(0);
          if (matches[0]) step.current(matches[0]);
        },
        () => live && setFound({ key, matches: [] }),
      );
    }, SETTLE_MS);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [backend, source, id, context, query, open, key]);

  const matches = open && query && found?.key === key ? found.matches : null;
  const active = matches?.[current] ?? null;

  return {
    open,
    query,
    setQuery,
    focusRequest,
    matches,
    current,
    /** What the transcript marks: nothing until the matches arrive. */
    state: {
      needle: matches ? query.toLowerCase() : "",
      active,
    } satisfies FindState,
    /** Opens the bar, or takes it focus again. */
    show: useCallback(() => {
      setOpen(true);
      setFocusRequest((request) => request + 1);
    }, []),
    close: () => setOpen(false),
    step: (direction: 1 | -1) => {
      if (!matches?.length) return;
      const next = (current + direction + matches.length) % matches.length;
      setCurrent(next);
      step.current(matches[next]);
    },
  };
}
