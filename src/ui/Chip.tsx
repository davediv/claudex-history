import type { ReactNode } from "react";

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
};

/**
 * A compact monospace tag: a tool call, a filter or a label. With `onClick`
 * it is a button that can announce `pressed` or `expanded`.
 */
export function Chip({
  children,
  icon,
  onClick,
  pressed,
  expanded,
  label,
  title,
}: ChipProps) {
  const content = (
    <>
      {icon}
      <span className="chip__label">{children}</span>
    </>
  );
  if (!onClick) {
    return (
      <span className="chip" aria-label={label} title={title}>
        {content}
      </span>
    );
  }
  return (
    <button
      type="button"
      className="chip"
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
