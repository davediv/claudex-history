import { useRef, useState } from "react";

import { Button, IconButton } from "../ui/Button";
import { ContextMenu } from "../ui/ContextMenu";
import { ChevronDownIcon } from "../ui/icons";
import { type Resumable, resumeBlocked } from "./resume";
import type { ResumeActions } from "./useResume";
import "./resume.css";

type ResumeButtonProps = {
  session: Resumable;
  actions: ResumeActions;
};

/**
 * Resume, which opens the chosen terminal on the session (US-27), and the
 * menu beside it, which opens it in the vendor's desktop app (US-28) or
 * copies the command that resumes it from anywhere (US-29). A session that cannot be resumed keeps both reachable, so they
 * say why (D-82).
 */
export function ResumeButton({ session, actions }: ResumeButtonProps) {
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const more = useRef<HTMLButtonElement>(null);
  const blocked = resumeBlocked(session);

  function openMenu() {
    const box = more.current?.getBoundingClientRect();
    if (box) setMenu({ x: box.left, y: box.bottom + 4 });
  }

  return (
    <span className="resume" role="group" aria-label="Resume">
      <Button
        className="resume__main"
        aria-disabled={blocked ? true : undefined}
        aria-keyshortcuts="Meta+Enter"
        title={blocked ?? "Resume in your terminal"}
        disabled={actions.busy}
        onClick={() => void actions.resume(session)}
      >
        Resume
      </Button>
      <IconButton
        ref={more}
        className="resume__more"
        label="More ways to resume"
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        icon={<ChevronDownIcon />}
        disabled={actions.busy}
        onClick={openMenu}
      />
      {menu && (
        <ContextMenu
          at={menu}
          label="More ways to resume"
          items={[
            {
              label: "Open in desktop app",
              disabled: blocked,
              onSelect: () => void actions.openInDesktop(session),
            },
            {
              label: "Copy command",
              disabled: blocked,
              onSelect: () => void actions.copyCommand(session),
            },
          ]}
          onClose={() => {
            setMenu(null);
            more.current?.focus();
          }}
        />
      )}
    </span>
  );
}

/**
 * What the last Resume action did, or why the session cannot be resumed:
 * shown beside the controls that asked.
 */
export function ResumeMessage({
  session,
  actions,
}: {
  session: Resumable | null;
  actions: ResumeActions;
}) {
  const blocked = session && resumeBlocked(session);
  const { notice } = actions;
  if (notice) {
    return (
      <p
        className={`resume-message resume-message--${notice.tone}`}
        role={notice.tone === "error" ? "alert" : "status"}
      >
        {notice.text}
      </p>
    );
  }
  if (!blocked) return null;
  return <p className="resume-message">Resume is off. {blocked}</p>;
}
