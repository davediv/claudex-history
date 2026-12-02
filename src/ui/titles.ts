import type { SessionRow } from "../bridge/generated/SessionRow";
import { plural } from "./plural";
import { sourceName } from "./sources";
import { spokenAgo } from "./time";

/** A session's title as the interface shows it, for one without a title too. */
export function sessionTitle(session: { title: string | null }): string {
  return session.title ?? "Untitled session";
}

/** Where a session was: its project, else its folder's name, if either. */
export function sessionPlace(
  session: Pick<SessionRow, "project" | "folder">,
): string | null {
  if (session.project) return session.project;
  return session.folder
    ? (session.folder.split("/").filter(Boolean).pop() ?? session.folder)
    : null;
}

/**
 * What a row naming `session` says to a screen reader, in the order it is
 * read: its title, source, project and how long ago it was active, then
 * whether it is starred, its branch, subagents and tags, and whether its
 * file is gone (D-90). The row's own short forms ("3h", a badge's "CC")
 * read badly aloud.
 */
export function sessionLabel(session: SessionRow, now?: number): string {
  return [
    sessionTitle(session),
    sourceName(session.source),
    sessionPlace(session),
    session.lastActive && spokenAgo(session.lastActive, now),
    session.starred && "starred",
    session.branch && `branch ${session.branch}`,
    session.subagents > 0 && plural(session.subagents, "subagent"),
    session.tags.length > 0 && `tagged ${session.tags.join(", ")}`,
    session.state === "sourceDeleted" && "source deleted",
  ]
    .filter(Boolean)
    .join(", ");
}
