import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { BridgeError, useBackend } from "../bridge";
import type { Message } from "../bridge/generated/Message";
import type { SessionDetail } from "../bridge/generated/SessionDetail";
import type { Source } from "../bridge/generated/Source";
import { usePager } from "../bridge/pager";
import { indexRevision, useIndexStatus } from "../shell/useIndexStatus";
import { Button } from "../ui/Button";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { SourceBadge } from "../ui/SourceBadge";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import { Entry } from "./Entry";
import { BEHIND_CHIP, FindContext, type Occurrence, occurrences } from "./find";
import { FindBar } from "./FindBar";
import {
  attemptKey,
  attemptStart,
  fetchTranscript,
  useChips,
  useSubagents,
} from "./hooks";
import { useFind } from "./useFind";
import { recordLabel } from "./tools";
import "./transcript.css";

/** The messages fetched in one call. */
const PAGE_SIZE = 50;
/** A message's height, in pixels, until it is measured. */
const ESTIMATE = 96;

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
  // Injected text stays hidden until asked for (D-77).
  const [context, setContext] = useState(false);
  const query = useMemo(() => ({ source, id, context }), [source, id, context]);
  const pager = usePager(fetchTranscript, PAGE_SIZE, query, revision);
  const detail = useSessionDetail(source, id, revision);
  const chips = useChips(source, id);
  const subagents = useSubagents(source, id);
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

  /**
   * Brings the match stepped to into view: its message scrolled to, the
   * chip, rewound attempt or cut output it is behind opened (US-13).
   */
  function bringIntoView(match: Occurrence) {
    virtualizer.scrollToIndex(match.index, { align: "center" });
    void pager.row(match.index).then((entry) => {
      if (!entry) return;
      if (BEHIND_CHIP.has(match.part)) chips.reveal(match.order);
      if (entry.message.abandoned) {
        chips.reveal(attemptKey(attemptStart(pager, match.index)));
      }
      if (
        match.part === "output" &&
        entry.outputChars !== null &&
        !chips.whole.has(match.order) &&
        match.nth >= occurrences(outputText(entry), find.state.needle)
      ) {
        chips.showAll(match.order);
      }
    });
  }
  const find = useFind(source, id, context, bringIntoView);
  const { show: showFind } = find;

  // Cmd+F finds in the open transcript.
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.metaKey && !event.altKey && event.key.toLowerCase() === "f") {
        event.preventDefault();
        showFind();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [showFind]);

  // Once the current match is on the page, it is scrolled to its middle.
  const scrolledTo = useRef<Occurrence | null>(null);
  useLayoutEffect(() => {
    const active = find.state.active;
    if (!active || scrolledTo.current === active) return;
    const mark = scroller.current?.querySelector("[data-find-active]");
    if (mark) {
      mark.scrollIntoView?.({ block: "center" });
      scrolledTo.current = active;
    }
  });

  return (
    <div className="transcript">
      <TranscriptHeader
        detail={detail}
        context={context}
        onContextChange={setContext}
        allOpen={chips.allOpen}
        onExpandAll={chips.expandAll}
        onCollapseAll={chips.collapseAll}
      />
      {find.open && (
        <FindBar
          query={find.query}
          onQueryChange={find.setQuery}
          current={find.current}
          total={find.matches?.length ?? null}
          onStep={find.step}
          onClose={() => {
            find.close();
            scroller.current?.focus();
          }}
          focusRequest={find.focusRequest}
        />
      )}
      {detail && detail.unrecognised + detail.malformed > 0 && (
        <UnreadNotice detail={detail} />
      )}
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
        <FindContext value={find.state}>
          <div
            className="transcript__rows"
            style={{ height: virtualizer.getTotalSize() }}
          >
            {items.map((item) => (
              <div
                key={item.key}
                ref={virtualizer.measureElement}
                data-index={item.index}
                className="transcript__row"
                style={{ transform: `translateY(${item.start}px)` }}
              >
                {pager.rowAt(item.index) ? (
                  <Entry
                    rows={pager}
                    index={item.index}
                    source={source}
                    chips={chips}
                    subagents={subagents}
                  />
                ) : (
                  <div
                    className="transcript__pending"
                    style={{ height: ESTIMATE }}
                    aria-hidden="true"
                  />
                )}
              </div>
            ))}
          </div>
        </FindContext>
      </div>
    </div>
  );
}

type TranscriptHeaderProps = {
  detail: SessionDetail | null;
  /** Whether injected context is shown. */
  context: boolean;
  onContextChange: (context: boolean) => void;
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
  context,
  onContextChange,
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
      <div className="transcript__controls">
        <label className="switch">
          <input
            type="checkbox"
            role="switch"
            checked={context}
            onChange={(event) => onContextChange(event.target.checked)}
          />
          Show context
        </label>
        <Button onClick={allOpen ? onCollapseAll : onExpandAll}>
          {allOpen ? "Collapse all" : "Expand all"}
        </Button>
      </div>
    </header>
  );
}

/**
 * Says that the session holds records its reader could not read, how many,
 * and shows them as recorded on request (D-78, NFR-08).
 */
function UnreadNotice({ detail }: { detail: SessionDetail }) {
  const backend = useBackend();
  const [raw, setRaw] = useState<
    | { status: "closed" | "loading" }
    | { status: "open"; records: Message[] }
    | { status: "failed"; error: string }
  >({ status: "closed" });
  const counts = [
    detail.unrecognised > 0 &&
      `${detail.unrecognised} unrecognised ${detail.unrecognised === 1 ? "record" : "records"}`,
    detail.malformed > 0 &&
      `${detail.malformed} malformed ${detail.malformed === 1 ? "line" : "lines"}`,
  ].filter(Boolean);

  function viewRaw() {
    if (raw.status === "open") return setRaw({ status: "closed" });
    setRaw({ status: "loading" });
    backend.unrecognisedRecords(detail.source, detail.id).then(
      (records) => setRaw({ status: "open", records }),
      (reason: unknown) =>
        setRaw({
          status: "failed",
          error: BridgeError.from("unrecognisedRecords", reason).message,
        }),
    );
  }

  return (
    <div className="transcript__notice">
      <NoticeBanner
        tone="warning"
        title="Some records could not be read"
        action={
          <Button onClick={viewRaw} disabled={raw.status === "loading"}>
            {raw.status === "open" ? "Hide raw" : "View raw"}
          </Button>
        }
      >
        This session holds {counts.join(" and ")}. They are kept as recorded.
      </NoticeBanner>
      {raw.status === "failed" && <p role="alert">{raw.error}</p>}
      {raw.status === "open" && (
        <ol className="raw-records" aria-label="Raw records">
          {raw.records.map((record) =>
            record.kind.type === "unrecognised" ? (
              <li key={record.order}>
                <span className="raw-records__label">
                  {recordLabel(record.kind)}
                </span>
                <pre className="context-text">{record.kind.raw}</pre>
              </li>
            ) : null,
          )}
        </ol>
      )}
    </div>
  );
}

/** The output a transcript entry carries, as far as it was not cut. */
function outputText({ message }: TranscriptEntry): string {
  const kind = message.kind;
  if (kind.type === "toolCall") return kind.output?.text ?? "";
  if (kind.type === "toolResult") return kind.output.text;
  return "";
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
