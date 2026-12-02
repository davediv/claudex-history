import { ariaKeys } from "../shortcuts/registry";
import { Button, IconButton } from "../ui/Button";
import { ContextMenu } from "../ui/ContextMenu";
import { ChevronDownIcon } from "../ui/icons";
import { useMenuButton } from "../ui/menu";
import { type Resumable, resumeMenuItems } from "./resume";
import type { ResumeActions } from "./useResume";
import "./resume.css";

type ResumeButtonProps = {
  session: Resumable;
  actions: ResumeActions;
};

/**
 * Resume, which opens the chosen terminal on the session (US-27), and the
 * menu beside it, which opens it in the vendor's desktop app (US-28) or
 * copies the command that resumes it from anywhere (US-29). A session that
 * cannot be resumed keeps both reachable, so they say why (D-82).
 */
export function ResumeButton({ session, actions }: ResumeButtonProps) {
  const { menu, toggle, close, opener } = useMenuButton();
  const blocked = session.resumeBlocked;

  return (
    <span className="resume" role="group" aria-label="Resume">
      <Button
        className="resume__main"
        aria-disabled={blocked ? true : undefined}
        aria-keyshortcuts={ariaKeys("resume")}
        title={blocked ?? "Resume in your terminal"}
        busy={actions.busy}
        onClick={() => void actions.resume(session)}
      >
        Resume
      </Button>
      <IconButton
        ref={opener}
        className="resume__more"
        label="More ways to resume"
        aria-haspopup="menu"
        aria-expanded={menu !== null}
        icon={<ChevronDownIcon />}
        busy={actions.busy}
        onClick={toggle}
      />
      {menu && (
        <ContextMenu
          at={menu}
          label="More ways to resume"
          items={resumeMenuItems(session, actions, "button")}
          onClose={close}
          opener={opener}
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
  const blocked = session?.resumeBlocked;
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
