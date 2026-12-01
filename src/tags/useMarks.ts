import { useState } from "react";

import { useBackend } from "../bridge";
import type { SessionMarks } from "../bridge/generated/SessionMarks";
import type { Source } from "../bridge/generated/Source";
import { useAction } from "../ui/useAction";

/** A session as a change to its marks names it. */
type Marked = { source: Source; id: string; starred: boolean };

/** A session as the core last said it, with its marks. */
type MarkedSession = { source: Source; id: string } & SessionMarks;

/**
 * Changes to any session's star and tags (US-33, US-34), and why the last
 * one failed. Each resolves to the session's marks as the core then holds
 * them, or null when it failed; the core has every view that shows marks
 * fetch them again.
 */
export function useMarking() {
  const backend = useBackend();
  const { problem, run } = useAction();

  async function change(
    work: Promise<SessionMarks>,
  ): Promise<SessionMarks | null> {
    return (await run(work)) ?? null;
  }

  return {
    problem,
    /** Stars `session`, or takes its star away. */
    toggleStar: (session: Marked) =>
      change(backend.setStarred(session.source, session.id, !session.starred)),
    addTag: (session: Marked, tag: string) =>
      change(backend.addTag(session.source, session.id, tag)),
    removeTag: (session: Marked, tag: string) =>
      change(backend.removeTag(session.source, session.id, tag)),
  };
}

export type Marking = ReturnType<typeof useMarking>;

/**
 * A session's star and tags (US-33, US-34), from what the core last said of
 * `read`, with the changes the person makes to them and why one failed.
 * Each change resolves to whether it was made.
 */
export function useMarks(read: MarkedSession) {
  const marking = useMarking();
  // What was read stands until the person changes it, or it is read again.
  const [held, setHeld] = useState<{
    read: MarkedSession;
    marks: SessionMarks;
  }>({ read, marks: read });
  if (held.read !== read) setHeld({ read, marks: read });
  const marks = held.marks;
  const session = { source: read.source, id: read.id, starred: marks.starred };

  async function change(work: Promise<SessionMarks | null>) {
    const next = await work;
    if (next) setHeld((current) => ({ ...current, marks: next }));
    return next !== null;
  }

  return {
    marks,
    problem: marking.problem,
    toggleStar: () => change(marking.toggleStar(session)),
    addTag: (tag: string) => change(marking.addTag(session, tag)),
    removeTag: (tag: string) => change(marking.removeTag(session, tag)),
  };
}

export type Marks = ReturnType<typeof useMarks>;
