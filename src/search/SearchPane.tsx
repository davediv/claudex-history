import { useEffect, useRef } from "react";

import { sessionKey } from "../bridge";
import type { SearchOrder } from "../bridge/generated/SearchOrder";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import { FILTERS } from "../library/filters";
import {
  Announcement,
  EmptyState,
  NoticeBanner,
  ProgressIndicator,
} from "../ui/Feedback";
import { plural } from "../ui/plural";
import { Segmented } from "../ui/Segmented";
import { Switch } from "../ui/Switch";
import { SourceBadge } from "../ui/SourceBadge";
import { formatAgo, formatFull } from "../ui/time";
import { hitId, type ListedHit, resultsOf, searchAnnouncement } from "./hits";
import { kindLabel } from "./kinds";
import { chipText, type FilterChip } from "./operators";
import type { SearchState } from "./useSearch";
import { sessionLabel, sessionTitle } from "../ui/titles";
import "./search.css";

const ORDERS: readonly { value: SearchOrder; label: string }[] = [
  { value: "relevance", label: "Relevance" },
  { value: "newest", label: "Newest" },
];

type SearchPaneProps = {
  query: string;
  filter: SessionFilter;
  order: SearchOrder;
  onOrderChange: (order: SearchOrder) => void;
  /** Whether commands, tool output and thinking are searched too (US-16). */
  includeTools: boolean;
  onIncludeToolsChange: (include: boolean) => void;
  state: SearchState;
  /** Its hits, in the order they are listed. */
  hits: readonly ListedHit[];
  /** The chips narrowing it, which the no-hits state names. */
  chips: readonly FilterChip[];
  /** Whether indexing is still running, so the results may be partial. */
  partial: boolean;
  /** The hit the arrows have reached. */
  active: number;
  onOpen: (hit: ListedHit) => void;
};

/**
 * The middle pane while a search is typed (US-14): the hits from every
 * source and project, grouped by session, each with a snippet of its match.
 */
export function SearchPane({
  query,
  filter,
  order,
  onOrderChange,
  includeTools,
  onIncludeToolsChange,
  state,
  hits: listed,
  chips,
  partial,
  active,
  onOpen,
}: SearchPaneProps) {
  const list = useRef<HTMLDivElement>(null);

  useEffect(() => {
    list.current
      ?.querySelector(`#${hitId(active)}`)
      ?.scrollIntoView?.({ block: "nearest" });
  }, [active]);

  const results = resultsOf(state);
  // The hits are listed group by group, so each one's place is the next.
  let place = 0;
  const filterLabel =
    FILTERS.find((option) => option.value === filter)?.label ?? filter;

  return (
    <div className="search">
      <div className="search__header">
        <Segmented
          label="Order"
          options={ORDERS}
          value={order}
          onChange={onOrderChange}
        />
        <Announcement text={searchAnnouncement(state)} />
        {results && (
          <span className="meta search__count">
            {plural(results.groups.length, "session")}
            {results.more ? "+" : ""}
          </span>
        )}
        <div className="search__tools">
          <Switch
            label="Tools & thinking"
            checked={includeTools}
            onChange={onIncludeToolsChange}
          />
        </div>
      </div>
      {partial && (
        <div className="search__notice">
          <NoticeBanner tone="info">
            Indexing is still running, so these results may be incomplete.
          </NoticeBanner>
        </div>
      )}
      {state.status === "searching" && !results && (
        <div className="search__notice">
          <ProgressIndicator label="Searching…" />
        </div>
      )}
      {state.status === "failed" && (
        <EmptyState
          title="The search failed"
          description={state.error.message}
        />
      )}
      {state.status === "done" && results?.groups.length === 0 && (
        <EmptyState
          title={`No matches for “${query.trim()}”`}
          description={[
            chips.length > 0 &&
              `Filtered by ${chips.map(chipText).join(", ")}.`,
            filter === "everything"
              ? "Nothing any session said matches it."
              : `Nothing in ${filterLabel} matches it. Choose Everything to search every session.`,
          ]
            .filter(Boolean)
            .join(" ")}
        />
      )}
      {listed.length > 0 && (
        <div
          ref={list}
          id="search-results"
          className="search__results"
          role="listbox"
          aria-label="Search results"
        >
          {results?.groups.map((group) => {
            const row = group.session;
            const key = sessionKey(row);
            return (
              <div
                key={key}
                className="search-group"
                role="group"
                aria-label={
                  group.hitCount > group.hits.length
                    ? `${sessionLabel(row)}, ${plural(group.hitCount, "hit")}`
                    : sessionLabel(row)
                }
              >
                {/* The group's label says all its head shows, in words. */}
                <div className="search-group__head" aria-hidden="true">
                  <span className="search-group__title" dir="auto">
                    {sessionTitle(row)}
                  </span>
                  <span className="search-group__meta">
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
                  <span className="search-group__detail">
                    {[row.project, row.branch].filter(Boolean).join(" · ")}
                    {group.hitCount > group.hits.length &&
                      ` · ${plural(group.hitCount, "hit")}`}
                  </span>
                </div>
                {group.hits.map((hit) => {
                  const entry = listed[place++];
                  return (
                    <div
                      key={`${hit.sessionId}:${hit.order}:${hit.part}`}
                      id={hitId(entry.index)}
                      className="search-hit"
                      role="option"
                      aria-selected={entry.index === active}
                      onClick={() => onOpen(entry)}
                    >
                      <span className="search-hit__kind">
                        {kindLabel(hit.kind, row.source)}
                        {hit.inSubagent && " · subagent"}
                      </span>
                      <span className="search-hit__snippet" dir="auto">
                        {hit.snippet.map((piece, at) =>
                          piece.matched ? (
                            <mark key={at} className="search-hit__match">
                              {piece.text}
                            </mark>
                          ) : (
                            <span key={at}>{piece.text}</span>
                          ),
                        )}
                      </span>
                    </div>
                  );
                })}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
