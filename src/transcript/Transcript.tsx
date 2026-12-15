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
import type { TranscriptView } from "../bridge/generated/TranscriptView";
import { occurrences, outputOf } from "../bridge/messages";
import { usePager } from "../bridge/pager";
import { ExportDialog } from "../export/ExportDialog";
import { ResumeButton, ResumeMessage } from "../resume/ResumeButton";
import { useResume } from "../resume/useResume";
import { runRevision, useRevision } from "../shell/useIndexStatus";
import { isShortcut } from "../shortcuts/registry";
import { SessionMarksBar } from "../tags/SessionMarksBar";
import { Button } from "../ui/Button";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { SourceBadge } from "../ui/SourceBadge";
import { SourceDeletedMark } from "../ui/SourceDeletedMark";
import { Switch } from "../ui/Switch";
import { sessionTitle } from "../ui/titles";
import { useLatest } from "../ui/useLatest";
import { Entry } from "./Entry";
import { BEHIND_CHIP, FindContext, type Occurrence } from "./find";
import { FindBar } from "./FindBar";
import {
  attemptKey,
  attemptStart,
  fetchTranscript,
  useChips,
  useSubagents,
} from "./hooks";
import { SessionContext } from "./session";
import {
  type Landed,
  landingAt,
  markOf,
  type SearchTarget,
  TargetContext,
  useScrollToMatch,
} from "./target";
import { recordLabel } from "./tools";
import { useFind } from "./useFind";
import { loadPromptsOnly, savePromptsOnly } from "./view";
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
  /** Asks to take the session out of the app (US-38). */
  onRemove?: () => void;
  /** A message to open on, from a search hit, highlighted (US-15). */
  target?: SearchTarget | null;
};

