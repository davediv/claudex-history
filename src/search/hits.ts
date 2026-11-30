import type { SearchGroup } from "../bridge/generated/SearchGroup";
import type { SearchHit } from "../bridge/generated/SearchHit";
import type { SearchResults } from "../bridge/generated/SearchResults";
import type { SearchState } from "./useSearch";

/** A hit with its group, in the order the results list them. */
export type ListedHit = { group: SearchGroup; hit: SearchHit; index: number };

/** The results a search shows: its answer, or the last one while it asks again. */
export function resultsOf(state: SearchState): SearchResults | null {
  return state.status === "done" || state.status === "searching"
    ? state.results
    : null;
}

/** Every hit the results show, in order. */
export function listedHits(state: SearchState): ListedHit[] {
  const results = resultsOf(state);
  const listed: ListedHit[] = [];
  for (const group of results?.groups ?? []) {
    for (const hit of group.hits) {
      listed.push({ group, hit, index: listed.length });
    }
  }
  return listed;
}

/** The id of the hit at `index`, for the field's active descendant. */
export function hitId(index: number): string {
  return `search-hit-${index}`;
}
