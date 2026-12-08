import { useId, useRef, useState } from "react";
import { ImagePlus, RotateCcw, Shuffle, Trash2 } from "lucide-react";
import type { BotAppearance } from "../generated";
import {
  emptyAppearance,
  fileToDataUrl,
  HUE_PRESETS,
  hueToHex,
  shuffleAppearance,
} from "../lib/botAppearance";
import { GALLERY_BODIES } from "../vendor/open-bot-avatar/gallery";
import { renderAvatarSvg } from "../vendor/open-bot-avatar";
import { BotAvatar } from "./BotAvatar";

type Props = {
  botId: string;
  botName: string;
  value: BotAppearance;
  onChange: (next: BotAppearance) => void;
};

export function BotAppearanceEditor({
  botId,
  botName,
  value,
  onChange,
}: Props) {
  const fileInputId = useId();
  const fileRef = useRef<HTMLInputElement | null>(null);
  const [error, setError] = useState<string | null>(null);
  const hasPhoto = Boolean(value.image_data_url?.trim());
  const mood = value.mood === "happy" ? "happy" : "neutral";

  const setField = (patch: Partial<BotAppearance>) => {
    onChange({ ...value, ...patch });
  };

  const onPickPhoto = async (file: File | null) => {
    if (!file) return;
    setError(null);
    try {
      const dataUrl = await fileToDataUrl(file);
      setField({ image_data_url: dataUrl });
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to load image");
    }
  };

  return (
    <div className="space-y-4 rounded-2xl border border-zinc-200 dark:border-zinc-800 bg-zinc-50/60 dark:bg-zinc-950/40 p-3">
      <div className="flex items-start gap-4">
        <BotAvatar
          botId={botId}
          name={botName}
          appearance={value}
          size={88}
          live={!hasPhoto}
          className="shadow-sm"
        />
        <div className="min-w-0 flex-1 space-y-2">
          <div className="text-xs font-medium text-zinc-800 dark:text-zinc-200">
            Appearance
          </div>
          <p className="text-[11px] text-zinc-500 dark:text-zinc-400 leading-relaxed">
            Pick a body, color, and mood — or upload a photo. Automatic color
            hashes from the bot id when no swatch is chosen.
          </p>
          <div className="flex flex-wrap gap-1.5">
            <button
              type="button"
              onClick={() =>
                onChange(shuffleAppearance(botId || "draft", value))
              }
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2 py-1 text-[11px] font-medium text-zinc-700 dark:text-zinc-200 hover:border-sky-500/40"
            >
              <Shuffle className="h-3 w-3" />
              Shuffle
            </button>
            <button
              type="button"
              onClick={() => onChange(emptyAppearance())}
              className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2 py-1 text-[11px] font-medium text-zinc-700 dark:text-zinc-200 hover:border-sky-500/40"
            >
              <RotateCcw className="h-3 w-3" />
              Reset
            </button>
            <label
              htmlFor={fileInputId}
              className="inline-flex cursor-pointer items-center gap-1 rounded-lg border border-zinc-200 dark:border-zinc-700 bg-white dark:bg-zinc-900 px-2 py-1 text-[11px] font-medium text-zinc-700 dark:text-zinc-200 hover:border-sky-500/40"
            >
              <ImagePlus className="h-3 w-3" />
              {hasPhoto ? "Replace photo" : "Upload photo"}
            </label>
            <input
              id={fileInputId}
              ref={fileRef}
              type="file"
              accept="image/png,image/jpeg,image/webp,image/gif"
              className="hidden"
              onChange={(e) => {
                void onPickPhoto(e.target.files?.[0] ?? null);
                e.target.value = "";
              }}
            />
            {hasPhoto && (
              <button
                type="button"
                onClick={() => setField({ image_data_url: null })}
                className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2 py-1 text-[11px] font-medium text-rose-700 dark:text-rose-300"
              >
                <Trash2 className="h-3 w-3" />
                Remove photo
              </button>
            )}
          </div>
          {error && (
            <p className="text-[11px] text-rose-600 dark:text-rose-400">{error}</p>
          )}
        </div>
      </div>

      <div className={hasPhoto ? "opacity-45 pointer-events-none" : ""}>
        <div className="mb-1.5 text-[10px] font-semibold uppercase tracking-wide text-zinc-500">
          Body
        </div>
        <div className="grid grid-cols-5 sm:grid-cols-8 gap-1.5 max-h-44 overflow-y-auto pr-0.5">
          {GALLERY_BODIES.map((body) => {
            const selected =
              (value.body_id || "cloud") === body.id && !hasPhoto;
            const thumb = renderAvatarSvg(body, {
              color: hueToHex(value.hue ?? 205),
              mood,
              size: 40,
              reducedMotion: true,
              depth: 4,
            });
            return (
              <button
                key={body.id}
                type="button"
                title={body.name}
                disabled={hasPhoto}
                onClick={() => setField({ body_id: body.id })}
                className={`flex flex-col items-center gap-0.5 rounded-xl border p-1 transition-colors ${
                  selected
                    ? "border-sky-500/60 bg-sky-500/10"
                    : "border-zinc-200 dark:border-zinc-800 bg-white dark:bg-zinc-900 hover:border-sky-500/35"
                }`}
              >
                <span
                  className="block h-10 w-10"
                  dangerouslySetInnerHTML={{ __html: thumb }}
                />
                <span className="truncate w-full text-center text-[9px] text-zinc-500">
                  {body.name}
                </span>
              </button>
            );
          })}
        </div>
      </div>

      <div>
        <div className="mb-1.5 text-[10px] font-semibold uppercase tracking-wide text-zinc-500">
          Color
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            title="Automatic"
            onClick={() => setField({ hue: null })}
            className={`h-7 min-w-7 rounded-full border px-2 text-[10px] font-medium ${
              value.hue == null
                ? "border-sky-500 ring-2 ring-sky-500/30 text-sky-700 dark:text-sky-300"
                : "border-zinc-300 dark:border-zinc-700 text-zinc-600 dark:text-zinc-300"
            }`}
          >
            Auto
          </button>
          {HUE_PRESETS.map((hue) => {
            const hex = hueToHex(hue);
            const selected = value.hue === hue;
            return (
              <button
                key={hue}
                type="button"
                title={`Hue ${hue}`}
                aria-label={`Hue ${hue}`}
                onClick={() => setField({ hue })}
                className={`h-7 w-7 rounded-full border-2 transition-transform ${
                  selected
                    ? "scale-110 border-zinc-900 dark:border-white"
                    : "border-white/70 dark:border-zinc-900"
                }`}
                style={{ backgroundColor: hex }}
              />
            );
          })}
        </div>
      </div>

      <div>
        <div className="mb-1.5 text-[10px] font-semibold uppercase tracking-wide text-zinc-500">
          Mood
        </div>
        <div className="flex gap-1.5">
          {(["neutral", "happy"] as const).map((m) => (
            <button
              key={m}
              type="button"
              onClick={() => setField({ mood: m })}
              className={`rounded-lg border px-2.5 py-1 text-[11px] font-medium capitalize ${
                mood === m
                  ? "border-sky-500/50 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                  : "border-zinc-200 dark:border-zinc-700 text-zinc-600 dark:text-zinc-300"
              }`}
            >
              {m}
            </button>
          ))}
        </div>
      </div>

      <p className="text-[10px] text-zinc-500 dark:text-zinc-400 leading-relaxed">
        Avatar designs from{" "}
        <a
          href="https://github.com/DominikScholz/open-bot-avatar"
          target="_blank"
          rel="noreferrer"
          className="underline decoration-zinc-400/60 underline-offset-2 hover:text-sky-600 dark:hover:text-sky-400"
        >
          Open Bot Avatar
        </a>{" "}
        by Dominik Scholz (MIT).
      </p>
    </div>
  );
}
