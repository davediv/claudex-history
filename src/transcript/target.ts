// Opening a search hit on its message (US-15, D-80, D-81): the place the
// transcript lands on, and what it highlights there.

import { createContext, type RefObject, useLayoutEffect, useRef } from "react";

import type { FindPart } from "../bridge/generated/FindPart";
import { type FindState, NO_FIND, type Occurrence } from "./find";

/** A message a search hit asks the transcript to open on. */
export type SearchTarget = {
  /** The session the message is in: the open one's id, or a subagent's. */
  sessionId: string;
  /** The message's order in that session. */
  order: number;
  /** The part of the message the match is in. */
  part: FindPart;
  /**
   * What to highlight there, lower case. Each opening is a new target, so
   * opening the same place again lands again.
   */
  needle: string;
};

/** A target inside a subagent, for its transcript nested in the parent's. */
export const TargetContext = createContext<SearchTarget | null>(null);

/** Where a target landed: the highlight its message shows. */
export type Landed = { target: SearchTarget; mark: FindState };

/** The highlight for `target`'s message, found at `index` in the list. */
export function landingAt(target: SearchTarget, index: number): Landed {
  return {
    target,
    mark: {
      needle: target.needle,
      active: { index, order: target.order, part: target.part, nth: 0 },
    },
  };
}

/** The highlight to show for `target`: its own, once it has landed. */
export function markOf(
  target: SearchTarget | null,
  landed: Landed | null,
): FindState {
  return target && landed?.target === target ? landed.mark : NO_FIND;
}

/**
 * Once the match `active` is on the page in `container`, scrolls it to the
 * middle, once for each match.
 */
export function useScrollToMatch(
  container: RefObject<HTMLElement | null>,
  active: Occurrence | null,
): void {
  const scrolledTo = useRef<Occurrence | null>(null);
  useLayoutEffect(() => {
    if (!active || scrolledTo.current === active) return;
    const mark = container.current?.querySelector("[data-find-active]");
    if (mark) {
      mark.scrollIntoView?.({ block: "center" });
      scrolledTo.current = active;
    }
  });
}
