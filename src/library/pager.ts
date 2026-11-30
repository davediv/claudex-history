// The library's list, fetched from the core a page at a time.

import { useMemo } from "react";

import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { SessionRow } from "../bridge/generated/SessionRow";
import { type FetchPage, type Pager, usePager } from "../bridge/pager";

/** The rows fetched in one call. */
export const PAGE_SIZE = 100;

/** The key a session goes by in the interface: its source and id (D-75). */
export function sessionKey(row: { source: string; id: string }): string {
  return `${row.source}:${row.id}`;
}

/** Which list: the sessions a filter lists, in one project or in all. */
export type ListQuery = { filter: SessionFilter; project: number | null };

/** The library's list, fetched by pages. */
export type SessionPager = Pager<ListQuery, SessionRow>;

const fetchSessions: FetchPage<ListQuery, SessionRow> = (
  backend,
  { filter, project },
  offset,
  limit,
) => backend.sessionPage(filter, project, offset, limit);

/**
 * The pages of `filter`'s list in `project`, or in every project when null,
 * fetched again whenever `refresh` changes, such as when indexing has added
 * sessions.
 */
export function useSessionPager(
  filter: SessionFilter,
  project: number | null,
  refresh: unknown,
): SessionPager {
  const query = useMemo(() => ({ filter, project }), [filter, project]);
  return usePager(fetchSessions, PAGE_SIZE, query, refresh);
}
