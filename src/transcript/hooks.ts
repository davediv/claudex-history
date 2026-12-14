// What a transcript and the subagent transcripts nested in it share: how
// pages are fetched, which chips are open, and which subagents they open.

import { useCallback, useMemo, useState } from "react";

import { type Backend, BridgeError, useBackend, useCommand } from "../bridge";
import type { Source } from "../bridge/generated/Source";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import type { TranscriptView } from "../bridge/generated/TranscriptView";
import type { FetchPage } from "../bridge/pager";
import type { Whole } from "./ToolDetail";

/** Which transcript, and which of its messages. */
type TranscriptQuery = { source: Source; id: string; view: TranscriptView };

/** Fetches a page of a transcript, for its pager. */
export const fetchTranscript: FetchPage<TranscriptQuery, TranscriptEntry> = (
  backend,
  { source, id, view },
  offset,
  limit,
) => backend.transcriptPage(source, id, view, offset, limit);

/**
 * Which chips are open: every one when `all` is, except the toggled ones,
 * and the other way round. Each Expand all or Collapse all is a new round,
 * which nested transcripts follow.
 */
type OpenChips = ChipBase & { toggled: ReadonlySet<number> };

function isOpen(chips: OpenChips, order: number): boolean {
  return chips.all !== chips.toggled.has(order);
}

/** `chips` with the chip at `order` the other way. */
function flip(chips: OpenChips, order: number): OpenChips {
  const toggled = new Set(chips.toggled);
  if (!toggled.delete(order)) toggled.add(order);
  return { ...chips, toggled };
}

/**
 * Which chips are open, and the messages fetched whole for "Show all". It
 * lives with the transcript, not its messages, so a chip scrolled off screen
 * and back is as it was.
 */
export function useChips(source: Source, id: string, base?: ChipBase) {
  const backend = useBackend();
  const [open, setOpen] = useState<OpenChips>(() => ({
    all: base?.all ?? false,
    round: base?.round ?? 0,
    toggled: new Set(),
  }));
  if (base && base.round !== open.round) {
    setOpen({ ...base, toggled: new Set() });
  }
  const [whole, setWhole] = useState<ReadonlyMap<number, Whole>>(new Map());

  const toggle = useCallback(
    (order: number) => setOpen((chips) => flip(chips, order)),
    [],
  );

  /** Opens the chip at `order`, if it is closed. */
  const reveal = useCallback(
    (order: number) =>
      setOpen((chips) => (isOpen(chips, order) ? chips : flip(chips, order))),
    [],
  );

  const showAll = useCallback(
    (order: number) => {
      const settle = (state: Whole) =>
        setWhole((current) => new Map(current).set(order, state));
      settle({ status: "loading" });
      backend.transcriptMessage(source, id, order).then(
        (data) => settle({ status: "ready", data }),
        (reason: unknown) =>
          settle({
            status: "failed",
            error: BridgeError.from("transcriptMessage", reason),
          }),
      );
    },
    [backend, source, id],
  );

  const { all, round } = open;
  return {
    isOpen: (order: number) => isOpen(open, order),
    allOpen: open.all && open.toggled.size === 0,
    /** Opens every chip, or closes every one: a new round. */
    setAll: (value: boolean) =>
      setOpen((chips) => ({
        all: value,
        round: chips.round + 1,
        toggled: new Set(),
      })),
    /** What a nested transcript's chips start from and follow. */
    base: useMemo(() => ({ all, round }), [all, round]),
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
 * call that spawned each; null until they arrive. Without them a spawning
 * chip opens as a plain tool call.
 */
export function useSubagents(source: Source, id: string) {
  const fetch = useCallback(
    (backend: Backend) => backend.subagents(source, id),
    [source, id],
  );
  const subagents = useCommand(fetch);
  return useMemo(
    () =>
      subagents.status === "ready"
        ? new Map(
            subagents.data.flatMap((subagent) =>
              subagent.callId ? [[subagent.callId, subagent] as const] : [],
            ),
          )
        : null,
    [subagents],
  );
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
