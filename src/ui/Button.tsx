import type { ButtonHTMLAttributes, ReactNode, Ref } from "react";

import { cx } from "./cx";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "secondary" | "primary" | "ghost" | "danger";
  children: ReactNode;
  ref?: Ref<HTMLButtonElement>;
};

/** A text button. Secondary unless a variant says otherwise. */
export function Button({
  variant = "secondary",
  className,
  type = "button",
  ...props
}: ButtonProps) {
  return (
    <button
      type={type}
      className={cx("button", `button--${variant}`, className)}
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
  ref?: Ref<HTMLButtonElement>;
};

/** A button showing only an icon, named by `label`. */
export function IconButton({
  label,
  icon,
  className,
  type = "button",
  ...props
}: IconButtonProps) {
  return (
    <button
      type={type}
      className={cx("icon-button", className)}
      aria-label={label}
      title={label}
      {...props}
    >
      {icon}
    </button>
  );
}
