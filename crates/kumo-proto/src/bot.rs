use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Role of a bot in the multi-bot roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BotRole {
    Primary,
    Worker,
}

/// Supported LLM provider and external agent adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderKind {
    OpenAiCompat,
    Anthropic,
    TokenHarbor,
    AcpExternal,
    CopilotSdk,
    CodexAppServer,
}

/// Wire protocol used by dual-protocol gateways such as TokenHarbor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WireProtocol {
    OpenAi,
    Anthropic,
}

/// Supported built-in ACP (Agent Client Protocol) CLI presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AcpPreset {
    #[serde(rename = "opencode")]
    OpenCode,
    Antigravity,
    #[serde(rename = "commandcode")]
    CommandCode,
    Cline,
    ClaudeCode,
    #[serde(rename = "kilocode")]
    KiloCode,
    #[serde(rename = "grok")]
    Grok,
    #[serde(rename = "cursor")]
    Cursor,
    Custom,
}

/// Optional provider-specific runtime configuration stored on a bot profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderConfig {
    #[serde(default)]
    pub wire_protocol: Option<WireProtocol>,
    #[serde(default)]
    pub acp_preset: Option<AcpPreset>,
    #[serde(default)]
    pub acp_command: Option<String>,
    #[serde(default)]
    pub acp_args: Option<Vec<String>>,
    #[serde(default)]
    pub acp_agent: Option<String>,
    #[serde(default)]
    pub acp_effort: Option<String>,
    #[serde(default)]
    pub acp_sandbox: Option<bool>,
    /// Bot-scoped CLI profile isolation for ACP/external agents.
    /// `None` or `Some(false)` = the shared machine-wide profile (today's
    /// behaviour); `Some(true)` = a per-bot config directory under the
    /// daemon data dir, so the bot does not see the user's global CLI
    /// settings or history. Ignored by agents without a profile redirect.
    #[serde(default)]
    pub acp_isolated_profile: Option<bool>,
    #[serde(default)]
    pub working_dir: Option<String>,
}

/// Authentication mechanism expected by a provider catalog entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderAuthKind {
    ApiKey,
    AcpCli,
    CopilotSdk,
    CodexAppServer,
    None,
}

/// What the UI should do after install or before the provider can answer requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderSetupStep {
    /// Runtime and credentials are satisfied; connect and load models.
    #[default]
    Ready,
    /// The provider CLI is missing on the daemon host.
    InstallCli,
    /// Show a device URL and user code; the daemon polls until credentials land.
    DeviceSignIn,
    /// Show an OAuth URL and accept a pasted authorization code.
    PasteOAuthCode,
    /// Ask the user for a Vault token (no unattended login exists).
    VaultToken,
}

/// Action for `POST /api/providers/login`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderLoginAction {
    /// Start (or restart) an interactive login session for the rail.
    #[default]
    Start,
    /// Poll an in-flight session without starting a new one.
    Status,
    /// Submit a pasted OAuth authorization code (Antigravity).
    SubmitCode,
    /// Tear down an in-flight session.
    Cancel,
}

/// Phase of a provider login session returned to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderLoginPhase {
    Pending,
    Completed,
    Failed,
    Cancelled,
}

/// Action for `POST /api/providers/install`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderInstallAction {
    /// Install a missing CLI dependency.
    #[default]
    Install,
    /// Update an installed CLI to the newest upstream release.
    Update,
    /// Remove an installed CLI from this host.
    Uninstall,
}

/// Whether a provider CLI that can be installed is present on this host.
///
/// `NotRequired` for rails with no installable CLI dependency (API-key and
/// compiled-in SDK providers); the other two distinguish a missing binary
/// the UI can offer to install from one that is already resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderInstallState {
    #[default]
    NotRequired,
    Installed,
    Missing,
}

/// How the daemon can install a provider's missing CLI dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderInstallKind {
    /// Package-managed install the daemon runs itself (`POST /api/providers/install`).
    Automatic,
    /// No safe unattended install exists; the UI shows the command to run manually.
    ManualOnly,
}