/**
 * A session read as a conversation (US-09): a header naming it, then the
 * person's prompts and the agent's replies in recorded order, or the
 * prompts alone, so one is found among them. Only the messages on screen
 * are rendered, and their pages are fetched as they scroll into view
 * (D-79), so a 30 MB session opens at once (NFR-03).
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
  // The person's prompts alone, without the agent's replies and tool calls:
  // as the switch was last left, in whichever session, unless a search hit
  // opens this one.
  const [promptsOnly, setPromptsOnly] = useState(
    () => !target && loadPromptsOnly(),
  );
  const view = viewOf(context, promptsOnly);
  // A change of view keeps the reader's place: the message to land on.
  const [place, setPlace] = useState<{ order: number } | null>(null);
  // A search hit opens in the conversation, where its message is shown
  // whoever it is from.
  const [opened, setOpened] = useState(target);
  if (target !== opened) {
    setOpened(target);
    if (target) {
      setPromptsOnly(false);
      setPlace(null);
    }
  }
  // Export opens its dialog over the transcript (US-31).
  const [exporting, setExporting] = useState(false);
  const query = useMemo(() => ({ source, id, view }), [source, id, view]);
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
  const find = useFind(source, id, view, bringIntoView);
  const { show: showFind, close: closeFind } = find;

  // A search hit opens the transcript on its message, highlighted (US-15):
  // in this session, or in a subagent whose chip it opens (D-80).
  const [landed, setLanded] = useState<Landed | null>(null);
  const land = useLatest({ bringIntoView, chips, virtualizer });
  // The virtualizer can scroll once it knows how many messages there are.
  const counted = pager.total !== null;
  useEffect(() => {
    // A place kept through a change of view is landed on instead.
    if (!target || !counted || place) return;
    let live = true;
    const failed = () => undefined;
    if (target.sessionId === id) {
      backend
        .transcriptPosition(source, id, view, target.order)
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
      backend.transcriptPosition(source, id, view, callOrder).then((index) => {
        if (!live) return;
        // The subagent's own transcript lands on the message.
        land.current.chips.reveal(callOrder);
        land.current.virtualizer.scrollToIndex(index, { align: "start" });
      }, failed);
    }
    return () => {
      live = false;
    };
  }, [backend, source, id, view, target, subagents, counted, place, land]);
  const marked = find.open ? find.state : markOf(target, landed);

  /**
   * Keeps the message at the top of the view there through a change of
   * view. At the very top the new view starts from its start, and while
   * find is searching it opens on find's first match there instead.
   */
  function keepPlace() {
    const offset = virtualizer.scrollOffset ?? 0;
    const kept = offset > 0 && !(find.open && find.query);
    const top = kept && items.find((item) => item.end > offset);
    const order = top ? pager.rowAt(top.index)?.message.order : undefined;
    setPlace(order === undefined ? null : { order });
  }

  // The new view opens on the last message it shows at or before the place
  // kept: that message itself, or the prompt a reply answers.
  useEffect(() => {
    if (!place || !counted) return;
    let live = true;
    backend.transcriptPosition(source, id, view, place.order + 1).then(
      (through) => {
        if (!live) return;
        land.current.virtualizer.scrollToIndex(Math.max(0, through - 1), {
          align: "start",
        });
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [backend, source, id, view, place, counted, land]);

  /**
   * Shows the prompt at `order` in the conversation around it. Find closes,
   * so the conversation opens on the prompt, not on a match of its own.
   */
  const showInConversation = useCallback(
    (order: number) => {
      closeFind();
      setPromptsOnly(false);
      setPlace({ order });
    },
    [closeFind],
  );

  // The registry's `find` shortcut finds in the open transcript.
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (isShortcut("find", event)) {
        event.preventDefault();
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
        onContextChange={(shown) => {
          keepPlace();
          setContext(shown);
        }}
        promptsOnly={promptsOnly}
        onPromptsOnlyChange={(only) => {
          keepPlace();
          setPromptsOnly(only);
          // Only the switch is remembered: a search hit or Show in
          // conversation leaves the prompts for this session alone.
          savePromptsOnly(only);
        }}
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
          onClose={find.close}
          focusRequest={find.focusRequest}
          focusFallback={scroller}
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
      {pager.total === 0 &&
        (promptsOnly ? (
          <EmptyState
            title="No prompts"
            description="This session holds no message you typed."
          />
        ) : (
          <EmptyState
            title="Nothing to show"
            description="This session holds no messages from you or the agent."
          />
        ))}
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
                        onShowInConversation={
                          promptsOnly ? showInConversation : undefined
                        }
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
  /** Whether only the person's prompts are shown. */
  promptsOnly: boolean;
  onPromptsOnlyChange: (promptsOnly: boolean) => void;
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
 * The session's title, source, project, branch and models, and what can be
 * done with it: resume it (US-27, US-28, US-29), export it, or take it out
 * of the app; then its star and tags (US-33, US-34) beside the switches that
 * choose which of its messages are shown and the one that opens or closes
 * every chip (D-39), and what Resume last did.
 */
function TranscriptHeader({
  detail,
  context,
  onContextChange,
  promptsOnly,
  onPromptsOnlyChange,
  allOpen,
  onSetAll,
  onExport,
  onRemove,
}: TranscriptHeaderProps) {
  const resume = useResume();
  return (
    <header className="transcript__header">
      <div className="transcript__heading">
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
      </div>
      <div className="transcript__controls">
        {detail && <ResumeButton session={detail} actions={resume} />}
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
            title="Remove from Claudex History"
            onClick={onRemove}
          >
            {/* Heard in full, as the row menu's item says it. */}
            <span className="visually-hidden">
              Remove from Claudex History…
            </span>
            <span aria-hidden="true">Remove…</span>
          </Button>
        )}
      </div>
      <div className="transcript__bar">
        {detail && (
          <SessionMarksBar
            key={`${detail.source}:${detail.id}`}
            detail={detail}
          />
        )}
        <div className="transcript__view">
          <Switch
            label="Only my prompts"
            checked={promptsOnly}
            onChange={onPromptsOnlyChange}
          />
          {/* Nothing injected is a prompt: it waits for the conversation. */}
          <Switch
            label="Show context"
            checked={context}
            onChange={onContextChange}
            disabled={promptsOnly}
          />
          <Button onClick={() => onSetAll(!allOpen)}>
            {allOpen ? "Collapse all" : "Expand all"}
          </Button>
        </div>
      </div>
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
 * Which messages the transcript shows: the prompts alone when only they
 * are asked for, otherwise the conversation, with its context or without.
 */
function viewOf(context: boolean, promptsOnly: boolean): TranscriptView {
  if (promptsOnly) return "prompts";
  return context ? "withContext" : "conversation";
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
