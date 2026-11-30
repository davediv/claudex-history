// What a transcript and the subagent transcripts nested in it share: how
// pages are fetched, which chips are open, and which subagents they open.

import { useCallback, useEffect, useMemo, useState } from "react";

import { BridgeError, useBackend } from "../bridge";
import type { Source } from "../bridge/generated/Source";
import type { SubagentSummary } from "../bridge/generated/SubagentSummary";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import type { FetchPage } from "../bridge/pager";
import type { Whole } from "./ToolDetail";

/** Which transcript, with context or without. */
export type TranscriptQuery = { source: Source; id: string; context: boolean };

/** Fetches a page of a transcript, for its pager. */
export const fetchTranscript: FetchPage<TranscriptQuery, TranscriptEntry> = (
  backend,
  { source, id, context },
  offset,
  limit,
) =>
  backend
    .transcriptPage(source, id, context, offset, limit)
    .then(({ offset, entries, total }) => ({ offset, rows: entries, total }));

/**
 * Which chips are open, and the messages fetched whole for "Show all". It
 * lives with the transcript, not its messages, so a chip scrolled off screen
 * and back is as it was.
 */
export function useChips(source: Source, id: string, base?: ChipBase) {
  const backend = useBackend();
  // Every chip is open when `all` is, except the toggled ones; and the other
  // way round. Each Expand all or Collapse all is a new round, which nested
  // transcripts follow.
  const [open, setOpen] = useState<ChipBase & { toggled: ReadonlySet<number> }>(
    () => ({
      all: base?.all ?? false,
      round: base?.round ?? 0,
      toggled: new Set(),
    }),
  );
  if (base && base.round !== open.round) {
    setOpen({ ...base, toggled: new Set() });
  }
  const [whole, setWhole] = useState<ReadonlyMap<number, Whole>>(new Map());

  const toggle = useCallback((order: number) => {
    setOpen(({ toggled, ...rest }) => {
      const next = new Set(toggled);
      if (!next.delete(order)) next.add(order);
      return { ...rest, toggled: next };
    });
  }, []);

  const showAll = useCallback(
    (order: number) => {
      const settle = (state: Whole) =>
        setWhole((current) => new Map(current).set(order, state));
      settle({ status: "loading" });
      backend.transcriptMessage(source, id, order).then(
        (message) => settle({ status: "ready", message }),
        (reason: unknown) =>
          settle({
            status: "failed",
            error: BridgeError.from("transcriptMessage", reason).message,
          }),
      );
    },
    [backend, source, id],
  );

  /** Opens the chip at `order`, if it is closed. */
  const reveal = useCallback((order: number) => {
    setOpen((state) => {
      if (state.all !== state.toggled.has(order)) return state;
      const toggled = new Set(state.toggled);
      if (!toggled.delete(order)) toggled.add(order);
      return { ...state, toggled };
    });
  }, []);

  const all = (value: boolean) =>
    setOpen(({ round }) => ({
      all: value,
      round: round + 1,
      toggled: new Set(),
    }));
  const { all: allNow, round } = open;
  return {
    isOpen: (order: number) => open.all !== open.toggled.has(order),
    allOpen: open.all && open.toggled.size === 0,
    expandAll: () => all(true),
    collapseAll: () => all(false),
    /** What a nested transcript's chips start from and follow. */
    base: useMemo(() => ({ all: allNow, round }), [allNow, round]),
    toggle,
    reveal,
    whole,
    showAll,
  };
}

/**
 * Where a transcript's chips start from: open or closed, and in which round
 * of Expand all or Collapse all, so a nested transcript follows its parent.
 */
export type ChipBase = { all: boolean; round: number };

/** A transcript's chips: which are open, and what "Show all" fetched. */
export type Chips = ReturnType<typeof useChips>;

/**
 * The subagents the session `id` from `source` started, by the id of the
 * call that spawned each; null until they arrive.
 */
export function useSubagents(
  source: Source,
  id: string,
): ReadonlyMap<string, SubagentSummary> | null {
  const backend = useBackend();
  const [found, setFound] = useState<{
    key: string;
    byCall: ReadonlyMap<string, SubagentSummary>;
  } | null>(null);
  useEffect(() => {
    let live = true;
    backend.subagents(source, id).then(
      (subagents) =>
        live &&
        setFound({
          key: `${source}:${id}`,
          byCall: new Map(
            subagents.flatMap((subagent) =>
              subagent.callId ? [[subagent.callId, subagent] as const] : [],
            ),
          ),
        }),
      // Without them a spawning chip opens as a plain tool call.
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [backend, source, id]);
  return found?.key === `${source}:${id}` ? found.byCall : null;
}

/** Where a list's messages come from: those that have arrived, by index. */
export type Rows = { rowAt(index: number): TranscriptEntry | undefined };

/**
 * The order of the first message of the rewound attempt the message at
 * `index` belongs to, as far back as its messages have arrived (D-55).
 */
export function attemptStart(rows: Rows, index: number): number {
  let start = index;
  while (rows.rowAt(start - 1)?.message.abandoned) start -= 1;
  return rows.rowAt(start)!.message.order;
}

/**
 * The key a rewound attempt's open state goes by: apart from its first
 * message's own chip, which goes by that message's order.
 */
export function attemptKey(order: number): number {
  return -1 - order;
}