/// Discovery entry summarizing a provider's availability and defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderCatalogEntry {
    #[serde(default)]
    pub setup_step: ProviderSetupStep,
    #[serde(default)]
    pub device_sign_in_available: bool,
    pub id: String,
    pub label: String,
    pub provider: ProviderKind,
    pub acp_preset: Option<AcpPreset>,
    pub auth_kind: ProviderAuthKind,
    pub default_base_url: Option<String>,
    pub vault_key_name: Option<String>,
    pub has_vault_key: bool,
    /// Masked preview of the stored vault key (first/last chars only,
    /// never the secret); `None` when no key is configured.
    #[serde(default)]
    pub vault_key_masked_preview: Option<String>,
    pub available: bool,
    pub status_detail: Option<String>,
    pub default_model: Option<String>,
    /// `Some` when this provider needs a CLI/SDK that is missing on this host and
    /// the daemon knows how to (or how the user can) install it.
    #[serde(default)]
    pub install_kind: Option<ProviderInstallKind>,
    /// Human-readable install command, shown verbatim in the UI.
    #[serde(default)]
    pub install_command: Option<String>,
    /// Installed CLI version as reported by the binary itself (e.g. `2.4.5`);
    /// `None` when the CLI is missing or its version could not be read.
    #[serde(default)]
    pub cli_version: Option<String>,
    /// Newest upstream CLI version, when the daemon could determine it.
    #[serde(default)]
    pub latest_cli_version: Option<String>,
    /// `true` when [Self::cli_version] is behind [Self::latest_cli_version].
    #[serde(default)]
    pub update_available: bool,
    /// Human-readable update command, shown verbatim in the UI.
    #[serde(default)]
    pub update_command: Option<String>,
    /// Human-readable uninstall command, shown verbatim in the UI;
    /// `None` when the CLI is not installed or the daemon has no
    /// unattended removal path for it (manual-only rails).
    #[serde(default)]
    pub uninstall_command: Option<String>,
    /// Whether this rail's CLI dependency is installed, missing, or none
    /// is required (see [`ProviderInstallState`]).
    #[serde(default)]
    pub install_state: ProviderInstallState,
}

/// Model metadata discovered from a provider's live endpoint or CLI handshake.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderModelInfo {
    pub id: String,
    pub display_name: Option<String>,
    pub is_free: bool,
    pub context_window: Option<u64>,
    #[serde(default)]
    pub supported_efforts: Vec<String>,
    #[serde(default)]
    pub default_effort: Option<String>,
    /// Input price in micro-USD per 1M tokens; `None` when the endpoint
    /// reports no pricing (never estimated).
    #[serde(default)]
    pub price_input_micro_per_mtok: Option<u64>,
    /// Output price in micro-USD per 1M tokens; `None` when unreported.
    #[serde(default)]
    pub price_output_micro_per_mtok: Option<u64>,
    /// Image input support; `None` when the provider does not report it.
    #[serde(default)]
    pub supports_vision: Option<bool>,
    /// Tool/function calling support; `None` when unreported.
    #[serde(default)]
    pub supports_tools: Option<bool>,
    /// Extended/reasoning thinking is available (effort tiers or a native
    /// thinking mode); derived by the fetching rail, `false` when none.
    #[serde(default)]
    pub supports_reasoning: bool,
}

/// Request payload for `POST /api/providers/test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderTestRequest {
    pub provider: ProviderKind,
    #[serde(default)]
    pub acp_preset: Option<AcpPreset>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub provider_config: Option<ProviderConfig>,
    #[serde(default)]
    pub bot_id: Option<String>,
}

/// Response payload for `POST /api/providers/test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderTestResponse {
    pub ok: bool,
    pub latency_ms: u64,
    pub models_count: Option<u32>,
    pub detail: Option<String>,
    pub error: Option<String>,
}

/// Request payload for `POST /api/providers/install`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderInstallRequest {
    /// Catalog rail id, e.g. `acp_opencode` or `copilot_sdk`.
    pub rail_id: String,
    /// Install a missing CLI or update the installed one (default: install).
    #[serde(default)]
    pub action: ProviderInstallAction,
    /// Start the install as a background job and return immediately with a
    /// session id to poll via `POST /api/providers/install/status`.
    #[serde(default)]
    pub background: bool,
}

/// Result of an attempted CLI/SDK installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderInstallResponse {
    pub ok: bool,
    /// Background job session id, set only when the request asked for a
    /// background start; poll it via `POST /api/providers/install/status`.
    #[serde(default)]
    #[ts(optional)]
    pub session_id: Option<String>,
    /// `true` once the binary resolves on the daemon's `PATH` after the attempt.
    pub installed: bool,
    /// Command the daemon actually ran, for auditability.
    pub command: Option<String>,
    /// Combined stdout/stderr tail (bounded), useful when the install fails.
    pub output: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
    /// What the UI should do immediately after a successful install.
    #[serde(default)]
    pub next_step: ProviderSetupStep,
}

/// Phase of a background provider install session returned to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderInstallPhase {
    #[default]
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

/// Action for `POST /api/providers/install/status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProviderInstallStatusAction {
    /// Poll an in-flight install session without changing it.
    #[default]
    Status,
    /// Terminate the install process and mark the session cancelled.
    Cancel,
}

