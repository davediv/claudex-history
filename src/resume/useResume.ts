import { useEffect, useState } from "react";

import { BridgeError, useBackend } from "../bridge";
import { desktopApp, type Resumable, resumeBlocked } from "./resume";

/** What the last Resume action did, said where it was asked for. */
export type ResumeNotice = { tone: "success" | "error"; text: string };

/** How long a success stays on screen, in milliseconds. */
const SHOWN_FOR = 4_000;

/**
 * Resume and Copy command for any session (US-27, US-29), with what the last
 * one did: a session that cannot be resumed says why instead of asking the
 * core, and a refusal from the core, such as macOS's automation permission,
 * is said as the core words it.
 */
export function useResume() {
  const backend = useBackend();
  const [notice, setNotice] = useState<ResumeNotice | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (notice?.tone !== "success") return;
    const timer = setTimeout(() => setNotice(null), SHOWN_FOR);
    return () => clearTimeout(timer);
  }, [notice]);

  async function act(
    session: Resumable,
    command: "resumeSession" | "resumeCommand" | "openInDesktop",
    work: () => Promise<string>,
  ): Promise<boolean> {
    const blocked = resumeBlocked(session);
    if (blocked) {
      setNotice({ tone: "error", text: blocked });
      return false;
    }
    setBusy(true);
    setNotice(null);
    try {
      setNotice({ tone: "success", text: await work() });
      return true;
    } catch (reason) {
      setNotice({
        tone: "error",
        text: BridgeError.from(command, reason).message,
      });
      return false;
    } finally {
      setBusy(false);
    }
  }

  return {
    notice,
    busy,
    /** Opens the chosen terminal on the session; true once it did. */
    resume: (session: Resumable) =>
      act(session, "resumeSession", async () => {
        await backend.resumeSession(session.source, session.id);
        return "Resumed in your terminal.";
      }),
    /** Asks the vendor's desktop app to open it (US-28). */
    openInDesktop: (session: Resumable) =>
      act(session, "openInDesktop", async () => {
        await backend.openInDesktop(session.source, session.id);
        return `Asked ${desktopApp(session)} to open it.`;
      }),
    /** Copies the command that resumes it from any folder. */
    copyCommand: (session: Resumable) =>
      act(session, "resumeCommand", async () => {
        const command = await backend.resumeCommand(session.source, session.id);
        await navigator.clipboard.writeText(command);
        return "Copied the resume command.";
      }),
  };
}

export type ResumeActions = ReturnType<typeof useResume>;
