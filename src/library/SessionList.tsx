import {
  type KeyboardEvent,
  type MouseEvent,
  memo,
  useEffect,
  useMemo,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { sessionKey } from "../bridge";
import type { IndexStatus } from "../bridge/generated/IndexStatus";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { SessionRow } from "../bridge/generated/SessionRow";
import { useAddFolder } from "../settings/useAddFolder";
import { indexRevision, useIndexStatus } from "../shell/useIndexStatus";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/Feedback";
import { StarIcon } from "../ui/icons";
import { plural } from "../ui/plural";
import { Segmented } from "../ui/Segmented";
import { SourceDeletedMark } from "../ui/SourceDeletedMark";
import { SourceBadge } from "../ui/SourceBadge";
import { chipText, type FilterChip, toFilters } from "../search/operators";
import { FILTERS } from "./filters";
import { useSessionPager } from "./pager";
import { RowActionsView } from "./RowActions";
import { isResumeKey, useRowActions } from "./useRowActions";
import { ariaKeys, isShortcut } from "../shortcuts/registry";
import { formatAgo, formatFull } from "../ui/time";
import { sessionLabel, sessionPlace, sessionTitle } from "../ui/titles";
import "./library.css";

/** No chip, kept the same between renders. */
const NO_CHIPS: readonly FilterChip[] = [];

/** Each row's height in pixels; rows are positioned by it. */
const ROW_HEIGHT = 56;
/** Rows kept mounted beyond each edge of the viewport. */
const OVERSCAN = 6;
/** The viewport height assumed until it is measured. */
const FALLBACK_HEIGHT = 720;

type SessionListProps = {
  filter: SessionFilter;
  onFilterChange: (filter: SessionFilter) => void;
  /** The chips narrowing the list, when there is no search (US-17). */
  chips?: readonly FilterChip[];
  /** The selected session's key, if any. */
  selected: string | null;
  onSelect: (row: SessionRow) => void;
  /**
   * Asks to take a session out of the app, from its row's context menu or
   * Delete on the selected row (US-38).
   */
  onRemove?: (row: SessionRow) => void;
};

/**
 * The middle pane's list of sessions from both sources in every project,
 * most recently active first (US-06, US-07). Only the rows on screen are
 * mounted, and their pages are fetched as they scroll into view; while
 * indexing runs, the list fills in place.
 */
export function SessionList({
  filter,
  onFilterChange,
  chips = NO_CHIPS,
  selected,
  onSelect,
  onRemove,
}: SessionListProps) {
  const status = useIndexStatus();
  const chipFilters = useMemo(() => toFilters(chips), [chips]);
  const viewport = useRef<HTMLDivElement>(null);
  // Its rows are options of the list, which holds focus for them.
  const actions = useRowActions({ onSelect, onRemove, focusHome: viewport });
  // Its rows show their stars and tags, so a change to one lists them again.
  const pager = useSessionPager(
    filter,
    null,
    chipFilters,
    indexRevision(status),
  );
  const [scrollTop, setScrollTop] = useState(0);
  const [height, setHeight] = useState(FALLBACK_HEIGHT);

  useLayoutEffect(() => {
    const element = viewport.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() =>
      setHeight(element.clientHeight || FALLBACK_HEIGHT),
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // Another list starts at its top.
  const list = `${filter}:${JSON.stringify(chipFilters)}`;
  const [listed, setListed] = useState(list);
  if (listed !== list) {
    setListed(list);
    setScrollTop(0);
  }
  useLayoutEffect(() => {
    if (viewport.current) viewport.current.scrollTop = 0;
  }, [list]);

  const total = pager.total ?? 0;
  const first = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
  const last = Math.min(
    total - 1,
    Math.ceil((scrollTop + height) / ROW_HEIGHT) + OVERSCAN,
  );

  useEffect(() => pager.show(first, last), [pager, first, last]);

  function reveal(index: number) {
    const element = viewport.current;
    if (!element) return;
    const top = index * ROW_HEIGHT;
    const shown = element.clientHeight || height;
    let next = element.scrollTop;
    if (top < next) next = top;
    else if (top + ROW_HEIGHT > next + shown) next = top + ROW_HEIGHT - shown;
    if (next !== element.scrollTop) {
      element.scrollTop = next;
      setScrollTop(next);
    }
  }

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (total === 0) return;
    const at = selected
      ? pager.findIndex((row) => sessionKey(row) === selected)
      : -1;
    // Cmd+Enter resumes the selected session in the terminal (US-27).
    if (isResumeKey(event)) {
      if (at < 0) return;
      event.preventDefault();
      void pager.row(at).then((row) => row && actions.resume.resume(row));
      return;
    }
    // The menu key opens the selected session's menu, under its row.
    if (isShortcut("menu", event)) {
      const row = at < 0 ? undefined : pager.rowAt(at);
      if (!row) return;
      const entry = document.getElementById(optionId(sessionKey(row)));
      actions.openMenu(row, event, entry);
      return;
    }
    if (isShortcut("remove", event) && onRemove) {
      if (at < 0) return;
      event.preventDefault();
      void pager.row(at).then((row) => row && onRemove(row));
      return;
    }
    const moves =
      isShortcut("listMove", event) ||
      isShortcut("listPage", event) ||
      isShortcut("listEnds", event);
    if (!moves) return;
    const step = Math.max(1, Math.floor(height / ROW_HEIGHT) - 1);
    // With nothing selected, the first move lands on the top row in view.
    const from = at < 0 ? Math.floor(scrollTop / ROW_HEIGHT) : at;
    const moved = at < 0 ? 0 : 1;
    let index: number;
    switch (event.key) {
      case "ArrowDown":
        index = from + moved;
        break;
      case "ArrowUp":
        index = from - moved;
        break;
      case "PageDown":
        index = from + moved * step;
        break;
      case "PageUp":
        index = from - moved * step;
        break;
      case "Home":
        index = 0;
        break;
      case "End":
        index = total - 1;
        break;
      default:
        return;
    }
    event.preventDefault();
    index = Math.min(Math.max(index, 0), total - 1);
    reveal(index);
    void pager.row(index).then((row) => row && onSelect(row));
  }

  const rows = [];
  for (let index = first; index <= last; index += 1) {
    const row = pager.rowAt(index);
    rows.push(
      row ? (
        <SessionOption
          key={sessionKey(row)}
          row={row}
          index={index}
          total={total}
          selected={sessionKey(row) === selected}
          onSelect={onSelect}
          onMenu={actions.openMenu}
        />
      ) : (
        <div
          key={`pending-${index}`}
          className="session-list__row session-list__row--pending"
          style={{ top: index * ROW_HEIGHT, height: ROW_HEIGHT }}
          aria-hidden="true"
        />
      ),
    );
  }
  const activeId =
    selected && rows.some((row) => row.key === selected)
      ? optionId(selected)
      : undefined;

  return (
    <div className="session-list">
      <div className="session-list__header">
        <Segmented
          label="Show"
          options={FILTERS}
          value={filter}
          onChange={onFilterChange}
        />
        {pager.total !== null && (
          <span className="meta session-list__count">
            {plural(pager.total, "session")}
          </span>
        )}
      </div>
      <div
        ref={viewport}
        className="session-list__viewport"
        role="listbox"
        aria-label="Sessions"
        aria-keyshortcuts={[
          ariaKeys("menu"),
          ariaKeys("resume"),
          ...(onRemove ? [ariaKeys("remove")] : []),
        ].join(" ")}
        tabIndex={0}
        hidden={
          pager.total === 0 || (pager.error !== null && pager.total === null)
        }
        aria-activedescendant={activeId}
        // WebKit leaves focus where it was on a click; the list takes it, so
        // the keys work from the row just chosen.
        onClick={() => viewport.current?.focus({ preventScroll: true })}
        onKeyDown={onKeyDown}
        onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}
      >
        <div
          className="session-list__rows"
          role="presentation"
          style={{ height: total * ROW_HEIGHT }}
        >
          {rows}
        </div>
      </div>
      {pager.total === 0 &&
        (chips.length > 0 ? (
          <EmptyState
            title="No sessions match these filters"
            description={`Filtered by ${chips.map(chipText).join(", ")}. Remove a filter to see more.`}
          />
        ) : (
          <Empty filter={filter} status={status} />
        ))}
      <RowActionsView actions={actions} className="session-list__actions" />
      {pager.error && pager.total === null && (
        <EmptyState
          title="The sessions could not be loaded"
          description={pager.error.message}
          action={
            <Button
              onClick={() =>
                pager.load({ filter, project: null, chips: chipFilters })
              }
            >
              Try again
            </Button>
          }
        />
      )}
    </div>
  );
}

type SessionOptionProps = {
  row: SessionRow;
  index: number;
  total: number;
  selected: boolean;
  onSelect: (row: SessionRow) => void;
  /** Selects the row and opens its context menu at the pointer. */
  onMenu: (row: SessionRow, event: MouseEvent) => void;
};

/** One session in the list, rendered again only when it changes. */
const SessionOption = memo(function SessionOption({
  row,
  index,
  total,
  selected,
  onSelect,
  onMenu,
}: SessionOptionProps) {
  const detail = [
    sessionPlace(row),
    row.branch,
    row.subagents > 0 && plural(row.subagents, "subagent"),
    ...row.tags.map((tag) => `#${tag}`),
  ].filter(Boolean);
  return (
    <div
      id={optionId(sessionKey(row))}
      className="list-row session-list__row"
      role="option"
      aria-selected={selected}
      aria-posinset={index + 1}
      aria-setsize={total}
      style={{ top: index * ROW_HEIGHT, height: ROW_HEIGHT }}
      onClick={() => onSelect(row)}
      onContextMenu={(event) => onMenu(row, event)}
    >
      {/* Heard in words; its short forms ("CC", "3h") are only seen. */}
      <span className="visually-hidden">{sessionLabel(row)}</span>
      <span className="list-row__title" dir="auto" aria-hidden="true">
        {sessionTitle(row)}
      </span>
      <span className="session-list__trailing" aria-hidden="true">
        {row.starred && (
          <span className="session-list__star" role="img" aria-label="Starred">
            <StarIcon filled />
          </span>
        )}
        <SourceBadge source={row.source} />
        {row.lastActive && (
          <time
            className="meta"
            dateTime={row.lastActive}
            title={formatFull(row.lastActive)}
          >
            {formatAgo(row.lastActive)}
          </time>
        )}
      </span>
      <span
        className="list-row__detail"
        title={row.folder ?? undefined}
        aria-hidden="true"
      >
        <SourceDeletedMark state={row.state} />
        {detail.join(" · ")}
      </span>
    </div>
  );
});

/** What the list says when its filter lists nothing. */
function Empty({
  filter,
  status,
}: {
  filter: SessionFilter;
  status: IndexStatus | null;
}) {
  if (status && !status.running && noStoreFound(status)) {
    return <NoStores status={status} />;
  }
  if (status?.running) {
    return (
      <EmptyState
        title="No sessions yet"
        description="Sessions appear here as they are indexed."
      />
    );
  }
  if (filter === "everything") {
    return (
      <EmptyState
        title="No sessions yet"
        description="Sessions from Claude Code and Codex appear here once they are indexed."
      />
    );
  }
  const label = FILTERS.find((option) => option.value === filter)?.label;
  return (
    <EmptyState
      title={`No sessions match “${label}”`}
      description={
        filter === "mine"
          ? "Sessions you start in Claude Code or Codex appear here. Choose Everything to see the rest."
          : "Runs started by scripts and other programs, such as print mode, codex exec and MCP, appear here."
      }
    />
  );
}

/**
 * What the list says when neither source's store is on this Mac: where it
 * looked, and a way to add a folder of sessions instead (D-85).
 */
function NoStores({ status }: { status: IndexStatus }) {
  const adding = useAddFolder();
  const looked = status.stores.map((store) => store.path).join(" and ");
  return (
    <EmptyState
      title="No stores found"
      description={
        <>
          {looked
            ? `Claudex History found no Claude Code or Codex sessions. It looked in ${looked}.`
            : "Claudex History found no Claude Code or Codex sessions on this Mac."}
          {adding.problem && (
            <span className="session-list__problem" role="alert">
              {" "}
              {adding.problem}
            </span>
          )}
        </>
      }
      action={
        <Button disabled={adding.busy} onClick={() => void adding.add()}>
          Add a folder
        </Button>
      }
    />
  );
}

/** Whether indexing found no store at all: every one it looked for is missing. */
function noStoreFound(status: IndexStatus): boolean {
  return status.stores.every((store) => store.state === "missing");
}

function optionId(key: string): string {
  return `session-${key}`;
}