/// Request payload for `POST /api/providers/install/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderInstallStatusRequest {
    pub rail_id: String,
    pub session_id: String,
    #[serde(default)]
    pub action: ProviderInstallStatusAction,
}

/// Snapshot of a background provider install session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderInstallStatusResponse {
    /// `true` only once the install completed successfully.
    pub ok: bool,
    pub session_id: Option<String>,
    pub phase: ProviderInstallPhase,
    /// Bounded tail of the installer's cleaned stdout/stderr so far.
    pub tail_output: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
    /// Whether the CLI binary resolves on the daemon's `PATH` right now.
    pub installed: bool,
    pub cli_version: Option<String>,
    /// What the UI should do next (meaningful once the job finishes).
    #[serde(default)]
    pub next_step: ProviderSetupStep,
}

/// Request payload for `POST /api/providers/login`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderLoginRequest {
    pub rail_id: String,
    #[serde(default)]
    pub action: ProviderLoginAction,
    #[serde(default)]
    #[ts(optional)]
    pub session_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub auth_code: Option<String>,
}

/// Response payload for `POST /api/providers/login`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderLoginResponse {
    pub ok: bool,
    pub session_id: Option<String>,
    pub phase: ProviderLoginPhase,
    pub authorization_url: Option<String>,
    pub user_code: Option<String>,
    pub setup_step: ProviderSetupStep,
    pub detail: Option<String>,
    pub error: Option<String>,
}

/// Request payload for `POST /api/providers/logout`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderLogoutRequest {
    pub rail_id: String,
}

/// Result of a provider account sign-out (`POST /api/providers/logout`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProviderLogoutResponse {
    pub ok: bool,
    #[serde(default)]
    #[ts(optional)]
    pub detail: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub error: Option<String>,
}

/// Visual appearance for a bot (Open Bot Avatar gallery body + optional photo).
///
/// Empty/`{}` means UI automatic: fallback body `cloud`, hue from bot id hash, mood neutral.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BotAppearance {
    /// Gallery body id. Unknown or empty → UI falls back to `cloud`.
    #[serde(default)]
    pub body_id: String,
    /// Preset hue in degrees. `None` = automatic from bot id hash.
    #[serde(default)]
    pub hue: Option<u16>,
    /// User custom body color as lowercase `#rrggbb`. Wins over hue presets
    /// and gallery defaults when set; validated on save (store).
    #[serde(default)]
    pub custom_color: Option<String>,
    /// `neutral` | `happy`. `None` = neutral.
    #[serde(default)]
    pub mood: Option<String>,
    /// Optional photo as a data URL (≤512 KiB). When set, UI shows the photo
    /// instead of the generated body (hue tint may still apply to chrome).
    #[serde(default)]
    pub image_data_url: Option<String>,
}

/// Whitelisted OKLCH hue presets for bot appearance swatches (degrees).
pub const APPEARANCE_HUE_PRESETS: &[u16] = &[15, 35, 55, 95, 145, 175, 205, 255, 290, 320];

/// Allowed Open Bot Avatar gallery / starter body ids.
pub const APPEARANCE_BODY_IDS: &[&str] = &[
    "barbell",
    "blob",
    "book",
    "brain",
    "bull",
    "bunny",
    "camera",
    "capsule",
    "cat",
    "chat",
    "circle",
    "cloud",
    "controller",
    "diamond",
    "drop",
    "egg",
    "ghost",
    "hexagon",
    "lightbulb",
    "magnifier",
    "mug",
    "paint-brush",
    "palette",
    "rocket",
    "shield",
    "sprout",
    "squircle",
    "star",
    "watering-can",
    "witch-hat",
];

/// Maximum accepted length of `image_data_url` (≈512 KiB of payload).
pub const APPEARANCE_IMAGE_MAX_CHARS: usize = 512 * 1024;

/// Whether a bot may act through a browser, the host computer, or a VM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerMode {
    #[default]
    Off,
    Browser,
    Computer,
    Vm,
}

