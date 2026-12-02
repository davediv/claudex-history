import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";

import { cx } from "./cx";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "secondary" | "primary" | "ghost" | "danger";
  /**
   * Whether what it started is still running: it looks disabled and says
   * so, and a press does nothing. It stays enabled, so the focus stays on
   * it, where a disabled button would drop it out of a dialog.
   */
  busy?: boolean;
  children: ReactNode;
  ref?: Ref<HTMLButtonElement>;
};

/** A text button. Secondary unless a variant says otherwise. */
export function Button({
  variant = "secondary",
  busy = false,
  className,
  type = "button",
  onClick,
  "aria-disabled": ariaDisabled,
  ...props
}: ButtonProps) {
  return (
    <button
      type={type}
      className={cx("button", `button--${variant}`, className)}
      aria-disabled={busy || ariaDisabled || undefined}
      onClick={(event) => {
        if (busy) event.preventDefault();
        else onClick?.(event);
      }}
      {...props}
    />
  );
}

type IconButtonProps = Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "children"
> & {
  /** What the button does; read out and shown as its tooltip. */
  label: string;
  icon: ReactNode;
  /** Whether what it started is still running, as for Button. */
  busy?: boolean;
  ref?: Ref<HTMLButtonElement>;
};

/** A button showing only an icon, named by `label`. */
export function IconButton({
  label,
  icon,
  busy = false,
  className,
  type = "button",
  onClick,
  "aria-disabled": ariaDisabled,
  ...props
}: IconButtonProps) {
  return (
    <button
      type={type}
      className={cx("icon-button", className)}
      aria-label={label}
      title={label}
      aria-disabled={busy || ariaDisabled || undefined}
      onClick={(event) => {
        if (busy) event.preventDefault();
        else onClick?.(event);
      }}
      {...props}
    >
      {icon}
    </button>
  );
}
