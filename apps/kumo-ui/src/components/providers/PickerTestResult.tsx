import { AlertCircle, CheckCircle2 } from "lucide-react";
import type { ProviderTestResponse } from "../../generated";

export function PickerTestResult(props: {
  test: ProviderTestResponse | undefined;
}) {
  const currentTest = props.test;
  if (!currentTest) return null;
  return (
    <div
      className={`mx-1 mb-2 flex items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-meta ${
        currentTest.ok
          ? "bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
          : "bg-rose-500/10 text-rose-700 dark:text-rose-300"
      }`}
    >
      {currentTest.ok ? (
        <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
      ) : (
        <AlertCircle className="h-3.5 w-3.5 shrink-0" />
      )}
      <span className="truncate">
        {currentTest.ok
          ? `Connected (${currentTest.latency_ms}ms${currentTest.models_count != null ? `, ${currentTest.models_count} models` : ""})`
          : currentTest.error ?? "Connection test failed"}
      </span>
    </div>
  );
}
