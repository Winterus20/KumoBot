import type { ButtonHTMLAttributes } from "react";

export type ButtonVariant = "primary" | "tonal" | "ghost";

export type ButtonSize = 24 | 28 | 32 | 36 | 40;

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  /** Square icon-only button; pass a 16px lucide icon as the only child. */
  iconOnly?: boolean;
}

const SIZE_CLASSES: Record<ButtonSize, string> = {
  24: "h-6 px-2 gap-1 text-meta",
  28: "h-7 px-2.5 gap-1.5 text-ui",
  32: "h-8 px-3 gap-1.5 text-ui",
  36: "h-9 px-3.5 gap-1.5 text-ui",
  40: "h-10 px-4 gap-2 text-body",
};

const ICON_ONLY_CLASSES: Record<ButtonSize, string> = {
  24: "h-6 w-6",
  28: "h-7 w-7",
  32: "h-8 w-8",
  36: "h-9 w-9",
  40: "h-10 w-10",
};

const VARIANT_CLASSES: Record<ButtonVariant, string> = {
  primary:
    "bg-accent text-accent-ink font-semibold shadow-[inset_0_1px_0_rgba(255,255,255,0.28),0_1px_2px_rgba(0,0,0,0.35)] hover:bg-accent-strong active:translate-y-[0.5px]",
  tonal:
    "border border-line-strong bg-surface-raised text-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.06),0_1px_2px_rgba(0,0,0,0.28)] hover:bg-surface-hover",
  ghost: "text-ink-secondary hover:bg-white/[0.06] hover:text-ink",
};

const FOCUS_CLASSES =
  "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/60";

export function Button({
  variant = "primary",
  size = 32,
  iconOnly = false,
  className,
  type = "button",
  children,
  ...rest
}: ButtonProps) {
  const classes = [
    "inline-flex shrink-0 select-none items-center justify-center whitespace-nowrap rounded-button font-medium transition-all duration-[140ms] disabled:pointer-events-none disabled:opacity-45",
    FOCUS_CLASSES,
    iconOnly ? ICON_ONLY_CLASSES[size] : SIZE_CLASSES[size],
    VARIANT_CLASSES[variant],
    className,
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <button type={type} className={classes} {...rest}>
      {children}
    </button>
  );
}
