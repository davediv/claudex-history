import { useBackend } from "../bridge";
import { copyText } from "../ui/clipboard";
import { useAction } from "../ui/useAction";
import { useTransient } from "../ui/useTransient";
import type { Resumable } from "./resume";

/** What the last Resume action did, said where it was asked for. */
export type ResumeNotice = { tone: "success" | "error"; text: string };

/** How long a success stays on screen, in milliseconds. */
const SHOWN_FOR = 4_000;

/**
 * Resume, Open in desktop app and Copy command for any session (US-27,
 * US-28, US-29), with what the last one did: a session that cannot be
 * resumed says why instead of asking the core, and a refusal from the core,
 * such as macOS's automation permission, is said as the core words it.
 */
export function useResume() {
  const backend = useBackend();
  const { busy, problem, setProblem, run } = useAction();
  const [done, showDone] = useTransient<string>(SHOWN_FOR);
  const notice: ResumeNotice | null = problem
    ? { tone: "error", text: problem }
    : done
      ? { tone: "success", text: done }
      : null;

  /** Runs `work` on `session`, unless it cannot be; true once it did. */
  async function act(
    session: Resumable,
    work: () => Promise<string>,
  ): Promise<boolean> {
    showDone(null);
    if (session.resumeBlocked) {
      setProblem(session.resumeBlocked);
      return false;
    }
    const said = await run(work());
    if (said === undefined) return false;
    showDone(said);
    return true;
  }

  return {
    notice,
    busy,
    /** Opens the chosen terminal on the session; true once it did. */
    resume: (session: Resumable) =>
      act(session, async () => {
        await backend.resumeSession(session.source, session.id);
        return "Resumed in your terminal.";
      }),
    /** Asks the vendor's desktop app to open it (US-28). */
    openInDesktop: (session: Resumable) =>
      act(session, () => backend.openInDesktop(session.source, session.id)),
    /** Copies the command that resumes it from any folder. */
    copyCommand: (session: Resumable) =>
      act(session, async () => {
        const command = await backend.resumeCommand(session.source, session.id);
        await copyText(command);
        return "Copied the resume command.";
      }),
    /** Takes away what the last action said. */
    clear: () => {
      setProblem(null);
      showDone(null);
    },
  };
}

export type ResumeActions = ReturnType<typeof useResume>;
