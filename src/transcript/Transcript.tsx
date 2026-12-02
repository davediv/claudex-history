import { useVirtualizer } from "@tanstack/react-virtual";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { type Backend, BridgeError, useBackend, useCommand } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import type { Message } from "../bridge/generated/Message";
import type { SessionDetail } from "../bridge/generated/SessionDetail";
import type { Source } from "../bridge/generated/Source";
import { usePager } from "../bridge/pager";
import { runRevision, useRevision } from "../shell/useIndexStatus";
import { Button } from "../ui/Button";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { SourceDeletedMark } from "../ui/SourceDeletedMark";
import { SourceBadge } from "../ui/SourceBadge";
import { ExportDialog } from "../export/ExportDialog";
import { ResumeButton, ResumeMessage } from "../resume/ResumeButton";
import { useResume } from "../resume/useResume";
import { SessionMarksBar } from "../tags/SessionMarksBar";
import { Entry } from "./Entry";
import { occurrences, outputOf } from "../bridge/messages";
import { BEHIND_CHIP, FindContext, type Occurrence } from "./find";
import { FindBar } from "./FindBar";
import {
  attemptKey,
  attemptStart,
  fetchTranscript,
  useChips,
  useSubagents,
} from "./hooks";
import {
  type Landed,
  landingAt,
  markOf,
  type SearchTarget,
  TargetContext,
  useScrollToMatch,
} from "./target";
import { useFind } from "./useFind";
import { SessionContext } from "./session";
import { recordLabel } from "./tools";
import { isShortcut } from "../shortcuts/registry";
import "./transcript.css";
import { useLatest } from "../ui/useLatest";
import { sessionTitle } from "../ui/titles";

/** The messages fetched in one call. */
const PAGE_SIZE = 50;
/** A message's height, in pixels, until it is measured. */
const ESTIMATE = 96;

type TranscriptProps = {
  source: Source;
  id: string;
  /** When the session was chosen (`performance.now()`), for NFR-03's log. */
  openedAt?: number;
  /** Asks to take the session out of the app (US-38). */
  onRemove?: () => void;
  /** A message to open on, from a search hit, highlighted (US-15). */
  target?: SearchTarget | null;
};

/**
 * A session read as a conversation (US-09): a header naming it, then the
 * person's prompts and the agent's replies in recorded order. Only the
 * messages on screen are rendered, and their pages are fetched as they
 * scroll into view (D-79), so a 30 MB session opens at once (NFR-03).
 */
