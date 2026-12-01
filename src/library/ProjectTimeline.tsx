import { useCallback, useMemo, useState } from "react";

import { type Backend, sessionKey, useCommand } from "../bridge";
import type { ChipFilters } from "../bridge/generated/ChipFilters";
import type { ProjectTimeline as Header } from "../bridge/generated/ProjectTimeline";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { SessionRow } from "../bridge/generated/SessionRow";
import { type FilterChip, toFilters } from "../search/operators";
import { indexRevision, useIndexStatus } from "../shell/useIndexStatus";
import { useMarksRevision } from "../tags/marks";
import { EmptyState, NoticeBanner, ProgressIndicator } from "../ui/Feedback";
import { plural } from "../ui/plural";
import { Segmented } from "../ui/Segmented";
import { SourceBadge } from "../ui/SourceBadge";
import { knownSource } from "../ui/sources";
import { formatCost, formatTokens, tokensOf } from "../ui/spend";
import { formatClock, formatFull } from "../ui/time";
import { sessionTitle } from "../ui/titles";
import { FILTERS } from "./filters";
import { groupByDay } from "./timeline";
import "./timeline.css";

/** The most rows one call fetches. */
const PAGE = 500;

type ProjectTimelineProps = {
  project: number;
  filter: SessionFilter;
  onFilterChange: (filter: SessionFilter) => void;
  /** The search field's chips, which narrow the timeline as they do the list. */
  chips: readonly FilterChip[];
  selected: string | null;
  onSelect: (row: SessionRow) => void;
};

/** Every session `filter` lists in `project` under `chips`, newest first. */
async function allRows(
  backend: Backend,
  filter: SessionFilter,
  project: number,
  chips: ChipFilters,
): Promise<SessionRow[]> {
  const rows: SessionRow[] = [];
  for (;;) {
    const page = await backend.sessionPage(
      filter,
      project,
      rows.length,
      PAGE,
      chips,
    );
    rows.push(...page.rows);
    if (page.rows.length === 0 || rows.length >= page.total) return rows;
  }
}

/**
 * A project as one timeline (US-26, D-54): what both tools did on it, by
 * day in local time, under a header with its remote, its sessions by
 * source and what they cost, and a filter by branch. The Mine · Headless ·
 * Everything filter applies; the cost counts every session (D-57).
 */
export function ProjectTimeline({
  project,
  filter,
  onFilterChange,
  chips,
  selected,
  onSelect,
}: ProjectTimelineProps) {
  const revision = `${indexRevision(useIndexStatus())}:${useMarksRevision()}`;
  const [branch, setBranch] = useState<string | null>(null);
  const filters = useMemo(() => {
    const narrowed = toFilters(chips);
    return branch
      ? { ...narrowed, branches: [...narrowed.branches, branch] }
      : narrowed;
  }, [chips, branch]);
  const header = useCommand(
    useCallback(
      (backend: Backend) => backend.projectTimeline(filter, project),
      [filter, project],
    ),
    revision,
  );
  const rows = useCommand(
    useCallback(
      (backend: Backend) => allRows(backend, filter, project, filters),
      [filter, project, filters],
    ),
    revision,
  );
  const now = new Date();
  const days = rows.status === "ready" ? groupByDay(rows.data, now) : [];

  return (
    <div className="timeline">
      {header.status === "ready" && (
        <TimelineHeader
          header={header.data}
          branch={branch}
          onBranchChange={setBranch}
        />
      )}
      {header.status === "failed" && (
        <NoticeBanner tone="error" title="This project could not be shown">
          {header.error.message}
        </NoticeBanner>
      )}
      <div className="timeline__filter">
        <Segmented
          label="Show"
          options={FILTERS}
          value={filter}
          onChange={onFilterChange}
        />
      </div>
      {rows.status === "loading" && (
        <ProgressIndicator label="Loading the timeline…" />
      )}
      {rows.status === "ready" && rows.data.length === 0 && (
        <EmptyState
          title="No sessions here"
          description={
            branch
              ? `No session listed here started on ${branch}.`
              : "No session this filter lists is in this project."
          }
        />
      )}
      <div className="timeline__days" aria-label="Timeline">
        {days.map((day) => (
          <section
            key={day.key}
            className="timeline__day"
            aria-labelledby={`day-${day.key}`}
          >
            <h3 id={`day-${day.key}`} className="timeline__day-heading">
              {day.label}
            </h3>
            <ul className="timeline__rows">
              {day.rows.map((row) => (
                <li key={sessionKey(row)}>
                  <button
                    type="button"
                    className="timeline__row"
                    aria-current={
                      selected === sessionKey(row) ? "true" : undefined
                    }
                    onClick={() => onSelect(row)}
                  >
                    <SourceBadge source={row.source} />
                    <span className="timeline__title">{sessionTitle(row)}</span>
                    <span className="timeline__branch">{row.branch ?? ""}</span>
                    {row.lastActive && (
                      <time
                        className="meta"
                        dateTime={row.lastActive}
                        title={formatFull(row.lastActive)}
                      >
                        {formatClock(row.lastActive)}
                      </time>
                    )}
                  </button>
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
    </div>
  );
}

/**
 * The timeline's header: the project's name and remote, its sessions by
 * source, the estimated cost or its tokens when no price is known (D-41),
 * and the branch filter.
 */
function TimelineHeader({
  header,
  branch,
  onBranchChange,
}: {
  header: Header;
  branch: string | null;
  onBranchChange: (branch: string | null) => void;
}) {
  const spend = header.usage.spend;
  const tokens = formatTokens(tokensOf(spend));
  const counts = [
    plural(header.sessions, "session"),
    ...header.sources.map(
      (count) =>
        `${count.sessions} ${knownSource(count.source)?.name ?? count.source}`,
    ),
    spend.cost === null ? tokens : formatCost(spend.cost),
  ];
  return (
    <header className="timeline__header">
      <h2 className="timeline__name" title={header.root}>
        {header.name}
      </h2>
      {header.remote && <p className="timeline__remote">{header.remote}</p>}
      <p
        className="timeline__counts"
        title={
          spend.cost === null
            ? "No price is known for these models, so only their tokens show."
            : `An API-equivalent estimate of ${tokens}, every session counted.${
                spend.unpriced ? " Models without a price add tokens only." : ""
              }`
        }
      >
        {counts.join(" · ")}
      </p>
      {header.branches.length > 0 && (
        <label className="timeline__branch-filter">
          <span className="visually-hidden">Branch</span>
          <select
            value={branch ?? ""}
            onChange={(event) => onBranchChange(event.target.value || null)}
          >
            <option value="">All branches</option>
            {header.branches.map((name) => (
              <option key={name} value={name}>
                {name}
              </option>
            ))}
          </select>
        </label>
      )}
    </header>
  );
}