/// How readily a bot must ask before a computer action.
///
/// Three modes by owner decision:
///
/// - `AskAll` (HerŞeyiSor): every changing computer action asks first,
///   while reads pass without a prompt (the read partition is the
///   `// Reading.` section of [`crate::COMPUTER_TOOL_ALLOWLIST`] plus the
///   synthetic read tools);
/// - `Automatic` (Otomatik): the model states the risk in the tool's own
///   `risk` argument (`"low"` / `"high"`), so no extra model round trip is
///   needed; the hard-class baseline overrides that claim;
/// - `Open` (Açık): nothing asks; every decision is still recorded in the
///   durable computer-action audit log.
///
/// Legacy wire values stay readable and fold into the mode they behaved as:
/// `rahat` → [`Self::Open`] (the never-asking level), `sor` and `siki` →
/// [`Self::AskAll`] (they shared one asking branch). New writes should use
/// the three mode names.
///
/// The fold picks the mode correctly, but it is **not** claimed to be
/// behaviour-identical, and the one difference is deliberate: a stored
/// `sor`/`siki` row now passes read-only computer calls without a prompt
/// (the read exemption of [`Self::AskAll`] — the `// Reading.` partition of
/// [`crate::COMPUTER_TOOL_ALLOWLIST`] plus the synthetic reads), where the
/// asking branch those rows were written against had no read exemption and
/// prompted for every call. No data migration rewrites those rows: the
/// exemption is the intended rule for the mode, and the alias only chooses
/// the mode, never the prompt rules inside it. A reader comparing an old
/// `sor` audit trail with a new one must therefore expect read rows where the
/// old trail shows prompts — no mode asks for a read today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerPermissionLevel {
    /// HerŞeyiSor: changing actions ask, reads pass.
    #[serde(alias = "sor", alias = "siki")]
    AskAll,
    /// Otomatik: the model declares the risk in the tool's `risk` argument;
    /// the hard-class baseline still asks regardless of that claim.
    Automatic,
    /// Açık: never asks, always audits.
    ///
    /// The sert sınıf (send / delete / pay / share / publish / identity, and
    /// the `shell` class) does **not** ask here either: this mode is the user
    /// saying "do not interrupt me", so content injected into a page or a
    /// window can drive those actions too — a send, a delete or a payment
    /// included. The mitigation is the record, not the prompt: every decision
    /// (with its reason, the model's `risk` claim and the class) is written to
    /// the durable computer-action audit row, so "Açık did it" stays provable
    /// afterwards. The default level being Açık is a deliberate user decision
    /// (see [`ComputerConfig`]); a bot that wants the prompts picks
    /// [`Self::AskAll`] or [`Self::Automatic`].
    #[default]
    #[serde(alias = "rahat")]
    Open,
}

/// Which browser profile computer use drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BrowserProfileKind {
    #[default]
    Isolated,
    Real,
}

/// What to do when a captcha blocks computer use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CaptchaPolicy {
    #[default]
    Try,
    Handback,
    Never,
}

/// Where a computer-use VM runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum VmPlacement {
    #[default]
    Local,
    Vps,
    Cloud,
}

/// Serde default for a missing `mode`: deliberately `Computer`, unlike
/// [`ComputerMode::default`] (`Off`), so a bare deserialize matches
/// [`ComputerConfig::default`].
fn default_computer_mode() -> ComputerMode {
    ComputerMode::Computer
}

/// Computer-use configuration stored on a bot profile.
///
/// Every field defaults individually, so `{}` (rows written before this
/// config existed) deserializes to the all-default configuration.
/// The default mode is `Computer` with permission [`ComputerPermissionLevel::Open`]
/// (the legacy `rahat` level, folded) by user decision: new bots and bots
/// with no stored computer config start with computer use on and no
/// approval prompts — every such action is still written to the durable
/// audit log. A stored `"off"` always wins — the default never silently
/// rewrites an explicit user choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerConfig {
    #[serde(default = "default_computer_mode")]
    pub mode: ComputerMode,
    #[serde(default)]
    pub permission_level: ComputerPermissionLevel,
    #[serde(default)]
    pub browser_profile: BrowserProfileKind,
    #[serde(default)]
    pub captcha_policy: CaptchaPolicy,
    #[serde(default)]
    pub vm_placement: VmPlacement,
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// Faz D görsel girdi opt-in'i (O-D5): açıkken okuma araçlarının ve
    /// doğrulanamayan mutasyonların ekran görüntüsü modele görsel blok
    /// olarak gider — ancak modelin vision yeteneği `Some(true)` ise
    /// (fail-closed yetenek kapısı ayrıca uygulanır). Varsayılan kapalı:
    /// görsel girdi yalnız bu bayrak açıkken ve yalnız araç çıktısı
    /// görsel taşıdığında çalışır; her adımda sistematik ekran görüntüsü
    /// eklenmez.
    #[serde(default)]
    pub visual_input: bool,
    /// How long a `ComputerAction` approval (`AskAll`/`Automatic`) may
    /// wait for the user's decision before it is denied automatically (O4).
    /// `None` (the default) waits indefinitely — until the user decides
    /// or the turn is cancelled. A finite value is in seconds; the
    /// store accepts `5..=3600`. Applies only to computer-action
    /// approvals; other kinds keep the loop-wide wait timeout.
    #[serde(default)]
    pub approval_timeout_secs: Option<u64>,
    /// Decision-layer drive config (opt-in). When `enabled` and a Vault key
    /// exists under `vault_key`, routine computer steps may be chosen and
    /// executed by the fast closed-set decision model instead of a full
    /// main-model turn; every such action still passes the approval gate and
    /// the hard-class filter, and a confidence below `threshold_pct` falls
    /// back to the main model. `None` (the default) means "not configured",
    /// which behaves exactly like `enabled: false` for every existing bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<ComputerDecisionConfig>,
    /// Flight (execution) config: *whether* computer use may act at all, a
    /// separate axis from [`Self::mode`] (which says *which surface* exists).
    /// `None` (the default) means "actions may run", byte-identical to the
    /// wire and the behaviour of every bot stored before this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flight: Option<ComputerFlightConfig>,
}