export function Transcript({
  source,
  id,
  openedAt,
  onRemove,
  target = null,
}: TranscriptProps) {
  const backend = useBackend();
  // The open transcript reads again once each indexing run ends; its
  // header also when a star or a tag changes, wherever it was changed.
  const revision = useRevision(runRevision);
  const detailRevision = useRevision(headerRevision);
  // Injected text stays hidden until asked for (D-77).
  const [context, setContext] = useState(false);
  // Export opens its dialog over the transcript (US-31).
  const [exporting, setExporting] = useState(false);
  const query = useMemo(() => ({ source, id, context }), [source, id, context]);
  const pager = usePager(fetchTranscript, PAGE_SIZE, query, revision);
  const detail = useSessionDetail(source, id, detailRevision);
  const session = useMemo(() => ({ source, id }), [source, id]);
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
  function bringIntoView(match: Occurrence, needle: string) {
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
        match.nth >= occurrences(outputOf(entry.message)?.text ?? "", needle)
      ) {
        chips.showAll(match.order);
      }
    });
  }
  const find = useFind(source, id, context, bringIntoView);
  const { show: showFind } = find;
  // Where the focus was as Find opened, which it goes back to on closing.
  const findReturn = useRef<HTMLElement | null>(null);

  // A search hit opens the transcript on its message, highlighted (US-15):
  // in this session, or in a subagent whose chip it opens (D-80).
  const [landed, setLanded] = useState<Landed | null>(null);
  const land = useLatest({ bringIntoView, chips, virtualizer });
  // The virtualizer can scroll once it knows how many messages there are.
  const counted = pager.total !== null;
  useEffect(() => {
    if (!target || !counted) return;
    let live = true;
    const failed = () => undefined;
    if (target.sessionId === id) {
      backend
        .transcriptPosition(source, id, context, target.order)
        .then((index) => {
          if (!live) return;
          const landing = landingAt(target, index);
          setLanded(landing);
          land.current.bringIntoView(landing.mark.active!, target.needle);
        }, failed);
    } else if (subagents) {
      const subagent = [...subagents.values()].find(
        (summary) => summary.id === target.sessionId,
      );
      const callOrder = subagent?.callOrder;
      if (callOrder === null || callOrder === undefined) return;
      backend
        .transcriptPosition(source, id, context, callOrder)
        .then((index) => {
          if (!live) return;
          // The subagent's own transcript lands on the message.
          land.current.chips.reveal(callOrder);
          land.current.virtualizer.scrollToIndex(index, { align: "start" });
        }, failed);
    }
    return () => {
      live = false;
    };
  }, [backend, source, id, context, target, subagents, counted, land]);
  const marked = find.open ? find.state : markOf(target, landed);

  // Cmd+F finds in the open transcript.
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (isShortcut("find", event)) {
        event.preventDefault();
        const from = document.activeElement;
        if (from instanceof HTMLElement && !from.closest(".find-bar")) {
          findReturn.current = from;
        }
        showFind();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [showFind]);

  // Once the current match is on the page, it is scrolled to its middle.
  useScrollToMatch(scroller, marked.active);

  return (
    <div className="transcript">
      <TranscriptHeader
        detail={detail}
        context={context}
        onContextChange={setContext}
        allOpen={chips.allOpen}
        onSetAll={chips.setAll}
        onExport={() => setExporting(true)}
        onRemove={onRemove}
      />
      {exporting && (
        <ExportDialog
          source={source}
          id={id}
          title={detail ? sessionTitle(detail) : "This session"}
          onClose={() => setExporting(false)}
        />
      )}
      {find.open && (
        <FindBar
          query={find.query}
          onQueryChange={find.setQuery}
          current={find.current}
          total={find.total}
          failed={find.failed}
          onStep={find.step}
          onClose={() => {
            find.close();
            // Back to where it was, or to the transcript when that is gone.
            const back = findReturn.current;
            findReturn.current = null;
            const there = back?.isConnected && back !== document.body;
            (there ? back : scroller.current)?.focus();
          }}
          focusRequest={find.focusRequest}
        />
      )}
      {detail?.readProblem && (
        <div className="transcript__notice">
          <NoticeBanner
            tone="warning"
            title="This session could not be read again"
          >
            {detail.readProblem} It shows what was read before.
          </NoticeBanner>
        </div>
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
        <SessionContext value={session}>
          <FindContext value={marked}>
            <TargetContext
              value={target && target.sessionId !== id ? target : null}
            >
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
            </TargetContext>
          </FindContext>
        </SessionContext>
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
  /** Opens every chip, or closes every one. */
  onSetAll: (open: boolean) => void;
  /** Opens the export of the session as Markdown (US-31). */
  onExport: () => void;
  /** Asks to take the session out of the app (US-38). */
  onRemove?: () => void;
};

/**
 * The session's title, source, project, branch and models, the one switch
 * that opens or closes every chip (D-39), and what can be done with the
 * session: resume it (US-27, US-28, US-29), export it, or take it out of
 * the app; then its star and tags (US-33, US-34), and what Resume last did.
 */
function TranscriptHeader({
  detail,
  context,
  onContextChange,
  allOpen,
  onSetAll,
  onExport,
  onRemove,
}: TranscriptHeaderProps) {
  const resume = useResume();
  return (
    <header className="transcript__header">
      <h2 className="transcript__title" dir="auto">
        {detail ? sessionTitle(detail) : " "}
      </h2>
      {detail && (
        <p className="transcript__meta">
          <SourceBadge source={detail.source} />
          <SourceDeletedMark state={detail.state} />
          {[detail.project, detail.branch, detail.models.join(", ")]
            .filter(Boolean)
            .map((part) => (
              <span key={part}>{part}</span>
            ))}
        </p>
      )}
      <div className="transcript__controls">
        {detail && <ResumeButton session={detail} actions={resume} />}
        <label className="switch">
          <input
            type="checkbox"
            role="switch"
            checked={context}
            onChange={(event) => onContextChange(event.target.checked)}
          />
          Show context
        </label>
        <Button onClick={() => onSetAll(!allOpen)}>
          {allOpen ? "Collapse all" : "Expand all"}
        </Button>
        <Button
          aria-haspopup="dialog"
          title="Export as Markdown"
          onClick={onExport}
        >
          Export…
        </Button>
        {onRemove && (
          <Button
            variant="ghost"
            aria-label="Remove from Claudex History"
            title="Remove from Claudex History"
            onClick={onRemove}
          >
            Remove…
          </Button>
        )}
      </div>
      {detail && (
        <div className="transcript__marks">
          <SessionMarksBar
            key={`${detail.source}:${detail.id}`}
            detail={detail}
          />
        </div>
      )}
      <div className="transcript__resume">
        <ResumeMessage session={detail} actions={resume} />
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
      plural(detail.unrecognised, "unrecognised record"),
    detail.malformed > 0 && plural(detail.malformed, "malformed line"),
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

/**
 * What the header refreshes by: each indexing run's end, and each change to
 * a star or a tag, which it shows.
 */
function headerRevision(status: IndexStatus | null): string {
  return status ? `${runRevision(status)}:${status.marks}` : "";
}

/** The header's facts about the session `id` from `source`, once fetched. */
function useSessionDetail(
  source: Source,
  id: string,
  refresh: unknown,
): SessionDetail | null {
  const fetch = useCallback(
    (backend: Backend) => backend.sessionDetail(source, id),
    [source, id],
  );
  // Without it the header stays blank; the messages still show.
  const detail = useCommand(fetch, refresh);
  return detail.status === "ready" ? detail.data : null;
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
