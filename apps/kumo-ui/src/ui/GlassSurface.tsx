import {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent,
  type ReactNode,
} from "react";
import {
  REFRACTION_DISPLACEMENT_SCALE,
  REFRACTION_FILTER_ID,
  buildRoundedRectDisplacementMap,
  supportsBackdropRefraction,
  type RefractionMap,
} from "./glassRefraction";

export type GlassVariant = "chrome" | "floating" | "control";

interface GlassSurfaceProps {
  /** chrome = rail/window frame - floating = composer/palette/modal - control = send/badge */
  variant?: GlassVariant;
  /** Corner radius in px; defaults to the plan's card radius (14). */
  radius?: number;
  /** Pointer-following specular highlight (Faz 4; composer hero only). */
  specular?: boolean;
  /** Chromium-only SVG edge refraction (Faz 4; composer hero only). */
  refraction?: boolean;
  className?: string;
  style?: CSSProperties;
  children?: ReactNode;
}

/** CSS-only Liquid Glass surface (see ui/glass.css for the recipe). */
export function GlassSurface({
  variant = "floating",
  radius = 14,
  specular = false,
  refraction = false,
  className,
  style,
  children,
}: GlassSurfaceProps) {
  const surfaceRef = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<RefractionMap | null>(null);
  const refractionActive = refraction && supportsBackdropRefraction();

  // Static displacement map: rebuilt only when the surface size changes.
  useEffect(() => {
    if (!refractionActive) return;
    const el = surfaceRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    let frame = 0;
    const update = () => {
      frame = 0;
      const rect = el.getBoundingClientRect();
      if (rect.width < 2 || rect.height < 2) return;
      setMap(buildRoundedRectDisplacementMap(rect.width, rect.height, radius));
    };
    const schedule = () => {
      if (frame === 0) frame = window.requestAnimationFrame(update);
    };
    const observer = new ResizeObserver(schedule);
    observer.observe(el);
    schedule();
    return () => {
      observer.disconnect();
      if (frame !== 0) window.cancelAnimationFrame(frame);
    };
  }, [refractionActive, radius]);

  // Pointer specular feeds CSS custom properties directly; React never
  // re-renders while the pointer moves.
  const handlePointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const el = surfaceRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    el.style.setProperty("--pointer-x", `${event.clientX - rect.left}px`);
    el.style.setProperty("--pointer-y", `${event.clientY - rect.top}px`);
    el.style.setProperty("--specular-on", "1");
  };

  const handlePointerLeave = () => {
    surfaceRef.current?.style.setProperty("--specular-on", "0");
  };

  const variantClass = variant === "floating" ? "" : ` glass-surface--${variant}`;
  const modifierClass = `${specular ? " glass-surface--specular" : ""}${refractionActive ? " glass-refraction" : ""}`;
  return (
    <div
      ref={surfaceRef}
      className={`glass-surface${variantClass}${modifierClass}${className ? ` ${className}` : ""}`}
      style={{ "--radius": `${radius}px`, ...style } as CSSProperties}
      onPointerMove={specular ? handlePointerMove : undefined}
      onPointerLeave={specular ? handlePointerLeave : undefined}
    >
      {refractionActive && map && (
        <svg
          aria-hidden="true"
          width="0"
          height="0"
          style={{ position: "absolute", width: 0, height: 0 }}
        >
          <defs>
            <filter
              id={REFRACTION_FILTER_ID}
              x="0"
              y="0"
              width="100%"
              height="100%"
              colorInterpolationFilters="sRGB"
            >
              <feImage href={map.href} preserveAspectRatio="none" result="map" />
              <feDisplacementMap
                in="SourceGraphic"
                in2="map"
                scale={REFRACTION_DISPLACEMENT_SCALE}
                xChannelSelector="R"
                yChannelSelector="G"
              />
            </filter>
          </defs>
        </svg>
      )}
      {children}
    </div>
  );
}