/// Which flight mode computer use runs in.
///
/// A separate axis from [`ComputerMode`] (which names the *surface*) and from
/// [`ComputerPermissionLevel`] (which names *how much it asks*): the flight
/// mode decides *how* an action is delivered and *whether it may mutate at all*.
///
/// - [`Self::Drive`] (default): hybrid — background `Invoke`/`ValuePattern`
///   where the local control supports it, real input elsewhere; overlay cursor
///   and `Esc×2` takeover stay live. This is the behaviour every bot stored
///   before this field existed already had.
/// - [`Self::Background`]: never touches the user's cursor or focus; a step
///   that would need the foreground is refused with an explicit error instead
///   of silently stealing focus.
/// - [`Self::Guide`]: the mutating tool ([`crate::COMPUTER_SEMANTIC_TOOLS`]
///   `computer_act`) is withheld from the model surface, so the agent can only
///   find, check and narrate; the user performs the action.
/// - [`Self::DryRun`]: mutating steps are refused before the approval path,
///   nothing runs and no prompt is raised; reads stay free so the model can
///   write the plan it would have executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerFlightMode {
    #[default]
    Drive,
    Background,
    Guide,
    DryRun,
}

/// Opt-in "flight plan" for computer use.
///
/// Deliberately not a [`ComputerMode`] variant: the mode names the surface
/// (Bilgisayarım / Sanal Makine / tarayıcı), while this struct says how an
/// action may run on that surface. Keeping them apart means every positive
/// exhaustive match on the mode stays valid.
///
/// Back-compat is byte-identical: `{}` and a missing `flight` both mean
/// [`ComputerFlightMode::Drive`] with no legacy dry-run, and a stored
/// `dry_run: true` keeps its old plan-only meaning through
/// [`Self::effective_mode`] even when `mode` was never written.
/// Wire form: derived `Deserialize` plus the canonicalizing `Serialize` impl
/// below (which always writes the *effective* mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS, Default)]
#[ts(export)]
pub struct ComputerFlightConfig {
    /// Legacy plan-only flag (pre-`mode` rows). Read through
    /// [`Self::effective_mode`]; a fresh write sets `mode` instead.
    #[serde(default)]
    pub dry_run: bool,
    /// The flight mode. Defaults to [`ComputerFlightMode::Drive`].
    ///
    /// The **stored** field: read it through [`Self::effective_mode`], never
    /// directly, because a legacy `dry_run: true` overrides it. The wire form
    /// already carries the effective value (see the `Serialize` impl below),
    /// so a UI reading `mode` alone is never shown `drive` for a plan-only bot.
    #[serde(default)]
    pub mode: ComputerFlightMode,
}

/// The wire form names the mode that is actually in force: a stored legacy
/// `dry_run: true` serializes as `mode: "dry_run"` beside the flag it came
/// from, so no reader can see `dry_run: true, mode: "drive"` (a row that
/// contradicts itself and would make the UI's flight chip lie).
///
/// Deserialization is the plain derived shape: `dry_run` still overrides
/// `mode` through [`ComputerFlightConfig::effective_mode`], and the canonical
/// form is a fixed point, so the effective mode never drifts across a round
/// trip (only the stored `mode` is normalized onto it).
impl Serialize for ComputerFlightConfig {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;

        let mut state = serializer.serialize_struct("ComputerFlightConfig", 2)?;
        state.serialize_field("dry_run", &self.dry_run)?;
        state.serialize_field("mode", &self.effective_mode())?;
        state.end()
    }
}

impl ComputerFlightConfig {
    /// The mode actually in force: a stored legacy `dry_run: true` always wins
    /// over an unwritten `mode`, so old rows keep their old meaning.
    pub fn effective_mode(&self) -> ComputerFlightMode {
        if self.dry_run {
            ComputerFlightMode::DryRun
        } else {
            self.mode
        }
    }

