import { type ReactNode, useRef } from "react";

import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { NoticeBanner } from "./Feedback";
import { useAction } from "./useAction";

type ConfirmDialogProps = {
  title: string;
  children: ReactNode;
  /** The confirming button's label, such as "Remove". */
  confirmLabel: string;
  /**
   * The action. While it runs both buttons wait; if it fails, its reason is
   * shown and the person can try again or cancel.
   */
  onConfirm: () => Promise<unknown>;
  onCancel: () => void;
  /** Whether confirming waits on something, such as a count to show. */
  confirmDisabled?: boolean;
  /** Why something the dialog shows could not be had, such as a count. */
  problem?: string | null;
};

/**
 * Asks the person to confirm an action that deletes something: a modal
 * alert dialog whose safe choice, Cancel, has focus; Esc cancels, and a
 * click outside it does nothing.
 */
export function ConfirmDialog({
  title,
  children,
  confirmLabel,
  onConfirm,
  onCancel,
  confirmDisabled = false,
  problem,
}: ConfirmDialogProps) {
  const action = useAction();
  const busy = action.busy;
  const shownProblem = action.problem ?? problem;
  const cancel = useRef<HTMLButtonElement>(null);
  return (
    <Dialog
      role="alertdialog"
      title={title}
      initialFocus={cancel}
      dismissOnBackdrop={false}
      onClose={onCancel}
      notices={
        shownProblem && <NoticeBanner tone="error">{shownProblem}</NoticeBanner>
      }
      actions={
        <>
          <Button ref={cancel} disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button
            variant="danger"
            disabled={busy || confirmDisabled}
            onClick={() => void action.run(onConfirm())}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      {children}
    </Dialog>
  );
}
