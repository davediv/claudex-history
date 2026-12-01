import type { ReactNode } from "react";

import { cx } from "./cx";
import { CloseIcon } from "./icons";

type ChipProps = {
  children: ReactNode;
  icon?: ReactNode;
  /** Makes the chip a button. */
  onClick?: () => void;
  /** For a filter chip: whether it is on. */
  pressed?: boolean;
  /** For a chip that opens content in place: whether it is open. */
  expanded?: boolean;
  /** Its accessible name, when the visible text is not enough. */
  label?: string;
  title?: string;
  /**
   * Makes the chip removable: a close button after its text, which calls
   * this. It cannot also be a button.
   */
  onRemove?: () => void;
  /**
   * The close button's name, such as "Remove tag keep": "Remove" and the
   * chip's text when that is a string.
   */
  removeLabel?: string;
  /** Its own class, beside the chip's, for a chip that looks its own. */
  className?: string;
};

/**
 * A compact monospace tag: a tool call, a filter or a label. With `onClick`
 * it is a button that can announce `pressed` or `expanded`; with `onRemove`
 * it has a button that takes it away.
 */
export function Chip({
  children,
  icon,
  onClick,
  pressed,
  expanded,
  label,
  title,
  onRemove,
  removeLabel,
  className,
}: ChipProps) {
  const content = (
    <>
      {icon}
      <span className="chip__label">{children}</span>
    </>
  );
  if (onRemove) {
    const named =
      removeLabel ?? `Remove ${typeof children === "string" ? children : ""}`;
    return (
      <span className={cx("chip", "chip--removable", className)} title={title}>
        {content}
        <button
          type="button"
          className="chip__remove"
          aria-label={named.trim()}
          title={named.trim()}
          onClick={onRemove}
        >
          <CloseIcon />
        </button>
      </span>
    );
  }
  if (!onClick) {
    // A plain span cannot carry aria-label, so a label is read out instead
    // of the visible text.
    return (
      <span className={cx("chip", className)} title={title}>
        {label ? (
          <>
            <span className="visually-hidden">{label}</span>
            <span aria-hidden="true">{content}</span>
          </>
        ) : (
          content
        )}
      </span>
    );
  }
  return (
    <button
      type="button"
      className={cx("chip", className)}
      onClick={onClick}
      aria-pressed={pressed}
      aria-expanded={expanded}
      aria-label={label}
      title={title}
    >
      {content}
    </button>
  );
}
