// Find within a transcript (US-13): what each message shows that find looks
// in, how matches are counted, and which match is the current one.

import { createContext } from "react";

import type { FindPart } from "../bridge/generated/FindPart";
import type { Message } from "../bridge/generated/Message";
import { commandOf, inputText } from "./tools";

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

/** Find in the transcript around: nothing, until the find bar searches. */
export const FindContext = createContext<FindState>({
  needle: "",
  active: null,
});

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

/** How often `needle`, lower case, occurs in `text`, ignoring case. */
export function occurrences(text: string, needle: string): number {
  if (!needle) return 0;
  let count = 0;
  const haystack = text.toLowerCase();
  for (
    let at = haystack.indexOf(needle);
    at >= 0;
    at = haystack.indexOf(needle, at + needle.length)
  ) {
    count += 1;
  }
  return count;
}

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

/**
 * The text of each part of `message` that its transcript shows, in the order
 * it shows them, as the core searches them.
 */
export function searchable(
  message: Message,
): { part: FindPart; texts: string[] }[] {
  const kind = message.kind;
  switch (kind.type) {
    case "text":
      return [{ part: "text", texts: [kind.text] }];
    case "thinking":
      return [{ part: "thinking", texts: [kind.text] }];
    case "toolCall": {
      const command = kind.name === "command" ? commandOf(kind) : null;
      const parts: { part: FindPart; texts: string[] }[] = [
        command !== null
          ? { part: "command", texts: [command] }
          : kind.edits.length > 0
            ? {
                part: "diff",
                texts: kind.edits.flatMap((edit) =>
                  edit.hunks.flatMap((hunk) =>
                    hunk.lines.map((line) => line.text),
                  ),
                ),
              }
            : { part: "input", texts: [inputText(kind.input)] },
      ];
      if (kind.output)
        parts.push({ part: "output", texts: [kind.output.text] });
      return parts;
    }
    case "toolResult":
      return [{ part: "output", texts: [kind.output.text] }];
    case "marker":
      if (
        !kind.text ||
        kind.kind === "turnStarted" ||
        kind.kind === "turnCompleted"
      ) {
        return [];
      }
      return [
        {
          part: kind.kind === "compaction" ? "summary" : "text",
          texts: [kind.text],
        },
      ];
    case "unrecognised":
      return [{ part: "raw", texts: [kind.raw] }];
  }
}
