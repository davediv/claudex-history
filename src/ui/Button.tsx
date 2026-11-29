import type { ButtonHTMLAttributes, ReactNode } from "react";

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: "secondary" | "primary" | "ghost" | "danger";
  children: ReactNode;
};

/** A text button. Secondary unless a variant says otherwise. */
export function Button({
  variant = "secondary",
  className,
  type = "button",
  ...props
}: ButtonProps) {
  const classes = ["button", `button--${variant}`, className].filter(Boolean);
  return <button type={type} className={classes.join(" ")} {...props} />;
}

type IconButtonProps = Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "children"
> & {
  /** What the button does; read out and shown as its tooltip. */
  label: string;
  icon: ReactNode;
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
      className={className ? `icon-button ${className}` : "icon-button"}
      aria-label={label}
      title={label}
      {...props}
    >
      {icon}
    </button>
  );
}
