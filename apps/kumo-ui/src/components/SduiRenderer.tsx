import { useState, type FormEvent } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { CheckCircle2, LayoutGrid, Loader2, AlertCircle } from "lucide-react";
import type {
  JsonValue,
  UiActionResponse,
  UiBadgeTone,
  UiBlock,
  UiFormField,
  UiPanel,
} from "../generated";

interface SduiRendererProps {
  panels: UiPanel[];
  onDispatchAction: (
    panelId: string,
    actionId: string,
    payload: JsonValue
  ) => Promise<UiActionResponse>;
}

function assertNeverBlock(block: never): never {
  throw new Error(`Unhandled UiBlock type: ${JSON.stringify(block)}`);
}

const TONE_BADGE_CLASSES: Record<UiBadgeTone, string> = {
  neutral:
    "bg-surface-raised text-ink-secondary border-line",
  info: "bg-accent-soft text-accent border-accent/30",
  success:
    "bg-emerald-500/15 text-emerald-700 border-emerald-500/30 dark:text-emerald-300",
  warning:
    "bg-amber-500/15 text-amber-700 border-amber-500/30 dark:text-amber-300",
  danger:
    "bg-rose-500/15 text-rose-700 border-rose-500/30 dark:text-rose-300",
};

const TONE_BUTTON_CLASSES: Record<UiBadgeTone, string> = {
  neutral:
    "bg-ink text-canvas hover:opacity-90 border-line",
  info: "bg-accent text-white hover:bg-accent-strong border-accent",
  success: "bg-emerald-600 text-white hover:bg-emerald-500 border-emerald-500",
  warning: "bg-amber-600 text-white hover:bg-amber-500 border-amber-500",
  danger: "bg-rose-600 text-white hover:bg-rose-500 border-rose-500",
};

const TONE_STAT_ACCENT: Record<UiBadgeTone, string> = {
  neutral: "text-ink",
  info: "text-accent",
  success: "text-emerald-600 dark:text-emerald-400",
  warning: "text-amber-600 dark:text-amber-400",
  danger: "text-rose-600 dark:text-rose-400",
};

interface FormBlockProps {
  panelId: string;
  actionId: string;
  submitLabel: string;
  fields: UiFormField[];
  disabled: boolean;
  onSubmitAction: (actionId: string, payload: JsonValue) => Promise<void>;
}

