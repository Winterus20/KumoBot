import type { Dispatch, FormEvent, SetStateAction } from "react";
import {
  CheckCircle2,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Shield,
} from "lucide-react";
import type { VaultKeyEntry } from "../../generated";

export function VaultSection(props: {
  vaultKeys: VaultKeyEntry[];
  vaultMessage: string | null;
  vaultKeyName: string;
  setVaultKeyName: Dispatch<SetStateAction<string>>;
  vaultProviderHint: string;
  setVaultProviderHint: Dispatch<SetStateAction<string>>;
  vaultSecretInput: string;
  setVaultSecretInput: Dispatch<SetStateAction<string>>;
  showTypingSecret: boolean;
  setShowTypingSecret: Dispatch<SetStateAction<boolean>>;
  savingVault: boolean;
  handleSaveVaultSubmit: (e: FormEvent) => Promise<void>;
}) {
  const {
    vaultKeys,
    vaultMessage,
    vaultKeyName,
    setVaultKeyName,
    vaultProviderHint,
    setVaultProviderHint,
    vaultSecretInput,
    setVaultSecretInput,
    showTypingSecret,
    setShowTypingSecret,
    savingVault,
    handleSaveVaultSubmit,
  } = props;
  return (
    <section className="rounded-card border border-line bg-surface p-4 sm:p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <KeyRound className="h-4 w-4 text-amber-500" />
          <div>
            <h3 className="text-sm font-semibold text-ink">
              Encrypted Vault Keys (Write-Only)
            </h3>
            <p className="text-ui text-ink-muted">
              Raw secrets are never returned by <code>kumod</code> and are
              injected only at the <code>kumo.http</code> network boundary.
            </p>
          </div>
        </div>
        <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-0.5 text-meta font-medium text-emerald-700 dark:text-emerald-300">
          <Shield className="h-3 w-3" />
          Masked Readout Only
        </span>
      </div>

      {vaultMessage && (
        <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-ui text-emerald-700 dark:text-emerald-300">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          <span>{vaultMessage}</span>
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="space-y-2">
          <div className="text-meta font-semibold uppercase tracking-wider text-ink-muted">
            Stored Keys ({vaultKeys.length})
          </div>
          {vaultKeys.length === 0 ? (
            <div className="rounded-xl border border-dashed border-line p-4 text-ui text-ink-muted">
              No secrets stored yet.
            </div>
          ) : (
            <div className="divide-y divide-line rounded-xl border border-line overflow-hidden">
              {vaultKeys.map((entry) => (
                <div
                  key={entry.key_name}
                  className="flex items-center justify-between gap-2 px-3.5 py-2.5 bg-surface-raised text-ui"
                >
                  <div className="min-w-0">
                    <div className="font-mono font-semibold text-ink truncate">
                      {entry.key_name}
                    </div>
                    <div className="text-meta text-ink-muted truncate">
                      {entry.provider_hint ?? "generic"} · updated{" "}
                      {entry.updated_at}
                    </div>
                  </div>
                  <span className="font-mono text-meta rounded bg-surface-raised px-2 py-0.5 text-ink-secondary shrink-0">
                    {entry.masked_preview}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>

        <form
          onSubmit={handleSaveVaultSubmit}
          className="rounded-xl border border-line bg-surface-raised p-3.5 space-y-3"
        >
          <div className="text-meta font-semibold uppercase tracking-wider text-ink-muted">
            Set / Rotate Secret
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <div>
              <label className="block text-meta font-medium text-ink-secondary mb-1">
                Key Name
              </label>
              <input
                type="text"
                required
                value={vaultKeyName}
                onChange={(e) => setVaultKeyName(e.target.value)}
                placeholder="anthropic_api_key"
                className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui font-mono text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
              />
            </div>
            <div>
              <label className="block text-meta font-medium text-ink-secondary mb-1">
                Provider / Scope Hint
              </label>
              <input
                type="text"
                value={vaultProviderHint}
                onChange={(e) => setVaultProviderHint(e.target.value)}
                placeholder="anthropic / plugin:telegram"
                className="w-full rounded-lg border border-line bg-surface px-2.5 py-1.5 text-ui text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
              />
            </div>
          </div>

          <div>
            <label className="block text-meta font-medium text-ink-secondary mb-1">
              Secret Value (write-only)
            </label>
            <div className="relative">
              <input
                type={showTypingSecret ? "text" : "password"}
                required
                autoComplete="off"
                value={vaultSecretInput}
                onChange={(e) => setVaultSecretInput(e.target.value)}
                placeholder="Paste API key or token..."
                className="w-full rounded-lg border border-line bg-surface pl-2.5 pr-9 py-1.5 text-ui font-mono text-ink focus:outline-none focus:ring-2 focus:ring-accent/40"
              />
              <button
                type="button"
                onClick={() => setShowTypingSecret((v) => !v)}
                aria-label="Toggle input visibility"
                className="absolute right-2 top-1/2 -translate-y-1/2 text-ink-muted hover:text-ink-secondary"
              >
                {showTypingSecret ? (
                  <EyeOff className="h-3.5 w-3.5" />
                ) : (
                  <Eye className="h-3.5 w-3.5" />
                )}
              </button>
            </div>
          </div>

          <button
            type="submit"
            disabled={savingVault || !vaultKeyName.trim() || !vaultSecretInput}
            className="inline-flex items-center gap-1.5 rounded-lg bg-ink px-3 py-1.5 text-ui font-medium text-canvas hover:opacity-90 disabled:opacity-50"
          >
            {savingVault && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
            <span>Store in Vault</span>
          </button>
        </form>
      </div>
    </section>
  );
}
