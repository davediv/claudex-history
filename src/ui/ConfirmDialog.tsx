import { type ReactNode, useId, useRef } from "react";

import { Button } from "./Button";
import { NoticeBanner } from "./Feedback";
import { useModal } from "./modal";

type ConfirmDialogProps = {
  title: string;
  children: ReactNode;
  /** The confirming button's label, such as "Remove". */
  confirmLabel: string;
  onConfirm: () => void;
  onCancel: () => void;
  /** While the action runs, both buttons wait. */
  busy?: boolean;
  /** Why the action failed, shown in the dialog. */
  problem?: string | null;
};

/**
 * Asks the person to confirm an action that deletes something: a modal
 * alert dialog whose safe choice, Cancel, has focus; Esc cancels.
 */
export function ConfirmDialog({
  title,
  children,
  confirmLabel,
  onConfirm,
  onCancel,
  busy = false,
  problem,
}: ConfirmDialogProps) {
  const dialog = useRef<HTMLDivElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const bodyId = useId();
  const onKeyDown = useModal(dialog, onCancel, cancel);
  return (
    <div className="modal-backdrop">
      <div
        ref={dialog}
        className="confirm"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={bodyId}
        onKeyDown={onKeyDown}
      >
        <h2 id={titleId} className="confirm__title">
          {title}
        </h2>
        <div id={bodyId} className="confirm__body">
          {children}
        </div>
        {problem && <NoticeBanner tone="error">{problem}</NoticeBanner>}
        <div className="confirm__actions">
          <Button ref={cancel} disabled={busy} onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="danger" disabled={busy} onClick={onConfirm}>
            {confirmLabel}
          </Button>
        </div>
      </div>
    </div>
  );
}
