// Find within a transcript (US-13): what each message shows that find looks
// in, how matches are counted, and which match is the current one.

import { createContext } from "react";

import type { FindPart } from "../bridge/generated/FindPart";

/** One match: where it is, and which of the matches in that part. */
export type Occurrence = {
  /** Its message's place in the transcript. */
  index: number;
  /** Its message's order in the session. */
  order: number;
  part: FindPart;
  /** Which match in that part it is, from 0. */
  nth: number;
};

/** What is being found, lower case, and the current match. */
export type FindState = { needle: string; active: Occurrence | null };

/** Nothing being found. */
export const NO_FIND: FindState = { needle: "", active: null };

/** Find in the transcript around: nothing, until the find bar searches. */
export const FindContext = createContext<FindState>(NO_FIND);

/** Find within one message: what is being found, and its current match. */
export type Hits = {
  needle: string;
  active: { part: FindPart; nth: number } | null;
};

/** Find within the message around, which its parts highlight. */
export const HitsContext = createContext<Hits>({ needle: "", active: null });

/**
 * The parts of a message that hold text behind a chip: stepping to a match
 * in one opens it.
 */
export const BEHIND_CHIP: ReadonlySet<FindPart> = new Set([
  "thinking",
  "command",
  "input",
  "diff",
  "output",
  "summary",
  "raw",
]);

/**
 * `text` cut at each occurrence of `needle`, lower case: the pieces between
 * matches and the matches themselves, in order, each match numbered from 0
 * (and every other piece -1).
 */
export function splitAtMatches(
  text: string,
  needle: string,
): { text: string; match: boolean; nth: number }[] {
  const pieces = [];
  let matches = 0;
  const haystack = text.toLowerCase();
  let from = 0;
  for (
    let at = needle ? haystack.indexOf(needle) : -1;
    at >= 0;
    at = haystack.indexOf(needle, at + needle.length)
  ) {
    if (at > from) {
      pieces.push({ text: text.slice(from, at), match: false, nth: -1 });
    }
    pieces.push({
      text: text.slice(at, at + needle.length),
      match: true,
      nth: matches,
    });
    matches += 1;
    from = at + needle.length;
  }
  if (from < text.length) {
    pieces.push({ text: text.slice(from), match: false, nth: -1 });
  }
  return pieces;
}
