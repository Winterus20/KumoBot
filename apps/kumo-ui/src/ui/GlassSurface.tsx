import type { CSSProperties, ReactNode } from "react";

export type GlassVariant = "chrome" | "floating" | "control";

interface GlassSurfaceProps {
  /** chrome = rail/window frame - floating = composer/palette/modal - control = badge */
  variant?: GlassVariant;
  /** Corner radius in px; defaults to corporate card radius (10). */
  radius?: number;
  /** Kept for API compatibility; intentionally no-op to avoid visual gimmicks. */
  specular?: boolean;
  /** Kept for API compatibility; intentionally no-op to avoid visual gimmicks. */
  refraction?: boolean;
  className?: string;
  style?: CSSProperties;
  children?: ReactNode;
}

/** Grounded solid elevated surface with physical top-down lighting and depth. */
export function GlassSurface({
  variant = "floating",
  radius = 10,
  className,
  style,
  children,
}: GlassSurfaceProps) {
  const variantClass = variant === "floating" ? "" : ` glass-surface--${variant}`;
  return (
    <div
      className={`glass-surface${variantClass}${className ? ` ${className}` : ""}`}
      style={{ "--radius": `${radius}px`, ...style } as CSSProperties}
    >
      {children}
    </div>
  );
}
