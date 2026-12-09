import { Check } from "lucide-react";
import { formatContextWindow } from "../../lib/providerModels";
import type { GroupedPickerModel } from "../../lib/providerModels";

export function PickerModelOption(props: {
  item: GroupedPickerModel;
  isSelected: boolean;
  onSelect: (modelId: string) => void;
}) {
  const { item, isSelected, onSelect } = props;
  const ctxLabel = formatContextWindow(item.info.context_window);
  return (
    <button
      type="button"
      role="option"
      aria-selected={isSelected}
      title={item.info.id}
      onClick={() => onSelect(item.info.id)}
      className={`group flex w-full items-center gap-2.5 rounded-xl px-2 py-1.5 text-left transition-colors ${
        isSelected
          ? "bg-accent-soft text-ink"
          : "text-ink hover:bg-surface-raised/70"
      }`}
    >
      {/* OpenBot left circular check/radio mark */}
      <span
        aria-hidden="true"
        className={`grid h-4 w-4 shrink-0 place-items-center rounded-full border transition-colors ${
          isSelected
            ? "border-transparent bg-ink text-canvas"
            : "border-line group-hover:border-ink-muted"
        }`}
      >
        {isSelected && (
          <Check className="h-2.5 w-2.5 stroke-[3]" />
        )}
      </span>

      <span className="flex min-w-0 flex-1 items-center gap-1.5">
        <span className="truncate text-[12.5px] font-medium">
          {item.displayName}
        </span>
        {item.info.is_free && (
          <span className="shrink-0 rounded-full bg-emerald-500/12 px-1.5 py-0.2 text-meta font-medium text-emerald-700 dark:text-emerald-300">
            Free
          </span>
        )}
        {item.isDefault && (
          <span className="shrink-0 rounded-full bg-surface-raised/80 dark:bg-surface-raised px-1.5 py-0.2 text-meta font-medium text-ink-secondary">
            Default
          </span>
        )}
      </span>

      {ctxLabel && (
        <span className="shrink-0 font-mono text-meta text-ink-muted">
          {ctxLabel}
        </span>
      )}
    </button>
  );
}
