import { useState } from "react";

import { BridgeError, useBackend } from "../bridge";
import type { SessionMarks } from "../bridge/generated/SessionMarks";
import type { Source } from "../bridge/generated/Source";
import { marksChanged } from "./marks";

/**
 * A session's star and tags (US-33, US-34), from what the core last said,
 * with the changes the person makes to them and why one failed.
 */
export function useMarks(source: Source, id: string, read: SessionMarks) {
  const backend = useBackend();
  // What was read stands until the person changes it, or it is read again.
  const [held, setHeld] = useState({ read, marks: read });
  if (held.read !== read) setHeld({ read, marks: read });
  const marks = held.marks;
  const [problem, setProblem] = useState<string | null>(null);

  async function change(
    command: "setStarred" | "addTag" | "removeTag",
    work: () => Promise<SessionMarks>,
  ): Promise<boolean> {
    try {
      const next = await work();
      setHeld((current) => ({ ...current, marks: next }));
      setProblem(null);
      marksChanged();
      return true;
    } catch (reason) {
      setProblem(BridgeError.from(command, reason).message);
      return false;
    }
  }

  return {
    marks,
    problem,
    toggleStar: () =>
      change("setStarred", () =>
        backend.setStarred(source, id, !marks.starred),
      ),
    addTag: (tag: string) =>
      change("addTag", () => backend.addTag(source, id, tag)),
    removeTag: (tag: string) =>
      change("removeTag", () => backend.removeTag(source, id, tag)),
  };
}

export type Marks = ReturnType<typeof useMarks>;