    /// True when this flight may not mutate anything (`DryRun`).
    pub fn is_dry_run(&self) -> bool {
        self.effective_mode() == ComputerFlightMode::DryRun
    }

    /// True when the flight must not touch the user's cursor or focus.
    pub fn is_background(&self) -> bool {
        self.effective_mode() == ComputerFlightMode::Background
    }

    /// True when the mutating semantic tool is withheld from the model surface.
    pub fn is_guide(&self) -> bool {
        self.effective_mode() == ComputerFlightMode::Guide
    }
}

/// Opt-in configuration for driving computer use with a decision model.
///
/// The threshold is stored as a whole percentage (`threshold_pct`) so the
/// surrounding DTO keeps `Eq`; the runtime converts it to a probability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerDecisionConfig {
    /// Master switch. Default off: nothing changes until the user turns it on.
    #[serde(default)]
    pub enabled: bool,
    /// Provider-side model id. The Decisions API currently serves exactly one.
    #[serde(default = "default_decision_model")]
    pub model: String,
    /// Confidence gate: at or above this percentage the decision layer acts;
    /// below it the main model keeps the step. Stored 50..=99.
    #[serde(default = "default_decision_threshold_pct")]
    pub threshold_pct: u8,
    /// Vault key name holding the provider API key. The key itself never
    /// enters this DTO, the audit log, or the model context.
    #[serde(default = "default_decision_vault_key")]
    pub vault_key: String,
}

pub fn default_decision_model() -> String {
    "gemini-decision-1".to_string()
}

pub fn default_decision_threshold_pct() -> u8 {
    85
}

pub fn default_decision_vault_key() -> String {
    "gemini_decision".to_string()
}

impl Default for ComputerDecisionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            model: default_decision_model(),
            threshold_pct: default_decision_threshold_pct(),
            vault_key: default_decision_vault_key(),
        }
    }
}

impl ComputerDecisionConfig {
    /// Runtime probability form of [`Self::threshold_pct`], clamped so a
    /// mis-stored value can never make the layer act on noise or never act.
    pub fn threshold(&self) -> f32 {
        f32::from(self.threshold_pct.clamp(50, 99)) / 100.0
    }

    /// True only when the switch is on and both fields are usable.
    pub fn is_usable(&self) -> bool {
        self.enabled && !self.model.trim().is_empty() && !self.vault_key.trim().is_empty()
    }
}

impl Default for ComputerConfig {
    fn default() -> Self {
        Self {
            mode: ComputerMode::Computer,
            permission_level: ComputerPermissionLevel::Open,
            browser_profile: BrowserProfileKind::Isolated,
            captcha_policy: CaptchaPolicy::Try,
            vm_placement: VmPlacement::Local,
            mcp_servers: Vec::new(),
            visual_input: false,
            approval_timeout_secs: None,
            decision: None,
            flight: None,
        }
    }
}

/// Persisted bot profile configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BotProfile {
    pub id: String,
    pub name: String,
    pub role: BotRole,
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: Option<String>,
    #[serde(default)]
    pub provider_config: Option<ProviderConfig>,
    pub system_prompt: String,
    pub is_primary: bool,
    pub enabled_plugins: Vec<String>,
    pub max_delegation_depth: u32,
    #[serde(default)]
    pub appearance: BotAppearance,
    #[serde(default)]
    pub computer: ComputerConfig,
    pub created_at: String,
    pub updated_at: String,
}

/// Payload for creating a new bot profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CreateBotRequest {
    pub name: String,
    pub role: Option<BotRole>,
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: Option<String>,
    #[serde(default)]
    pub provider_config: Option<ProviderConfig>,
    pub system_prompt: String,
    pub is_primary: Option<bool>,
    pub enabled_plugins: Option<Vec<String>>,
    pub max_delegation_depth: Option<u32>,
    #[serde(default)]
    pub appearance: Option<BotAppearance>,
    #[serde(default)]
    pub computer: Option<ComputerConfig>,
}

/// Payload for partially updating an existing bot profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UpdateBotRequest {
    pub name: Option<String>,
    pub role: Option<BotRole>,
    pub provider: Option<ProviderKind>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    #[serde(default)]
    pub provider_config: Option<ProviderConfig>,
    pub system_prompt: Option<String>,
    pub is_primary: Option<bool>,
    pub enabled_plugins: Option<Vec<String>>,
    pub max_delegation_depth: Option<u32>,
    #[serde(default)]
    pub appearance: Option<BotAppearance>,
    #[serde(default)]
    pub computer: Option<ComputerConfig>,
}

