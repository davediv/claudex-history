import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { BridgeError, useBackend } from "../bridge";
import type { SessionDetail } from "../bridge/generated/SessionDetail";
import type { Source } from "../bridge/generated/Source";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import { type FetchPage, usePager } from "../bridge/pager";
import { indexRevision, useIndexStatus } from "../shell/useIndexStatus";
import { Button } from "../ui/Button";
import { EmptyState, ProgressIndicator } from "../ui/Feedback";
import { SourceBadge } from "../ui/SourceBadge";
import { MessageView } from "./MessageView";
import type { Whole } from "./ToolDetail";
import "./transcript.css";

/** The messages fetched in one call. */
const PAGE_SIZE = 50;
/** A message's height, in pixels, until it is measured. */
const ESTIMATE = 96;

type TranscriptQuery = { source: Source; id: string };

const fetchTranscript: FetchPage<TranscriptQuery, TranscriptEntry> = (
  backend,
  { source, id },
  offset,
  limit,
) =>
  backend
    .transcriptPage(source, id, offset, limit)
    .then(({ offset, entries, total }) => ({ offset, rows: entries, total }));

type TranscriptProps = {
  source: Source;
  id: string;
  /** When the session was chosen (`performance.now()`), for NFR-03's log. */
  openedAt?: number;
};

/**
 * A session read as a conversation (US-09): a header naming it, then the
 * person's prompts and the agent's replies in recorded order. Only the
 * messages on screen are rendered, and their pages are fetched as they
 * scroll into view (D-79), so a 30 MB session opens at once (NFR-03).
 */
export function Transcript({ source, id, openedAt }: TranscriptProps) {
  const revision = indexRevision(useIndexStatus());
  const query = useMemo(() => ({ source, id }), [source, id]);
  const pager = usePager(fetchTranscript, PAGE_SIZE, query, revision);
  const detail = useSessionDetail(source, id, revision);
  const chips = useChips(source, id);
  const scroller = useRef<HTMLDivElement>(null);
  const total = pager.total ?? 0;

  // TanStack Virtual hands back fresh functions each render, which the
  // compiler cannot memoise; nothing here relies on their identity.
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({
    count: total,
    getScrollElement: () => scroller.current,
    estimateSize: () => ESTIMATE,
    overscan: 4,
  });
  const items = virtualizer.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items.at(-1)?.index ?? 0;
  useEffect(() => pager.show(first, last), [pager, first, last]);

  const shown = pager.rowAt(0) !== undefined;
  useFirstContentLog(shown, openedAt);

  return (
    <div className="transcript">
      <TranscriptHeader
        detail={detail}
        allOpen={chips.allOpen}
        onExpandAll={chips.expandAll}
        onCollapseAll={chips.collapseAll}
      />
      {pager.total === null && !pager.error && (
        <div className="transcript__status">
          <ProgressIndicator label="Loading transcript…" />
        </div>
      )}
      {pager.total === null && pager.error && (
        <EmptyState
          title="The transcript could not be loaded"
          description={pager.error.message}
          action={<Button onClick={() => pager.load(query)}>Try again</Button>}
        />
      )}
      {pager.total === 0 && (
        <EmptyState
          title="Nothing to show"
          description="This session holds no messages from you or the agent."
        />
      )}
      <div
        ref={scroller}
        className="transcript__scroller"
        tabIndex={0}
        aria-label="Messages"
        hidden={!pager.total}
      >
        <div
          className="transcript__rows"
          style={{ height: virtualizer.getTotalSize() }}
        >
          {items.map((item) => {
            const entry = pager.rowAt(item.index);
            const before = pager.rowAt(item.index - 1);
            return (
              <div
                key={item.key}
                ref={virtualizer.measureElement}
                data-index={item.index}
                className="transcript__row"
                style={{ transform: `translateY(${item.start}px)` }}
              >
                {entry ? (
                  <MessageView
                    entry={entry}
                    source={source}
                    leads={before?.message.author !== entry.message.author}
                    open={chips.isOpen(entry.message.order)}
                    onToggle={chips.toggle}
                    whole={chips.whole.get(entry.message.order)}
                    onShowAll={chips.showAll}
                  />
                ) : (
                  <div
                    className="transcript__pending"
                    style={{ height: ESTIMATE }}
                    aria-hidden="true"
                  />
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

type TranscriptHeaderProps = {
  detail: SessionDetail | null;
  /** Whether every chip is open. */
  allOpen: boolean;
  onExpandAll: () => void;
  onCollapseAll: () => void;
};

/**
 * The session's title, source, project, branch and models, and the one
 * switch that opens or closes every chip (D-39).
 */
function TranscriptHeader({
  detail,
  allOpen,
  onExpandAll,
  onCollapseAll,
}: TranscriptHeaderProps) {
  return (
    <header className="transcript__header">
      <h2 className="transcript__title">
        {detail ? (detail.title ?? "Untitled session") : " "}
      </h2>
      {detail && (
        <p className="transcript__meta">
          <SourceBadge source={detail.source} />
          {[detail.project, detail.branch, detail.models.join(", ")]
            .filter(Boolean)
            .map((part) => (
              <span key={part}>{part}</span>
            ))}
        </p>
      )}
      <Button
        className="transcript__expand"
        onClick={allOpen ? onCollapseAll : onExpandAll}
      >
        {allOpen ? "Collapse all" : "Expand all"}
      </Button>
    </header>
  );
}

/**
 * Which chips are open, and the messages fetched whole for "Show all". It
 * lives with the transcript, not its messages, so a chip scrolled off screen
 * and back is as it was.
 */
function useChips(source: Source, id: string) {
  const backend = useBackend();
  // Every chip is open when `all` is, except the toggled ones; and the other
  // way round.
  const [open, setOpen] = useState<{
    all: boolean;
    toggled: ReadonlySet<number>;
  }>({ all: false, toggled: new Set() });
  const [whole, setWhole] = useState<ReadonlyMap<number, Whole>>(new Map());

  const toggle = useCallback((order: number) => {
    setOpen(({ all, toggled }) => {
      const next = new Set(toggled);
      if (!next.delete(order)) next.add(order);
      return { all, toggled: next };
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

  return {
    isOpen: (order: number) => open.all !== open.toggled.has(order),
    allOpen: open.all && open.toggled.size === 0,
    expandAll: () => setOpen({ all: true, toggled: new Set() }),
    collapseAll: () => setOpen({ all: false, toggled: new Set() }),
    toggle,
    whole,
    showAll,
  };
}

/** The header's facts about the session `id` from `source`, once fetched. */
function useSessionDetail(
  source: Source,
  id: string,
  refresh: unknown,
): SessionDetail | null {
  const backend = useBackend();
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  useEffect(() => {
    let live = true;
    backend.sessionDetail(source, id).then(
      (next) => live && setDetail(next),
      // Without it the header stays blank; the messages still show.
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [backend, source, id, refresh]);
  return detail?.source === source && detail.id === id ? detail : null;
}

/**
 * Logs how long the transcript took from being chosen to showing its first
 * content, once (NFR-03: within 500 ms for a 30 MB session).
 */
function useFirstContentLog(shown: boolean, openedAt: number | undefined) {
  const logged = useRef(false);
  useLayoutEffect(() => {
    if (!shown || logged.current || openedAt === undefined) return;
    logged.current = true;
    const ms = Math.round(performance.now() - openedAt);
    console.info(`Claudex History: transcript first content in ${ms} ms`);
  }, [shown, openedAt]);
}
