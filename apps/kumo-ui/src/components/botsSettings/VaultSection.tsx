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
    <section className="kumo-card p-4 sm:p-5 space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line pb-3">
        <div className="flex items-center gap-2">
          <KeyRound className="h-4 w-4 text-accent" strokeWidth={1.7} />
          <h3 className="text-body font-semibold text-ink">Vault</h3>
        </div>
        <span className="inline-flex items-center gap-1 rounded border border-[#0ECB81]/25 bg-[#0ECB81]/10 px-2 py-0.5 text-[11px] font-medium text-[#0ECB81]">
          <Shield className="h-3 w-3" />
          Write-only
        </span>
      </div>

      {vaultMessage && (
        <div className="flex items-center gap-2 rounded-button border border-[#0ECB81]/30 bg-[#0ECB81]/10 px-3 py-2 text-ui text-[#0ECB81]">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          <span>{vaultMessage}</span>
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="space-y-2">
          <div className="text-[11.5px] font-medium text-ink-muted">
            Stored Keys ({vaultKeys.length})
          </div>
          {vaultKeys.length === 0 ? (
            <div className="rounded-button border border-dashed border-line bg-surface-recessed/50 p-4 text-ui text-ink-muted">
              No secrets stored.
            </div>
          ) : (
            <div className="divide-y divide-line rounded-button border border-line bg-surface-recessed/60 overflow-hidden">
              {vaultKeys.map((entry) => (
                <div
                  key={entry.key_name}
                  className="kumo-row flex items-center justify-between gap-2 px-3.5 py-2.5 text-ui"
                >
                  <div className="min-w-0">
                    <div className="font-mono font-medium text-ink truncate">
                      {entry.key_name}
                    </div>
                    <div className="text-meta text-ink-muted truncate">
                      {entry.provider_hint ?? "generic"} · {entry.updated_at}
                    </div>
                  </div>
                  <span className="font-mono text-meta rounded border border-line bg-surface px-2 py-0.5 text-ink-secondary shrink-0">
                    {entry.masked_preview}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>

        <form
          onSubmit={handleSaveVaultSubmit}
          className="rounded-button border border-line bg-surface-recessed/50 p-3.5 space-y-3"
        >
          <div className="text-[11.5px] font-medium text-ink-muted">
            Set or Rotate Key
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
                className="kumo-input w-full rounded-input px-2.5 py-1.5 text-ui font-mono text-ink focus:outline-none"
              />
            </div>
            <div>
              <label className="block text-meta font-medium text-ink-secondary mb-1">
                Provider Hint
              </label>
              <input
                type="text"
                value={vaultProviderHint}
                onChange={(e) => setVaultProviderHint(e.target.value)}
                placeholder="anthropic"
                className="kumo-input w-full rounded-input px-2.5 py-1.5 text-ui text-ink focus:outline-none"
              />
            </div>
          </div>

          <div>
            <label className="block text-meta font-medium text-ink-secondary mb-1">
              Secret Value
            </label>
            <div className="relative">
              <input
                type={showTypingSecret ? "text" : "password"}
                required
                autoComplete="off"
                value={vaultSecretInput}
                onChange={(e) => setVaultSecretInput(e.target.value)}
                placeholder="Paste key or token..."
                className="kumo-input w-full rounded-input pl-2.5 pr-9 py-1.5 text-ui font-mono text-ink focus:outline-none"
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
            className="inline-flex h-8 items-center gap-1.5 rounded-button bg-accent px-3 text-ui font-semibold text-accent-ink shadow-[inset_0_1px_0_rgba(255,255,255,0.28),0_1px_2px_rgba(0,0,0,0.35)] hover:bg-accent-strong disabled:opacity-45"
          >
            {savingVault && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
            <span>Store Key</span>
          </button>
        </form>
      </div>
    </section>
  );
}