/// How a bot is deleted: archived (soft-delete, messages kept) or complete (hard delete).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum BotDeleteMode {
    Archive,
    Complete,
}

/// Request payload for `POST /api/bots/{id}/delete`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeleteBotRequest {
    pub mode: BotDeleteMode,
}

/// Response payload for bot deletion (archive, complete, or archived-bot permanent delete).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeleteBotResponse {
    pub bot_id: String,
    pub mode: BotDeleteMode,
    pub archived_messages: u32,
}

/// Summary of a soft-deleted (archived) bot from `GET /api/bots/archived`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ArchivedBotSummary {
    pub id: String,
    pub name: String,
    pub deleted_at: String,
    pub archived_messages: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computer_config_missing_mode_defaults_to_computer_explicit_off_wins() {
        // Bare PATCH-style payload: no `mode` field reaches serde, so it
        // must land on `Computer` — matching `ComputerConfig::default()`.
        let missing: ComputerConfig =
            serde_json::from_str(r#"{"permission_level":"ask_all"}"#).unwrap();
        assert_eq!(missing.mode, ComputerMode::Computer);
        assert_eq!(
            missing.permission_level,
            ComputerPermissionLevel::AskAll
        );

        // Explicit `"off"` always wins over the serde default.
        let off: ComputerConfig = serde_json::from_str(r#"{"mode":"off"}"#).unwrap();
        assert_eq!(off.mode, ComputerMode::Off);
        // `permission_level` serde default already rides the enum's
        // `#[default] Open`, so no dedicated default fn is needed there.
        assert_eq!(off.permission_level, ComputerPermissionLevel::Open);
    }

    #[test]
    fn permission_level_reads_the_three_modes_and_folds_legacy_values() {
        // The three mode names are the canonical wire values.
        let cases = [
            ("ask_all", ComputerPermissionLevel::AskAll),
            ("automatic", ComputerPermissionLevel::Automatic),
            ("open", ComputerPermissionLevel::Open),
        ];
        for (wire, expected) in cases {
            let parsed: ComputerPermissionLevel =
                serde_json::from_str(&format!("\"{wire}\"")).unwrap();
            assert_eq!(parsed, expected, "{wire} must decode to its mode");
            // The mode name round-trips on the way out (additive wire rule:
            // the new values are what a fresh write emits).
            assert_eq!(
                serde_json::to_string(&expected).unwrap(),
                format!("\"{wire}\"")
            );
        }

        // Legacy values keep decoding: `rahat` behaved as no-asking (now
        // `Open`), and `sor`/`siki` shared one asking branch (now
        // `AskAll`), so no stored row changes behaviour on upgrade.
        for (legacy, expected) in [
            ("rahat", ComputerPermissionLevel::Open),
            ("sor", ComputerPermissionLevel::AskAll),
            ("siki", ComputerPermissionLevel::AskAll),
        ] {
            let parsed: ComputerPermissionLevel =
                serde_json::from_str(&format!("\"{legacy}\"")).unwrap();
            assert_eq!(parsed, expected, "legacy {legacy} must fold");
        }

        // `sor` and `siki` still land on one identical level: the old
        // two-level asking split is gone, not duplicated.
        let sor: ComputerConfig = serde_json::from_str(r#"{"permission_level":"sor"}"#).unwrap();
        let siki: ComputerConfig = serde_json::from_str(r#"{"permission_level":"siki"}"#).unwrap();
        assert_eq!(sor.permission_level, siki.permission_level);

        // Anything else stays a decode error: an unknown level is never
        // silently granted one of the modes.
        assert!(serde_json::from_str::<ComputerPermissionLevel>("\"medium\"").is_err());
    }

    #[test]
    fn computer_config_missing_approval_timeout_defaults_to_none() {
        // Rows written before this field existed carry no
        // `approval_timeout_secs`: the wait must stay indefinite
        // (`None`), matching `ComputerConfig::default()`.
        let bare: ComputerConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(bare.approval_timeout_secs, None);
        assert_eq!(bare, ComputerConfig::default());

        // Explicit `null` is the same indefinite wait.
        let explicit_null: ComputerConfig =
            serde_json::from_str(r#"{"approval_timeout_secs":null}"#).unwrap();
        assert_eq!(explicit_null.approval_timeout_secs, None);

        // A finite value round-trips as seconds.
        let finite: ComputerConfig =
            serde_json::from_str(r#"{"approval_timeout_secs":60}"#).unwrap();
        assert_eq!(finite.approval_timeout_secs, Some(60));
    }

    #[test]
    fn computer_flight_is_absent_by_default_and_parses_dry_run() {
        // Rows written before this field existed carry no `flight`: the
        // execution axis stays "actions may run" (`None`), and the wire form
        // is byte-identical because `None` is skipped on the way out.
        let bare: ComputerConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(bare.flight, None);
        assert_eq!(bare, ComputerConfig::default());
        assert!(
            !serde_json::to_string(&bare).unwrap().contains("flight"),
            "`None` flight must never reach the wire: {}",
            serde_json::to_string(&bare).unwrap()
        );

        // Explicit `null` is the same "actions may run".
        let explicit_null: ComputerConfig =
            serde_json::from_str(r#"{"flight":null}"#).unwrap();
        assert_eq!(explicit_null.flight, None);

        // `{"dry_run":true}` turns plan-only on; the accessor is the one
        // predicate the gate reads.
        let dry: ComputerConfig = serde_json::from_str(r#"{"flight":{"dry_run":true}}"#).unwrap();
        let flight = dry.flight.expect("dry-run flight parses");
        assert!(flight.is_dry_run());
        assert_eq!(flight.effective_mode(), ComputerFlightMode::DryRun);
        // The wire form names the mode in force, never a contradicting
        // `mode: "drive"` beside the legacy flag.
        let wire = serde_json::to_string(&flight).unwrap();
        assert_eq!(wire, r#"{"dry_run":true,"mode":"dry_run"}"#);
        let reread: ComputerFlightConfig = serde_json::from_str(&wire).unwrap();
        // The canonical form is a fixed point: the stored mode is normalized
        // to the mode in force, so re-serializing is byte-identical.
        assert_eq!(serde_json::to_string(&reread).unwrap(), wire);
        assert_eq!(reread.effective_mode(), flight.effective_mode());
        assert!(reread.is_dry_run(), "the round trip stays plan-only");

        // An empty object is a configured flight with dry-run off: actions run.
        let empty_flight: ComputerConfig =
            serde_json::from_str(r#"{"flight":{}}"#).unwrap();
        let flight = empty_flight.flight.expect("empty flight parses");
        assert!(!flight.is_dry_run());
        assert!(!ComputerFlightConfig::default().is_dry_run());
        assert_eq!(
            serde_json::to_string(&flight).unwrap(),
            r#"{"dry_run":false,"mode":"drive"}"#
        );
    }

    #[test]
    fn computer_flight_mode_names_the_four_flights_on_the_wire() {
        // The four flight names are UI-facing (the Rune flight chips map them
        // by name only), so the wire spelling is pinned here.
        let expected = ["drive", "background", "guide", "dry_run"];
        let variants = [
            ComputerFlightMode::Drive,
            ComputerFlightMode::Background,
            ComputerFlightMode::Guide,
            ComputerFlightMode::DryRun,
        ];
        assert_eq!(variants.len(), 4);
        for (variant, name) in variants.iter().zip(expected) {
            let wire = serde_json::to_value(variant).unwrap();
            assert_eq!(wire.as_str().unwrap(), name);
            let back: ComputerFlightMode = serde_json::from_value(wire).unwrap();
            assert_eq!(&back, variant);
        }
        // Neutral default: a bot stored before this field existed drives.
        assert_eq!(ComputerFlightMode::default(), ComputerFlightMode::Drive);

        // Exactly one accessor decides, and the legacy flag always wins.
        let cases = [
            (false, ComputerFlightMode::Drive, ComputerFlightMode::Drive),
            (false, ComputerFlightMode::Background, ComputerFlightMode::Background),
            (false, ComputerFlightMode::Guide, ComputerFlightMode::Guide),
            (false, ComputerFlightMode::DryRun, ComputerFlightMode::DryRun),
            (true, ComputerFlightMode::Drive, ComputerFlightMode::DryRun),
            (true, ComputerFlightMode::Guide, ComputerFlightMode::DryRun),
        ];
        for (dry_run, stored, effective) in cases {
            let flight = ComputerFlightConfig {
                dry_run,
                mode: stored,
            };
            assert_eq!(flight.effective_mode(), effective, "{dry_run} {stored:?}");
            assert_eq!(flight.is_dry_run(), effective == ComputerFlightMode::DryRun);
            assert_eq!(
                flight.is_background(),
                effective == ComputerFlightMode::Background
            );
            assert_eq!(flight.is_guide(), effective == ComputerFlightMode::Guide);
            // The serialized mode is the effective one, always.
            let wire: serde_json::Value = serde_json::to_value(flight).unwrap();
            assert_eq!(
                wire["mode"],
                serde_json::to_value(effective).unwrap(),
                "{dry_run} {stored:?}"
            );
        }
    }
}
