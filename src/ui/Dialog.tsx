import { type ReactNode, type RefObject, useId, useRef } from "react";

import { cx } from "./cx";
import { useModal } from "./modal";

type DialogProps = {
  title: ReactNode;
  /** Its own class, beside the dialog's. */
  className?: string;
  /** What it says and asks. */
  children: ReactNode;
  /** What shows between its body and its actions, such as what one did. */
  notices?: ReactNode;
  /** Its buttons, along its foot. */
  actions: ReactNode;
  onClose: () => void;
  /** While something it started runs, a click outside does not close it. */
  busy?: boolean;
  /**
   * An alert dialog asks about something that matters, such as deleting:
   * its body describes it, read out as it opens. A dialog otherwise.
   */
  role?: "dialog" | "alertdialog";
  /** What takes focus as it opens: its first stop when not given. */
  initialFocus?: RefObject<HTMLElement | null>;
  /** Whether a click outside it closes it, as it does unless told not to. */
  dismissOnBackdrop?: boolean;
};

/**
 * A modal dialog over the window: a title, a body, and actions along its
 * foot. The registry's `close` shortcut or a click outside it closes it;
 * focus moves in as it opens and back as it closes, and moving from
 * control to control stays within it.
 */
export function Dialog({
  title,
  className,
  children,
  notices,
  actions,
  onClose,
  busy = false,
  role = "dialog",
  initialFocus,
  dismissOnBackdrop = true,
}: DialogProps) {
  const dialog = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const bodyId = useId();
  const onKeyDown = useModal(dialog, onClose, initialFocus);
  return (
    <div
      className="modal-backdrop"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return;
        if (dismissOnBackdrop && !busy) onClose();
      }}
    >
      <div
        ref={dialog}
        className={cx("confirm", className)}
        role={role}
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={role === "alertdialog" ? bodyId : undefined}
        onKeyDown={onKeyDown}
      >
        <h2 id={titleId} className="confirm__title">
          {title}
        </h2>
        <div id={bodyId} className="confirm__body">
          {children}
        </div>
        {notices}
        <div className="confirm__actions">{actions}</div>
      </div>
    </div>
  );
}
