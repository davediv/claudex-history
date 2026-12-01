// What the interface knows about resuming a session before it asks the core
// (US-27, D-82): whether it can be, and why not.

import type { SessionKind } from "../bridge/generated/SessionKind";
import type { SessionState } from "../bridge/generated/SessionState";
import type { Source } from "../bridge/generated/Source";
import type { Terminal } from "../bridge/generated/Terminal";
import { knownSource } from "../ui/sources";

/** A session as Resume needs to know it. */
export type Resumable = {
  source: Source;
  id: string;
  state: SessionState;
  /** Its kind, when it is known: a list row knows it, a transcript not. */
  kind?: SessionKind;
};

/** What each terminal is called in settings, in the order they are listed. */
export const TERMINAL_NAMES: Record<Terminal, string> = {
  terminal: "Terminal",
  iTerm2: "iTerm2",
  ghostty: "Ghostty",
  warp: "Warp",
};

/** The desktop app that opens sessions from `session`'s source (US-28). */
export function desktopApp(session: Pick<Resumable, "source">): string {
  const name = knownSource(session.source)?.name;
  return name === "Claude Code"
    ? "the Claude desktop app"
    : `the ${name ?? session.source} desktop app`;
}

/**
 * Why `session` cannot be resumed, as the core says it, or null when it can:
 * a session that lives only in the archive cannot be resumed by its tool
 * (D-82), and a Claude Code subagent resumes with the session that started
 * it.
 */
export function resumeBlocked(session: Resumable): string | null {
  const tool = knownSource(session.source)?.name;
  if (!tool) return `Sessions from ${session.source} cannot be resumed.`;
  if (session.state !== "sourcePresent") {
    return `Its source file is gone, so ${tool} cannot resume it: only the archive copy is left.`;
  }
  if (session.source === "claudeCode" && session.kind === "subagent") {
    return "A Claude Code subagent cannot be resumed on its own: resume the session that started it.";
  }
  return null;
}
