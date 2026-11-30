// The library's list, fetched from the core a page at a time.

import { useMemo } from "react";

import type { ChipFilters } from "../bridge/generated/ChipFilters";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { SessionRow } from "../bridge/generated/SessionRow";
import { type FetchPage, type Pager, usePager } from "../bridge/pager";

/** The rows fetched in one call. */
const PAGE_SIZE = 100;

/**
 * Which list: the sessions a filter lists, in one project or in all,
 * narrowed by chips.
 */
type ListQuery = {
  filter: SessionFilter;
  project: number | null;
  chips: ChipFilters;
};

const fetchSessions: FetchPage<ListQuery, SessionRow> = (
  backend,
  { filter, project, chips },
  offset,
  limit,
) => backend.sessionPage(filter, project, offset, limit, chips);

/**
 * The pages of `filter`'s list in `project`, or in every project when null,
 * fetched again whenever `refresh` changes, such as when indexing has added
 * sessions.
 */
export function useSessionPager(
  filter: SessionFilter,
  project: number | null,
  chips: ChipFilters,
  refresh: unknown,
): Pager<ListQuery, SessionRow> {
  const query = useMemo(
    () => ({ filter, project, chips }),
    [filter, project, chips],
  );
  return usePager(fetchSessions, PAGE_SIZE, query, refresh);
}
