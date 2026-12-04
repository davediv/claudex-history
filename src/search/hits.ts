import type { PanelHit } from "../bridge/generated/PanelHit";
import type { SearchResults } from "../bridge/generated/SearchResults";
import { plural } from "../ui/plural";
import type { SearchState } from "./useSearch";

/** A hit with its group, and its place in the order the results list them. */
export type ListedHit = PanelHit & { index: number };

/**
 * What a search of one letter or digit, still being typed, says instead of
 * results: it needs a second (PRD §3.4).
 */
export const TOO_SHORT = {
  title: "Keep typing",
  description: "A search starts at two letters or digits.",
};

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

/**
 * What a search's answer says through a live region (D-90): how many hits
 * in how many sessions, that nothing matched, or that it failed. It says
 * nothing while the search asks, so each answer is read out as it comes.
 */
export function searchAnnouncement(state: SearchState): string {
  if (state.status === "failed") return "The search failed";
  if (state.status !== "done") return "";
  const { groups, more, tooShort } = state.results;
  if (tooShort) return TOO_SHORT.title;
  if (groups.length === 0) return "No matches";
  const hits = groups.reduce((sum, group) => sum + group.hitCount, 0);
  const found = `${plural(hits, "hit")} in ${plural(groups.length, "session")}`;
  return more ? `${found}, and more sessions` : found;
}
