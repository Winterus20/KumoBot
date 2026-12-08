import { useEffect, useMemo, useRef } from "react";
import type { BotAppearance } from "../generated";
import {
  appearanceTintStyle,
  resolveBody,
  resolveBodyColor,
  resolveMood,
} from "../lib/botAppearance";
import { renderAvatarSvg } from "../vendor/open-bot-avatar";
import { mountAvatar, type MountedAvatar } from "../vendor/open-bot-avatar/dom";

export type BotAvatarProps = {
  botId: string;
  name?: string;
  appearance?: BotAppearance | null;
  size?: number;
  /** Live canvas preview (editor). Lists/bubbles stay on still SVG. */
  live?: boolean;
  className?: string;
};

/**
 * Bot face for lists, chat bubbles, and the appearance editor preview.
 * Still SVG by default; set `live` for an interactive Open Bot Avatar canvas.
 */
export function BotAvatar({
  botId,
  name,
  appearance,
  size = 28,
  live = false,
  className = "",
}: BotAvatarProps) {
  const photo = appearance?.image_data_url?.trim() || null;
  const tint = appearanceTintStyle(appearance, botId);
  const definition = useMemo(() => resolveBody(appearance), [appearance]);
  const color = useMemo(
    () => resolveBodyColor(appearance, botId),
    [appearance, botId],
  );
  const mood = resolveMood(appearance);
  const hostRef = useRef<HTMLDivElement | null>(null);
  const mountedRef = useRef<MountedAvatar | null>(null);

  const stillSvg = useMemo(() => {
    if (photo || live) return null;
    return renderAvatarSvg(definition, {
      color,
      mood,
      size,
      reducedMotion: true,
      depth: 5,
    });
  }, [photo, live, definition, color, mood, size]);

  useEffect(() => {
    if (!live || photo || !hostRef.current) {
      mountedRef.current?.destroy();
      mountedRef.current = null;
      return;
    }
    mountedRef.current?.destroy();
    mountedRef.current = mountAvatar(hostRef.current, {
      definition,
      color,
      mood,
      followPointer: true,
      label: name ?? definition.name,
    });
    return () => {
      mountedRef.current?.destroy();
      mountedRef.current = null;
    };
  }, [live, photo, definition, color, mood, name]);

  useEffect(() => {
    if (!mountedRef.current) return;
    mountedRef.current.update({ color, mood, definition });
  }, [color, mood, definition]);

  if (photo) {
    return (
      <span
        className={`inline-flex shrink-0 overflow-hidden rounded-xl border ${className}`}
        style={{
          width: size,
          height: size,
          borderColor: tint.borderColor,
          backgroundColor: tint.backgroundColor,
        }}
        title={name}
      >
        <img
          src={photo}
          alt={name ? `${name} avatar` : "Bot avatar"}
          className="h-full w-full object-cover"
          draggable={false}
        />
      </span>
    );
  }

  if (live) {
    return (
      <div
        ref={hostRef}
        className={`inline-flex shrink-0 overflow-hidden rounded-2xl ${className}`}
        style={{ width: size, height: size }}
        aria-label={name ?? definition.name}
      />
    );
  }

  return (
    <span
      className={`inline-flex shrink-0 items-center justify-center overflow-hidden rounded-xl border ${className}`}
      style={{
        width: size,
        height: size,
        borderColor: tint.borderColor,
        backgroundColor: tint.backgroundColor,
      }}
      title={name}
      dangerouslySetInnerHTML={stillSvg ? { __html: stillSvg } : undefined}
    />
  );
}
