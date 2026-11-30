// Opening a search hit on its message (US-15, D-80, D-81): the place the
// transcript lands on, and what it highlights there.

import { createContext } from "react";

import type { FindPart } from "../bridge/generated/FindPart";

/** A message a search hit asks the transcript to open on. */
export type SearchTarget = {
  /** The session the message is in: the open one's id, or a subagent's. */
  sessionId: string;
  /** The message's order in that session. */
  order: number;
  /** The part of the message the match is in. */
  part: FindPart;
  /** What to highlight there, lower case. */
  needle: string;
  /** Tells one request apart from the last, even for the same place. */
  request: number;
};

/** A target inside a subagent, for its transcript nested in the parent's. */
export const TargetContext = createContext<SearchTarget | null>(null);