function SduiFormBlock({
  actionId,
  submitLabel,
  fields,
  disabled,
  onSubmitAction,
}: FormBlockProps) {
  const [values, setValues] = useState<Record<string, string | boolean>>(() => {
    const initial: Record<string, string | boolean> = {};
    for (const f of fields) {
      if (f.field_type === "checkbox" || f.field_type === "boolean") {
        initial[f.name] = f.default_value === "true";
      } else {
        initial[f.name] = f.default_value ?? (f.options[0] ?? "");
      }
    }
    return initial;
  });

  const handleSubmit = (e: FormEvent) => {
    e.preventDefault();
    const payload: { [key: string]: JsonValue } = {};
    for (const f of fields) {
      const val = values[f.name];
      if (f.field_type === "number") {
        const num = Number(val);
        payload[f.name] = Number.isFinite(num) && val !== "" ? num : String(val ?? "");
      } else if (typeof val === "boolean") {
        payload[f.name] = val;
      } else {
        payload[f.name] = String(val ?? "");
      }
    }
    void onSubmitAction(actionId, payload);
  };

  return (
    <form
      onSubmit={handleSubmit}
      className="rounded-xl border border-line bg-surface-raised p-3.5 space-y-3"
    >
      {fields.map((field) => {
        const currentVal = values[field.name];
        const inputClasses =
          "w-full rounded-lg border border-line bg-surface px-3 py-1.5 text-ui text-ink placeholder:text-ink-muted focus:outline-none focus:ring-2 focus:ring-accent/40";

        if (field.field_type === "checkbox" || field.field_type === "boolean") {
          return (
            <label
              key={field.name}
              className="flex items-center gap-2.5 text-ui text-ink-secondary cursor-pointer"
            >
              <input
                type="checkbox"
                checked={Boolean(currentVal)}
                onChange={(e) =>
                  setValues((prev) => ({ ...prev, [field.name]: e.target.checked }))
                }
                className="h-4 w-4 rounded border-line text-accent focus:ring-accent"
              />
              <span className="font-medium">{field.label}</span>
              {field.required && <span className="text-rose-500">*</span>}
            </label>
          );
        }

        return (
          <div key={field.name} className="space-y-1">
            <label className="block text-meta font-medium text-ink-secondary">
              {field.label}
              {field.required && <span className="text-rose-500 ml-0.5">*</span>}
            </label>
            {field.field_type === "select" || field.options.length > 0 ? (
              <select
                required={field.required}
                value={String(currentVal ?? "")}
                onChange={(e) =>
                  setValues((prev) => ({ ...prev, [field.name]: e.target.value }))
                }
                className={inputClasses}
              >
                {field.options.map((opt) => (
                  <option key={opt} value={opt}>
                    {opt}
                  </option>
                ))}
              </select>
            ) : field.field_type === "textarea" ? (
              <textarea
                rows={3}
                required={field.required}
                placeholder={field.placeholder ?? ""}
                value={String(currentVal ?? "")}
                onChange={(e) =>
                  setValues((prev) => ({ ...prev, [field.name]: e.target.value }))
                }
                className={inputClasses}
              />
            ) : (
              <input
                type={
                  field.field_type === "number" ||
                  field.field_type === "password" ||
                  field.field_type === "email"
                    ? field.field_type
                    : "text"
                }
                required={field.required}
                placeholder={field.placeholder ?? ""}
                value={String(currentVal ?? "")}
                onChange={(e) =>
                  setValues((prev) => ({ ...prev, [field.name]: e.target.value }))
                }
                className={inputClasses}
              />
            )}
          </div>
        );
      })}
      <div className="pt-1">
        <button
          type="submit"
          disabled={disabled}
          className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3.5 py-1.5 text-ui font-medium text-white hover:bg-accent-strong disabled:opacity-50 transition-colors"
        >
          {disabled && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
          <span>{submitLabel}</span>
        </button>
      </div>
    </form>
  );
}

interface BlockNodeProps {
  panelId: string;
  block: UiBlock;
  busyActionId: string | null;
  onAction: (actionId: string, payload: JsonValue) => Promise<void>;
}

function BlockNode({
  panelId,
  block,
  busyActionId,
  onAction,
}: BlockNodeProps) {
  switch (block.type) {
    case "card":
      return (
        <div className="rounded-xl border border-line bg-surface-raised p-4 space-y-3">
          <div>
            <h4 className="text-ui font-semibold text-ink">
              {block.title}
            </h4>
            {block.subtitle && (
              <p className="text-meta text-ink-muted mt-0.5">
                {block.subtitle}
              </p>
            )}
          </div>
          <div className="space-y-2.5">
            {block.children.map((child, idx) => (
              <BlockNode
                key={idx}
                panelId={panelId}
                block={child}
                busyActionId={busyActionId}
                onAction={onAction}
              />
            ))}
          </div>
        </div>
      );

    case "stat": {
      const tone: UiBadgeTone = block.tone ?? "neutral";
      return (
        <div className="rounded-lg border border-line bg-surface px-3.5 py-2.5">
          <div className="text-meta font-medium text-ink-muted">
            {block.label}
          </div>
          <div className={`text-lg font-semibold tracking-tight mt-0.5 ${TONE_STAT_ACCENT[tone]}`}>
            {block.value}
          </div>
          {block.hint && (
            <div className="text-meta text-ink-muted mt-0.5">
              {block.hint}
            </div>
          )}
        </div>
      );
    }

    case "list": {
      const Tag = block.ordered ? "ol" : "ul";
      return (
        <Tag
          className={`space-y-1 text-ui text-ink-secondary pl-5 ${
            block.ordered ? "list-decimal" : "list-disc"
          }`}
        >
          {block.items.map((item, idx) => (
            <li key={idx}>{item}</li>
          ))}
        </Tag>
      );
    }

    case "table":
      return (
        <div className="overflow-x-auto rounded-lg border border-line">
          <table className="w-full border-collapse text-left text-ui">
            <thead className="bg-surface-raised text-ink-secondary">
              <tr>
                {block.headers.map((header, idx) => (
                  <th
                    key={idx}
                    className="px-3 py-2 font-semibold border-b border-line whitespace-nowrap"
                  >
                    {header}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody className="divide-y divide-line bg-surface">
              {block.rows.map((row, rowIdx) => (
                <tr key={rowIdx}>
                  {row.map((cell, cellIdx) => (
                    <td
                      key={cellIdx}
                      className="px-3 py-2 text-ink-secondary whitespace-nowrap"
                    >
                      {cell}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );

    case "markdown":
      return (
        <div className="kumo-markdown text-ui leading-relaxed text-ink-secondary">
          <ReactMarkdown remarkPlugins={[remarkGfm]}>
            {block.content}
          </ReactMarkdown>
        </div>
      );

    case "form":
      return (
        <SduiFormBlock
          panelId={panelId}
          actionId={block.action_id}
          submitLabel={block.submit_label}
          fields={block.fields}
          disabled={busyActionId === block.action_id}
          onSubmitAction={onAction}
        />
      );

    case "button": {
      const tone: UiBadgeTone = block.tone ?? "neutral";
      const isBusy = busyActionId === block.action_id;
      return (
        <button
          type="button"
          disabled={isBusy}
          onClick={() => void onAction(block.action_id, block.payload ?? {})}
          className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-ui font-medium transition-colors disabled:opacity-50 ${TONE_BUTTON_CLASSES[tone]}`}
        >
          {isBusy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
          <span>{block.label}</span>
        </button>
      );
    }

    case "badge":
      return (
        <span
          className={`inline-flex items-center rounded-full border px-2.5 py-0.5 text-meta font-medium ${TONE_BADGE_CLASSES[block.tone]}`}
        >
          {block.label}
        </span>
      );

    default:
      return assertNeverBlock(block);
  }
}

export function SduiRenderer({ panels, onDispatchAction }: SduiRendererProps) {
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [feedbackByPanel, setFeedbackByPanel] = useState<
    Record<string, { ok: boolean; text: string }>
  >({});

  const handlePanelAction = async (
    panelId: string,
    actionId: string,
    payload: JsonValue
  ) => {
    const key = `${panelId}:${actionId}`;
    setBusyKey(key);
    try {
      const res = await onDispatchAction(panelId, actionId, payload);
      setFeedbackByPanel((prev) => ({
        ...prev,
        [panelId]: {
          ok: res.ok,
          text: res.message ?? (res.ok ? "Action completed" : "Action failed"),
        },
      }));
    } catch (err) {
      setFeedbackByPanel((prev) => ({
        ...prev,
        [panelId]: {
          ok: false,
          text: err instanceof Error ? err.message : "Action failed",
        },
      }));
    } finally {
      setBusyKey(null);
    }
  };

  if (panels.length === 0) {
    return (
      <div className="p-6 max-w-4xl mx-auto">
        <div className="rounded-card border border-dashed border-line p-10 text-center">
          <LayoutGrid className="h-8 w-8 mx-auto text-ink-muted mb-3" />
          <h2 className="text-sm font-semibold text-ink">
            No Server-Driven UI panels registered
          </h2>
          <p className="text-ui text-ink-muted mt-1">
            Luau plugins that call <code>kumo.ui.register_panel(...)</code> will
            appear here automatically across desktop, web, and mobile.
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="p-4 sm:p-6 max-w-6xl mx-auto space-y-5">
      <div>
        <h2 className="text-base font-semibold tracking-tight text-ink">
          Plugin UI Panels (Server-Driven UI)
        </h2>
        <p className="text-ui text-ink-muted mt-0.5">
          Declarative <code>kumo.ui</code> panels synchronized from <code>kumod</code>.
        </p>
      </div>

      <div className="rounded-card border border-line bg-surface divide-y divide-line overflow-hidden">
        {panels.map((panel) => {
          const feedback = feedbackByPanel[panel.id];
          const busyActionId =
            busyKey && busyKey.startsWith(`${panel.id}:`)
              ? busyKey.slice(panel.id.length + 1)
              : null;

          return (
            <section
              key={panel.id}
              className="p-4 sm:p-5 space-y-4"
            >
              <div className="flex items-start justify-between gap-3 border-b border-line pb-3">
                <div className="min-w-0">
                  <h3 className="text-sm font-semibold text-ink truncate">
                    {panel.title}
                  </h3>
                  <div className="flex items-center gap-2 mt-1 text-meta font-mono text-ink-muted">
                    <span>{panel.plugin_id}</span>
                    <span>·</span>
                    <span>{panel.id}</span>
                  </div>
                </div>
                <span className="shrink-0 rounded-md bg-surface-raised px-2 py-0.5 text-meta font-mono text-ink-secondary">
                  {panel.blocks.length} blocks
                </span>
              </div>

              {feedback && (
                <div
                  className={`flex items-center gap-2 rounded-lg border px-3 py-2 text-ui ${
                    feedback.ok
                      ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-700 dark:text-emerald-300"
                      : "bg-rose-500/10 border-rose-500/30 text-rose-700 dark:text-rose-300"
                  }`}
                >
                  {feedback.ok ? (
                    <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
                  ) : (
                    <AlertCircle className="h-3.5 w-3.5 shrink-0" />
                  )}
                  <span className="truncate">{feedback.text}</span>
                </div>
              )}

              <div className="space-y-3">
                {panel.blocks.map((block, idx) => (
                  <BlockNode
                    key={idx}
                    panelId={panel.id}
                    block={block}
                    busyActionId={busyActionId}
                    onAction={(actionId, payload) =>
                      handlePanelAction(panel.id, actionId, payload)
                    }
                  />
                ))}
              </div>
            </section>
          );
        })}
      </div>
    </div>
  );
}
