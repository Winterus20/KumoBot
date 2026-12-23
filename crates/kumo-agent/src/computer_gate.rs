//! Computer-use dispatch gate for `computer-` MCP servers (Faz C, C4).
//!
//! Order for one driver call (contract §1.7/§4/§6/§7/§8): tool allowlist
//! (also enforced advertise-side in `mcp_surface` and again in the MCP
//! manager) -> caller-side `ComputerAction` approval (done in `tool_exec`
//! before this module runs) -> park while the user holds control
//! (`wait_until_free`, outside the tool timeout) -> stale epoch /
//! taze-okuma kilidi -> UWP hedef retti -> güvenli form ->
//! `call_tool_payload` -> tek post-okuma ile post-state sınıflandırma.
//!
//! The gate consumes the C2 lock through [`ComputerControlPort`], a
//! trait whose method surface mirrors the contract §4.2 shape.
//! [`SharedComputerControl`] is the production adapter: park/epoch/
//! observation/action/liveness delegate to the single shared
//! `kumo_security::ComputerControl` instance the server also holds
//! (§4.2 — one instance, never two), while the gate-only ledger the
//! lock does not carry (element table + snapshot ids for §8, bound
//! target kind for the §7 UWP row) lives beside it in the adapter.
//!
//! `snapshot_id` is never a change signal (the driver mints a new one on
//! every read): the comparison key is `ui_tree_revision` from
//! `structuredContent`, or the frame fingerprint on the desktop path.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kumo_proto::{
    format_mcp_tool_name, frame_fingerprint, is_model_surface_tool_allowed,
    mcp_server_id_from_tool_name, mcp_tool_segment_from_tool_name, ComputerFlightConfig,
    ComputerFlightMode, ComputerMode,
};
use kumo_computer::flight::StepClass;
use kumo_provider::{ExternalToolProvider, ToolCallOutcome, ToolCallPayload, ToolImageBlock};
use serde_json::Value;

use super::tools;
use super::CancelToken;

/// Fail-closed refusal when no `ComputerControl` is wired (§4.2/§7).
pub(crate) const CONTROL_UNWIRED_REFUSAL: &str = "computer control is not wired in this build";

/// Refusal text for a mutating driver call in plan-only (dry-run) flight.
///
/// Written for the model, not the user: it names the reason, says the action
/// did not run, and tells the model what the dry-run is for (the plan). The
/// tool name is appended by [`computer_flight_denial`].
pub(crate) const DRY_RUN_REFUSAL: &str =
    "dry-run açık: bu araç çalıştırılmadı; planı yaz ve dur";

/// İlk mutasyon ret metni (§4.4 step 3).
const FRESH_READ_REFUSAL: &str =
    "control returned to the bot; read the current state first (get_window_state or get_desktop_state), then act";

/// F3 son holder kontrolü ret metni: kontrol kullanıcıya geçti,
/// çağrı (mutasyon da okuma da) çalıştırılmadı.
const USER_TOOK_CONTROL_REFUSAL: &str = "user took control; the call was not executed";

/// Hassas forma yazma ret metni (§8, gerçek sır hattı yokken).
const SENSITIVE_REFUSAL: &str =
    "refused: sensitive field writes need the bot's secret line ({{secret:...}} + allowlist); none is configured";

/// Koordinat hedefli yazma ret metni (§8): metasız sınıflandırma yok.
const COORDINATE_REFUSAL: &str =
    "refused: coordinate-targeted text writes are not allowed (no element metadata to classify)";

/// Token metası bulunamadı ret metni (§8 token çözümü).
const META_MISSING_REFUSAL: &str =
    "refused: element metadata not found for the target token (stale or unknown snapshot); \
     read the current state first (get_window_state or get_desktop_state)";

/// UWP/AppContainer hedef ret metni (§7 matrisi).
const UWP_REFUSAL: &str =
    "UWP/AppContainer targets are not supported in this slice (unmeasured); use a desktop app";

/// Park sırasında iptal (§4.3): eylem çalıştırılmadı.
const CANCELLED_REFUSAL: &str = "Durduruldu; eylem çalıştırılmadı";

/// Park sırasında oturum durduruldu (§4.3/§4.5).
const STOPPED_REFUSAL: &str = "Oturum durduruldu; eylem çalıştırılmadı";

/// Post-okuma bütçesi (§6.2 step 3): tek okuma, 3 sn.
const POST_READ_TIMEOUT: Duration = Duration::from_secs(3);

/// Post-read frame pre-downscale box (1280x720 class). The frame only feeds
/// the Unverified fallback, so a full-size capture would be pure cost; the
/// middleware collapses the box to the driver's single long-edge bound.
const SCREENSHOT_WIDTH: u64 = 1280;
const SCREENSHOT_HEIGHT: u64 = 720;

/// Who currently drives the computer surface (mirrors proto
/// `ComputerControlHolder`, C2 slice).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ComputerHolder {
    #[default]
    Bot,
    User,
}

impl ComputerHolder {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            ComputerHolder::Bot => "bot",
            ComputerHolder::User => "user",
        }
    }
}

/// Target application class (mirrors proto `ComputerAppKind`, C2 slice).
/// `Uwp` = AppContainer/ölçülmemiş sınıf: mutasyon fail-closed (§7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ComputerAppKind {
    Desktop,
    Uwp,
    #[default]
    Unknown,
}

/// Park clearance (mirrors contract §4.2 `Clearance`; cancellation is a
/// local `select!` arm in the gate, never the lock's business).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clearance {
    Granted { epoch: u64 },
    Stopped { generation: u64 },
}

/// Post-state classification (§6.2). All three classes are information,
/// never failure by themselves (§6.3): `is_error` stays `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlOutcome {
    Confirmed,
    ObservedChanged,
    Unverified,
}

impl ControlOutcome {
    fn label(self) -> &'static str {
        match self {
            ControlOutcome::Confirmed => "confirmed",
            ControlOutcome::ObservedChanged => "observed-changed",
            ControlOutcome::Unverified => "unverified",
        }
    }

    /// Log spelling of the same three classes (`confirmed` /
    /// `observed_changed` / `unverified`). Kept apart from [`Self::label`]
    /// on purpose: that one is model-visible text (`post-state: …`) and must
    /// not change shape, while the timing line is parsed by tooling and uses
    /// underscores.
    fn log_label(self) -> &'static str {
        match self {
            ControlOutcome::Confirmed => "confirmed",
            ControlOutcome::ObservedChanged => "observed_changed",
            ControlOutcome::Unverified => "unverified",
        }
    }
}

/// One recorded driver action (mirrors proto `ComputerLastAction` minus
/// the server-stamped `at`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRecord {
    pub action_id: String,
    pub tool: String,
    pub outcome: ControlOutcome,
    pub delivery: Option<String>,
    pub detail: Option<String>,
}

/// Element metadata resolved from the pre-action read (§8). Mirrors the
/// contract `ElementMeta`; `value` rides along for the `Confirmed`
/// readback check (§6.2 step 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementMeta {
    pub element_token: String,
    pub role: String,
    pub name: Option<String>,
    /// The §8 password verdict, projected **fail-closed** from the
    /// driver's raw tri-state flag ([`PasswordFlag`]): only an explicit
    /// `is_password: false` clears it, so a read that simply did not say
    /// reads as a password field and every write into it is refused.
    pub is_password: bool,
    pub value: Option<String>,
}

/// The driver's answer to "is this a password field?" — three states, not
/// two (§8). `is_password` used to default to `false` when the read was
/// silent, which is the one default that turns a sensitive write into a
/// free one; `Unknown` now counts as sensitive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PasswordFlag {
    Known(bool),
    #[default]
    Unknown,
}

impl PasswordFlag {
    /// Reads the driver's raw `is_password` field. A missing key, a
    /// non-boolean value or `null` all mean "the read did not say".
    pub(crate) fn from_payload(value: Option<&Value>) -> Self {
        match value.and_then(Value::as_bool) {
            Some(known) => PasswordFlag::Known(known),
            None => PasswordFlag::Unknown,
        }
    }

    /// Fail-closed projection: only a known `false` clears the flag.
    pub(crate) fn is_sensitive(self) -> bool {
        !matches!(self, PasswordFlag::Known(false))
    }
}

/// Hit-test frame of one element in the driver's window coordinate
/// space. The driver reports one `frame` object per element
/// (`{x, y, w, h}`); a click that carries only `x`/`y` is classified by
/// finding the element that contains that point.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ElementFrame {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl ElementFrame {
    /// Reads the driver's `frame` object (`w`/`h`, or `width`/`height`).
    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let number = |key: &str| obj.get(key).and_then(Value::as_f64);
        Some(ElementFrame {
            x: number("x")?.round() as i64,
            y: number("y")?.round() as i64,
            w: number("w").or_else(|| number("width"))?.round() as i64,
            h: number("h").or_else(|| number("height"))?.round() as i64,
        })
    }

    /// Whether the element's box contains `(x, y)`. Boxes are half-open,
    /// so a point on the right/bottom edge belongs to the next element.
    pub(crate) fn contains(self, x: f64, y: f64) -> bool {
        if self.w <= 0 || self.h <= 0 {
            return false;
        }
        x >= self.x as f64
            && x < (self.x + self.w) as f64
            && y >= self.y as f64
            && y < (self.y + self.h) as f64
    }

    /// Box area, the hit-test tie-breaker: the smallest box that contains
    /// a point is the element the driver would have hit.
    pub(crate) fn area(self) -> i64 {
        self.w.max(0).saturating_mul(self.h.max(0))
    }
}

/// Per-element facts [`ElementMeta`] cannot carry (that struct is built by
/// other modules with an exhaustive literal, so no field may be added
/// there): the raw tri-state password flag, the hit-test frame and the
/// focus bit. Index-aligned with [`ObservationRecord::elements`] when the
/// table came through [`observation_from_payload`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElementFacts {
    pub element_token: String,
    pub password: PasswordFlag,
    pub frame: Option<ElementFrame>,
    /// `true` when the read marks this element as the focused control.
    /// Drivers need not report it; when they do not, the gate falls back
    /// to the last element the bot acted on (see
    /// [`LastInteraction`]).
    pub focused: bool,
}

/// The element the bot last acted on. A `press_key`/`hotkey` Enter
/// submits whatever has focus, and drivers do not always report focus, so
/// the gate remembers the target of its own last mutation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastInteraction {
    pub element_token: String,
    pub name: Option<String>,
}

/// The `browser_snapshot` element table of one bot (Playwright `ref`s).
///
/// A separate slot from the window table on purpose: a browser read
/// carries no pid/window, so folding it into the window observation would
/// move the desktop/window fresh-read baseline. The gate resolves
/// `browser_click`/`browser_type` targets from here and never from the
/// model's own `element` prose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserElements {
    pub server_id: String,
    pub elements: Vec<ElementMeta>,
}

impl BrowserElements {
    /// The element a Playwright `ref` names, when the recorded snapshot
    /// carries it. A ref from an older snapshot simply is not in the last
    /// table, which is the fail-closed direction (no metadata, no name).
    pub(crate) fn element_for_ref(&self, reference: &str) -> Option<&ElementMeta> {
        let reference = reference.trim();
        if reference.is_empty() {
            return None;
        }
        self.elements
            .iter()
            .find(|element| element.element_token == reference)
    }
}

/// The last successful observation of one bot (mirrors contract
/// `Observation` plus the element table the form rule classifies from).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservationRecord {
    pub pid: Option<u32>,
    pub window_id: Option<i64>,
    pub ui_tree_revision: Option<u64>,
    pub snapshot_id: Option<String>,
    pub elements: Vec<ElementMeta>,
    /// Per-element facts the frozen [`ElementMeta`] cannot carry — the raw
    /// tri-state password flag, the hit-test frame and the focus bit
    /// ([`ElementFacts`]). Index-aligned with `elements`.
    pub facts: Vec<ElementFacts>,
    /// The element the bot last acted on ([`LastInteraction`]): the focus
    /// fallback a `press_key`/`hotkey` Enter is classified with.
    pub last_interaction: Option<LastInteraction>,
    pub invalidated_snapshot_ids: Vec<String>,
    /// Desktop-path change detector (§6.2): fingerprint of the last
    /// desktop payload, computed by this gate at read time.
    pub fingerprint: Option<u64>,
    /// `true` when this record came from a desktop-scoped read
    /// (`get_desktop_state`): it owns the desktop fingerprint baseline
    /// and clears the taze-okuma flag through the lock's desktop path.
    /// Window reads carry `false` and never touch the desktop baseline.
    pub desktop: bool,
    /// `true` when the read projected browser content (`content_only: true`
    /// or `content_only_applied: true`), so subsequent mutation post-reads
    /// preserve `content_only: true` instead of wiping web element tokens.
    pub content_only: bool,
    /// `true` when the read requested the compact projection
    /// (`compact: true` in the read args, or `compact_applied: true` in
    /// the payload), so subsequent mutation post-reads preserve
    /// `compact: true` instead of returning the full tree projection.
    pub compact: bool,
}

/// Form-target sensitivity (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensitivity {
    Normal,
    Sensitive,
}

/// Name-pattern second signal (§8): only consulted as a supplement to
/// the driver's own `is_password` flag, never instead of the pre-tree.
///
/// Matched against [`normalized_label`], so separators the model cannot
/// hide behind read alike (`API_KEY`, `API-Key` and `api key` all hit
/// `api key`). The list spans the credential families that carry a real
/// secret: account passwords, card secrets, and the API-token / one-time
/// code / second-factor fields a bot must never type into.
const SENSITIVE_NAME_PATTERNS: &[&str] = &[
    "password",
    "şifre",
    "parola",
    "pin",
    "cvv",
    "kart numarası",
    "card number",
    "security code",
    "güvenlik kodu",
    "doğrulama kodu",
    "api key",
    "access key",
    "access token",
    "secret",
    "otp",
    "2fa",
    "one time code",
    "contraseña",
];

/// Comparison form of a free-text element name (§8): folded via
/// [`kumo_computer::normalize::Key`] (Turkish `İ`→`i`, `I`→`ı`, combining dot
/// `\u{0307}` dropped) with every non-alphanumeric run collapsed to a single
/// space on both `tr` and `ascii` forms.
///
/// `Gönder ve Kapat` → `gönder ve kapat`; `ŞİFRE` → `şifre`; `PİN` → `pin`;
/// `API-KEY:` → `api key`. Matching on `Key::contains` covers both Turkish
/// (`kart numarası`) and English/ASCII (`pin`, `api key`) patterns.
fn collapse_non_alnum(folded: &str) -> String {
    let mut out = String::with_capacity(folded.len());
    let mut pending_separator = false;
    for c in folded.chars() {
        if c.is_alphanumeric() {
            if pending_separator && !out.is_empty() {
                out.push(' ');
            }
            pending_separator = false;
            out.push(c);
        } else {
            pending_separator = true;
        }
    }
    out
}

fn normalized_label(raw: &str) -> kumo_computer::normalize::Key {
    let key = kumo_computer::normalize::Key::new(raw);
    kumo_computer::normalize::Key {
        tr: collapse_non_alnum(&key.tr),
        ascii: collapse_non_alnum(&key.ascii),
    }
}

/// Classifies one pre-tree element (§8). Two signals, both one-way:
///
/// - [`ElementMeta::is_password`] is the driver's answer projected
///   **fail-closed**: a read that did not say counts as a password field
///   (see [`PasswordFlag`]), so an unknown flag can never read as "plain".
/// - the name/label patterns above, matched on [`normalized_label`].
///
/// A blank or unreadable name adds no evidence of its own; the flag has
/// already decided that case.
pub(crate) fn classify_form_target(meta: &ElementMeta) -> Sensitivity {
    if meta.is_password {
        return Sensitivity::Sensitive;
    }
    let Some(name) = meta.name.as_deref() else {
        return Sensitivity::Normal;
    };
    let normalized = normalized_label(name);
    if normalized.is_empty() {
        return Sensitivity::Normal;
    }
    if SENSITIVE_NAME_PATTERNS
        .iter()
        .any(|pattern| normalized.contains(&kumo_computer::normalize::Key::new(pattern)))
    {
        return Sensitivity::Sensitive;
    }
    Sensitivity::Normal
}

/// The §4.2 lock surface the gate consumes. Object-safe by construction
/// (boxed future for the park wait, no async-fn-in-trait), so
/// `Arc<dyn ComputerControlPort>` is the injected shape (§4.2 `Option`).
pub trait ComputerControlPort: Send + Sync {
    fn epoch(&self, bot_id: &str) -> u64;
    fn holder(&self, bot_id: &str) -> ComputerHolder;
    fn needs_fresh_read(&self, bot_id: &str) -> bool;
    fn parked_calls(&self, bot_id: &str) -> u32;
    fn observation(&self, bot_id: &str) -> Option<ObservationRecord>;
    fn note_observation(&self, bot_id: &str, observation: ObservationRecord);
    fn target_app_kind(&self, bot_id: &str) -> ComputerAppKind;
    fn note_action(&self, bot_id: &str, action: ActionRecord);
    fn note_driver_ok(&self, bot_id: &str);
    fn park_started(&self, bot_id: &str);
    fn park_ended(&self, bot_id: &str);
    fn note_bound_target(&self, _bot_id: &str, _pid: u32, _window_id: i64) {}
    /// The last `browser_snapshot` element table of this bot, when a read
    /// recorded one. Default `None`: no table, no provable `ref`.
    fn browser_elements(&self, _bot_id: &str) -> Option<BrowserElements> {
        None
    }
    /// Records a passed-through `browser_snapshot` table. The browser read
    /// arm that calls this lives outside the driver gate (a `browser-`
    /// call is not a `computer-` dispatch); until it is wired, every
    /// browser `ref` resolves to `None` and the callers stay fail-closed.
    fn note_browser_elements(&self, _bot_id: &str, _elements: BrowserElements) {}
    /// Records the element the bot just acted on (focus fallback).
    fn note_last_interaction(&self, _bot_id: &str, _interaction: LastInteraction) {}
    fn wait_for_takeover<'a>(
        &'a self,
        _bot_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(std::future::pending())
    }
    fn wait_until_free<'a>(
        &'a self,
        bot_id: &'a str,
        admitted_epoch: u64,
    ) -> Pin<Box<dyn Future<Output = Clearance> + Send + 'a>>;
}

/// Server-owned session lifecycle hook wired once by `kumod` so the
/// agent loop automatically activates the computer session when a bot
/// uses computer tools and stands it down when the turn ends.
pub trait ComputerSessionLifecycle: Send + Sync {
    fn activate_computer_session<'a>(
        &'a self,
        bot_id: &'a str,
        mode: ComputerMode,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

    fn finish_computer_turn<'a>(
        &'a self,
        bot_id: &'a str,
        mode: ComputerMode,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

/// Per-bot gate-only ledger (§8 element table, §7 target kind): the
/// shared lock's `Observation` carries pid/window/revision only, so the
/// classification source for form writes lives here.
#[derive(Default)]
struct GateLedger {
    snapshot_id: Option<String>,
    elements: Vec<ElementMeta>,
    facts: Vec<ElementFacts>,
    browser: Option<BrowserElements>,
    last_interaction: Option<LastInteraction>,
    invalidated_snapshot_ids: Vec<String>,
    app_kind: ComputerAppKind,
    last_read_desktop: bool,
    content_only: bool,
    compact: bool,
    holder_notify: Arc<tokio::sync::Notify>,
}

/// Production [`ComputerControlPort`] over the shared C2 lock. kumod
/// wraps the one `Arc<ComputerControl>` it also keeps in server state
/// (§4.2 single-instance rule) and injects it via
/// `AgentLoop::set_computer_control`.
pub struct SharedComputerControl {
    lock: Arc<kumo_security::computer_control::ComputerControl>,
    ledger: std::sync::Mutex<std::collections::HashMap<String, GateLedger>>,
}

impl SharedComputerControl {
    pub fn new(lock: Arc<kumo_security::computer_control::ComputerControl>) -> Self {
        Self {
            lock,
            ledger: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// Wakes any in-flight `wait_for_takeover` waiter on `bot_id` after the
    /// shared lock's holder changed (called by `ComputerSessionManager` on
    /// `apply_takeover` and `stop`).
    pub fn notify_holder_changed(&self, bot_id: &str) {
        let notify = {
            let mut ledger = self.ledger_lock();
            ledger
                .entry(bot_id.to_string())
                .or_default()
                .holder_notify
                .clone()
        };
        notify.notify_waiters();
    }

    /// Records the bound target's application kind (§7 UWP row), called
    /// by the session layer when it binds/rebinds `session.target`
    /// from the driver's `list_apps` output.
    pub fn note_target_app_kind(&self, bot_id: &str, kind: kumo_proto::ComputerAppKind) {
        let kind = match kind {
            kumo_proto::ComputerAppKind::Desktop => ComputerAppKind::Desktop,
            kumo_proto::ComputerAppKind::Uwp => ComputerAppKind::Uwp,
            kumo_proto::ComputerAppKind::Unknown => ComputerAppKind::Unknown,
        };
        self.ledger_lock()
            .entry(bot_id.to_string())
            .or_default()
            .app_kind = kind;
    }

    fn ledger_lock(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, GateLedger>> {
        self.ledger
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl ComputerControlPort for SharedComputerControl {
    fn epoch(&self, bot_id: &str) -> u64 {
        self.lock.epoch(bot_id)
    }

    fn holder(&self, bot_id: &str) -> ComputerHolder {
        match self.lock.holder(bot_id) {
            kumo_proto::ComputerControlHolder::Bot => ComputerHolder::Bot,
            kumo_proto::ComputerControlHolder::User => ComputerHolder::User,
        }
    }

    fn needs_fresh_read(&self, bot_id: &str) -> bool {
        self.lock.needs_fresh_read(bot_id)
    }

    fn parked_calls(&self, bot_id: &str) -> u32 {
        self.lock.parked_calls(bot_id)
    }

    fn observation(&self, bot_id: &str) -> Option<ObservationRecord> {
        let ledger = self.ledger_lock();
        let ledger = ledger.get(bot_id);
        // If the most recent read was desktop-scoped, never mix a stale
        // window observation from `self.lock` with the desktop ledger:
        // that would cause post-reads to inspect the old window instead of
        // the desktop.
        if ledger.is_some_and(|entry| entry.last_read_desktop) {
            let entry = ledger.expect("checked is_some_and");
            return Some(ObservationRecord {
                pid: None,
                window_id: None,
                ui_tree_revision: None,
                snapshot_id: entry.snapshot_id.clone(),
                elements: entry.elements.clone(),
                facts: entry.facts.clone(),
                last_interaction: entry.last_interaction.clone(),
                invalidated_snapshot_ids: entry.invalidated_snapshot_ids.clone(),
                fingerprint: self.lock.desktop_fingerprint(bot_id),
                desktop: true,
                content_only: false,
                compact: false,
            });
        }
        let lock_observation = self.lock.observation(bot_id);
        match (lock_observation, ledger) {
            (None, None) => None,
            (Some(lock_observation), ledger) => Some(ObservationRecord {
                pid: Some(lock_observation.pid),
                window_id: Some(lock_observation.window_id),
                ui_tree_revision: Some(lock_observation.ui_tree_revision),
                snapshot_id: ledger.and_then(|entry| entry.snapshot_id.clone()),
                elements: ledger
                    .map(|entry| entry.elements.clone())
                    .unwrap_or_default(),
                facts: ledger.map(|entry| entry.facts.clone()).unwrap_or_default(),
                last_interaction: ledger.and_then(|entry| entry.last_interaction.clone()),
                invalidated_snapshot_ids: ledger
                    .map(|entry| entry.invalidated_snapshot_ids.clone())
                    .unwrap_or_default(),
                fingerprint: self.lock.desktop_fingerprint(bot_id),
                desktop: false,
                content_only: ledger.is_some_and(|entry| entry.content_only),
                compact: ledger.is_some_and(|entry| entry.compact),
            }),
            (None, Some(ledger)) => Some(ObservationRecord {
                pid: None,
                window_id: None,
                ui_tree_revision: None,
                snapshot_id: ledger.snapshot_id.clone(),
                elements: ledger.elements.clone(),
                facts: ledger.facts.clone(),
                last_interaction: ledger.last_interaction.clone(),
                invalidated_snapshot_ids: ledger.invalidated_snapshot_ids.clone(),
                fingerprint: self.lock.desktop_fingerprint(bot_id),
                // Ledger-only entries arise from desktop reads (a window
                // read writes both ledgers), so they are desktop-scoped.
                desktop: true,
                content_only: false,
                compact: false,
            }),
        }
    }

    fn note_observation(&self, bot_id: &str, observation: ObservationRecord) {
        {
            let mut ledger = self.ledger_lock();
            let entry = ledger.entry(bot_id.to_string()).or_default();
            entry.snapshot_id = observation.snapshot_id.clone();
            entry.elements = observation.elements.clone();
            entry.facts = observation.facts.clone();
            // A fresh surface read retires any recorded browser table: the
            // page moved, so a Playwright `ref` from an older snapshot must
            // no longer resolve (fail-closed on the name, never on a stale
            // one).
            entry.browser = None;
            entry.invalidated_snapshot_ids = observation.invalidated_snapshot_ids.clone();
            entry.last_read_desktop = observation.desktop;
            entry.content_only = !observation.desktop && observation.content_only;
            entry.compact = !observation.desktop && observation.compact;
        }
        if observation.desktop {
            // Desktop-scoped read (§4.4 lists `get_desktop_state` right
            // beside `get_window_state`): `note_desktop_observation`
            // stores the fingerprint baseline AND clears the fresh-read
            // flag. Without this call a desktop-only flow would stay
            // permanently locked after hand-back. A successful desktop
            // read can also carry no comparable fingerprint (imageless
            // payload, no stable structured fields): `note_desktop_ok`
            // then clears the flag alone, leaving any existing baseline
            // untouched instead of inventing one.
            match observation.fingerprint {
                Some(fingerprint) => self.lock.note_desktop_observation(bot_id, fingerprint),
                None => self.lock.note_desktop_ok(bot_id),
            }
        }
        // The lock's Observation is window-scoped (pid/window required):
        // only window reads land there, and only those may clear the
        // flag through this path. Window reads never write the desktop
        // baseline (the `desktop` guard above), so a window read cannot
        // silently move the desktop change detector.
        if let (Some(pid), Some(window_id), Some(revision)) = (
            observation.pid,
            observation.window_id,
            observation.ui_tree_revision,
        ) {
            self.lock.note_observation(
                bot_id,
                kumo_security::computer_control::Observation {
                    pid,
                    window_id,
                    ui_tree_revision: revision,
                    at: chrono::Utc::now(),
                },
            );
        }
    }

    fn target_app_kind(&self, bot_id: &str) -> ComputerAppKind {
        self.ledger_lock()
            .get(bot_id)
            .map(|entry| entry.app_kind)
            .unwrap_or_default()
    }

    fn note_action(&self, bot_id: &str, action: ActionRecord) {
        let outcome = match action.outcome {
            ControlOutcome::Confirmed => kumo_proto::ComputerControlOutcome::Confirmed,
            ControlOutcome::ObservedChanged => kumo_proto::ComputerControlOutcome::ObservedChanged,
            ControlOutcome::Unverified => kumo_proto::ComputerControlOutcome::Unverified,
        };
        self.lock.note_action(
            bot_id,
            kumo_proto::ComputerLastAction {
                action_id: action.action_id,
                tool: action.tool,
                outcome,
                delivery: action.delivery,
                at: chrono::Utc::now().to_rfc3339(),
                detail: action.detail,
            },
        );
    }

    fn note_driver_ok(&self, bot_id: &str) {
        self.lock.note_driver_ok(bot_id)
    }

    fn park_started(&self, _bot_id: &str) {
        // The real lock counts parked calls inside `wait_until_free`
        // itself (its own RAII guard); a second count here would
        // double-report. Intentionally a no-op in the adapter.
    }

    fn park_ended(&self, _bot_id: &str) {
        // See `park_started`: the lock's internal guard owns the count.
    }

    fn note_bound_target(&self, bot_id: &str, pid: u32, window_id: i64) {
        if pid == 0 || window_id == 0 {
            return;
        }
        // Never clear `needs_fresh_read` via `bring_to_front`: only update
        // the bound target when no fresh read is pending.
        if self.lock.needs_fresh_read(bot_id) {
            return;
        }
        let same = self
            .lock
            .observation(bot_id)
            .is_some_and(|obs| obs.pid == pid && obs.window_id == window_id);
        if same {
            return;
        }
        {
            let mut ledger = self.ledger_lock();
            let entry = ledger.entry(bot_id.to_string()).or_default();
            entry.snapshot_id = None;
            entry.elements.clear();
            entry.facts.clear();
            entry.last_interaction = None;
            entry.invalidated_snapshot_ids.clear();
            entry.last_read_desktop = false;
            entry.content_only = false;
            entry.compact = false;
        }
        self.lock.note_observation(
            bot_id,
            kumo_security::computer_control::Observation {
                pid,
                window_id,
                ui_tree_revision: 0,
                at: chrono::Utc::now(),
            },
        );
    }

    fn browser_elements(&self, bot_id: &str) -> Option<BrowserElements> {
        self.ledger_lock()
            .get(bot_id)
            .and_then(|entry| entry.browser.clone())
    }

    fn note_browser_elements(&self, bot_id: &str, elements: BrowserElements) {
        self.ledger_lock().entry(bot_id.to_string()).or_default().browser = Some(elements);
    }

    fn note_last_interaction(&self, bot_id: &str, interaction: LastInteraction) {
        self.ledger_lock()
            .entry(bot_id.to_string())
            .or_default()
            .last_interaction = Some(interaction);
    }

    fn wait_for_takeover<'a>(
        &'a self,
        bot_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            loop {
                let notify = {
                    let mut ledger = self.ledger_lock();
                    ledger
                        .entry(bot_id.to_string())
                        .or_default()
                        .holder_notify
                        .clone()
                };
                if self.holder(bot_id) == ComputerHolder::User {
                    return;
                }
                let mut notified = Box::pin(notify.notified());
                let _ = notified.as_mut().enable();
                if self.holder(bot_id) == ComputerHolder::User {
                    return;
                }
                notified.await;
            }
        })
    }

    fn wait_until_free<'a>(
        &'a self,
        bot_id: &'a str,
        admitted_epoch: u64,
    ) -> Pin<Box<dyn Future<Output = Clearance> + Send + 'a>> {
        Box::pin(async move {
            match self.lock.wait_until_free(bot_id, admitted_epoch).await {
                kumo_security::computer_control::Clearance::Granted { epoch } => {
                    Clearance::Granted { epoch }
                }
                kumo_security::computer_control::Clearance::Stopped { generation } => {
                    Clearance::Stopped { generation }
                }
            }
        })
    }
}

/// RAII park counter mirroring the contract `ParkedGuard` (§4.2): the
/// count exists only while the call truly waits, and drops on every
/// exit path (grant, cancel, stop).
struct ParkGuard<'a>(&'a dyn ComputerControlPort, &'a str);

impl Drop for ParkGuard<'_> {
    fn drop(&mut self) {
        self.0.park_ended(self.1);
    }
}

/// Mutating driver tools (§6.1) plus the one mutating semantic tool.
/// Everything else (reads, cursor moves, agent-cursor setters,
/// `bring_to_front`, session lifecycle, and `computer_say` — which narrates
/// through the overlay without touching the desktop) passes without a
/// post-read and without the taze-okuma lock.
///
/// `computer_act` is a batch of typed steps: the model never sees the driver
/// verbs any more, so the batch is the mutation the gate must park, post-read
/// and classify. The driver names stay in the set: KumoBot's own middleware
/// and health probe still call them, and the relay derives its takeover class
/// from the same list.
pub(crate) fn is_mutation_tool(raw_tool: &str) -> bool {
    let raw_tool = mcp_tool_segment_from_tool_name(raw_tool).unwrap_or(raw_tool);
    matches!(
        raw_tool,
        "click"
            | "double_click"
            | "right_click"
            | "drag"
            | "scroll"
            | "type_text"
            | "press_key"
            | "hotkey"
            | "set_value"
            | "invoke_menu"
            | "launch_app"
            | "kill_app"
            | "set_window_frame"
            | "batch_actions"
            | "scroll_into_view"
            | "clipboard_write"
            | "computer_act"
    )
}

/// Reads that clear the taze-okuma flag (§4.4 step 4).
///
/// `computer_find` and `computer_check` join the driver reads: both observe
/// the screen and return the revision/snapshot of that read, so a fresh one
/// is exactly the evidence the lock demands. `computer_say` stays out — its
/// payload carries no observation, so it could never clear the flag honestly.
fn is_fresh_read_tool(raw_tool: &str) -> bool {
    matches!(
        raw_tool,
        "get_window_state"
            | "get_desktop_state"
            | "verify_state"
            | "wait_for_change"
            | "computer_find"
            | "computer_check"
    )
}

/// Text-writing tools the güvenli form kuralı governs (§8): only with an
/// `element_token` target whose pre-tree metadata classifies Normal.
fn is_form_write_tool(raw_tool: &str) -> bool {
    matches!(raw_tool, "type_text" | "set_value")
}

/// The click family of mutation tools: the class whose *element target* can
/// itself name a sert-sınıf action (`Gönder`, `Sil`, `Delete`, `Pay`).
///
/// Typing into a field that happens to be labelled "Send" is not a send, so
/// the form-write tools stay out of this family by construction; a click is
/// the one mutation whose whole effect is "press this element".
fn is_click_tool(raw_tool: &str) -> bool {
    matches!(
        raw_tool,
        "click" | "double_click" | "right_click" | "browser_click"
    )
}

/// Playwright argument carrying the model's own description of the target
/// (`browser_click` → `{ "element": "Send button", "ref": "s1e5" }`).
const BROWSER_ELEMENT_LABEL_ARG: &str = "element";

/// Playwright argument carrying the snapshot-scoped target reference
/// (the authoritative one: it is minted by `browser_snapshot`, not by the
/// model).
const BROWSER_REF_ARG: &str = "ref";

/// Target name the gate hands the approval side when an Enter-like key
/// press has no other provable target. `confirm`/`onayla` is the policy
/// table's form-commit class: an Enter submits whatever the screen was
/// collecting, so an unprovable one is escalated, never waved through.
const CONFIRM_TARGET_NAME: &str = "confirm";

/// A point in the last read: a driver `element_token`, or the `(x, y)`
/// pair of a coordinate-targeted call (window coordinate space, the same
/// space the driver reports element `frame`s in).
#[derive(Debug, Clone, Copy)]
enum TargetPoint<'a> {
    Token(&'a str),
    Point(f64, f64),
}

/// Reads a target point out of one JSON object: an `element_token` when
/// present, otherwise an `x`/`y` coordinate pair.
fn target_point(value: &Value) -> Option<TargetPoint<'_>> {
    if let Some(token) = value
        .get("element_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        return Some(TargetPoint::Token(token));
    }
    let x = value.get("x").and_then(Value::as_f64)?;
    let y = value.get("y").and_then(Value::as_f64)?;
    Some(TargetPoint::Point(x, y))
}

/// Non-blank trimmed element name, the only shape the escalation table
/// consumes.
fn element_name(meta: &ElementMeta) -> Option<String> {
    meta.name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

/// The element under a coordinate point, from the last read's element
/// table: the **smallest** named box that contains the point, which is
/// the element the driver would have hit. `None` when nothing nameable
/// contains the point (no hit-test data, unknown coordinate) — the
/// approval side then has no name and its fail-closed path stands.
///
/// `facts` is index-aligned with `elements` (both come out of
/// [`observation_from_payload`]); a record without facts proves no
/// geometry at all.
fn element_at_point<'a>(
    observation: &'a ObservationRecord,
    x: f64,
    y: f64,
) -> Option<&'a ElementMeta> {
    let mut best: Option<(i64, &'a ElementMeta)> = None;
    for (idx, meta) in observation.elements.iter().enumerate() {
        let Some(facts) = observation.facts.get(idx) else {
            continue;
        };
        let Some(frame) = facts.frame else {
            continue;
        };
        if !frame.contains(x, y) || element_name(meta).is_none() {
            continue;
        }
        let area = frame.area();
        if best.is_none_or(|(best_area, _)| area < best_area) {
            best = Some((area, meta));
        }
    }
    best.map(|(_, meta)| meta)
}

/// The name of the control the read marks as focused, when the driver
/// reports a focus bit at all.
fn focused_element_name(observation: &ObservationRecord) -> Option<String> {
    observation
        .elements
        .iter()
        .enumerate()
        .filter(|(idx, _)| observation.facts.get(*idx).is_some_and(|facts| facts.focused))
        .find_map(|(_, meta)| element_name(meta))
}

/// The name of the element the bot last acted on ([`LastInteraction`]):
/// the focus fallback for keys. The recorded token is re-resolved against
/// the current table first (a post-read mints new tokens for the same
/// element); the remembered name survives that re-tokenization.
fn last_interaction_element_name(observation: &ObservationRecord) -> Option<String> {
    let interaction = observation.last_interaction.as_ref()?;
    observation
        .elements
        .iter()
        .find(|meta| meta.element_token == interaction.element_token)
        .and_then(element_name)
        .or_else(|| {
            interaction
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
        })
}

/// One target point resolved to its element name (token → table, point →
/// hit test), pushed onto `names` when provable.
fn push_point_name(
    observation: Option<&ObservationRecord>,
    point: Option<TargetPoint<'_>>,
    names: &mut Vec<String>,
) {
    let (Some(observation), Some(point)) = (observation, point) else {
        return;
    };
    let name = match point {
        TargetPoint::Token(token) => resolve_element_meta(observation, token).and_then(element_name),
        TargetPoint::Point(x, y) => element_at_point(observation, x, y).and_then(element_name),
    };
    if let Some(name) = name {
        push_unique(names, name);
    }
}

fn push_unique(names: &mut Vec<String>, name: String) {
    if !names.contains(&name) {
        names.push(name);
    }
}

/// The element one mutation call acts on, for the focus fallback
/// ([`LastInteraction`]): the click family and form writes name a target
/// directly, and `drag` names its grab point. Anything else (scroll,
/// launch, the keys themselves) has no single element worth remembering.
fn interaction_target(
    observation: Option<&ObservationRecord>,
    raw_tool: &str,
    args: &Value,
) -> Option<LastInteraction> {
    let observation = observation?;
    if !is_click_tool(raw_tool) && !is_form_write_tool(raw_tool) && raw_tool != "drag" {
        return None;
    }
    let meta = match target_point(args)? {
        TargetPoint::Token(token) => resolve_element_meta(observation, token)?,
        TargetPoint::Point(x, y) => element_at_point(observation, x, y)?,
    };
    Some(LastInteraction {
        element_token: meta.element_token.clone(),
        name: element_name(meta),
    })
}

/// Whether a `press_key`/`hotkey`/`browser_press_key` call presses an
/// Enter-like key — the one key that commits a form (`Enter`, `Return`,
/// `KP_Enter`, and any combination such as `ctrl+Enter`).
fn is_enter_like_key(raw_tool: &str, args: &Value) -> bool {
    let keys: Vec<&str> = match raw_tool {
        "hotkey" => match args.get("keys") {
            Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
            Some(Value::String(keys)) => vec![keys.as_str()],
            _ => args
                .get("key")
                .and_then(Value::as_str)
                .into_iter()
                .collect(),
        },
        _ => args
            .get("key")
            .and_then(Value::as_str)
            .into_iter()
            .collect(),
    };
    keys.iter().any(|key| {
        let lowered = key.to_ascii_lowercase();
        lowered.contains("enter") || lowered.contains("return")
    })
}

/// The recorded `browser_snapshot` table of exactly this server: a table
/// recorded for another `browser-` server proves nothing about this one's
/// `ref`s, so it is filtered out here rather than resolved against.
fn browser_table_for(
    control: Option<&dyn ComputerControlPort>,
    bot_id: &str,
    server_id: &str,
) -> Option<BrowserElements> {
    control
        .and_then(|control| control.browser_elements(bot_id))
        .filter(|table| table.server_id == server_id)
}

/// Playwright's authoritative target for one `browser_` call, resolved
/// from the recorded `browser_snapshot` table.
///
/// `ref` is the real target: the model cannot rename it, so a click that
/// claims `{ "element": "Button" }` while its `ref` points at "Gönder"
/// classifies as the send it is. The model's `element` prose is only
/// consulted when the call carries **no** `ref` at all (Playwright then
/// resolves the label itself, so the label *is* the locator) — and even
/// then it can only escalate. A `ref` the table cannot prove (no browser
/// read recorded, stale snapshot, unknown id) yields `None`: no name,
/// never the model's own word for it.
fn browser_target_name(args: &Value, table: Option<&BrowserElements>) -> Option<String> {
    let reference = args
        .get(BROWSER_REF_ARG)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|reference| !reference.is_empty());
    if let Some(reference) = reference {
        let meta = table.and_then(|table| table.element_for_ref(reference))?;
        return element_name(meta);
    }
    args.get(BROWSER_ELEMENT_LABEL_ARG)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_string)
}

/// Collects the names of every element one mutation call targets, at the
/// highest amplification it can prove.
///
/// Shapes covered (each was a way to hide a sert-sınıf action behind a
/// harmless-looking call):
///
/// - **click family** — `element_token` from the element table, or the
///   `(x, y)` of a coordinate click resolved by hit test;
/// - **`browser_click`** — the `ref` from the recorded snapshot table, or
///   (only when no `ref` exists) the model's `element` label;
/// - **`drag`** (driver and `browser_drag`) — both endpoints
///   (`from`/`to`, `start`/`end`, `source`/`target`, or `startRef`/
///   `endRef` on the browser clone), since either side can be the
///   class-bearing element;
/// - **`press_key`/`hotkey`/`browser_press_key`** — an Enter-like key
///   commits a form: the focused (or last-interacted) element's name plus
///   the `confirm` target, so the policy table sees both signals and picks
///   its own precedence;
/// - **`batch_actions`** — every `steps[]`/`actions[]` click-family step,
///   recursively resolved, because the batch name alone proved nothing
///   about the eight clicks inside it;
/// - **`computer_act`** — the semantic batch: every click-family step's own
///   target (a token, or an `x,y` pair), resolved against the same pre-tree a
///   click uses, plus the focus + `confirm` pair for an Enter-like key step.
///   The first target-bearing step is what makes the resolution *required*
///   under Otomatik; a later `Delete` click is reported too, so it cannot ride
///   in behind an earlier harmless step.
///
/// Names are returned raw (as the UI spells them) so the policy table's
/// own word matching — including inflected forms — sees exactly what the
/// user sees.
fn collect_target_names(
    server_id: &str,
    raw_tool: &str,
    args: &Value,
    control: Option<&dyn ComputerControlPort>,
    bot_id: &str,
    names: &mut Vec<String>,
    depth: u8,
) {
    // One nesting level is what a batch is; anything deeper is not a
    // shape this gate dispatches.
    if depth > 1 {
        return;
    }
    let browser = server_id.starts_with("browser-");
    match raw_tool {
        "click" | "double_click" | "right_click" | "browser_click" => {
            if browser {
                let table = browser_table_for(control, bot_id, server_id);
                if let Some(name) = browser_target_name(args, table.as_ref()) {
                    push_unique(names, name);
                }
                return;
            }
            let observation = control.and_then(|control| control.observation(bot_id));
            push_point_name(observation.as_ref(), target_point(args), names);
        }
        "drag" | "browser_drag" => {
            if browser {
                // The browser clone's drag names its endpoints by `ref`
                // (`startRef`/`endRef`); an unprovable one contributes
                // nothing.
                let table = browser_table_for(control, bot_id, server_id);
                for key in ["startRef", "endRef", "fromRef", "toRef"] {
                    let reference = args
                        .get(key)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|reference| !reference.is_empty());
                    let name = reference
                        .and_then(|reference| {
                            table
                                .as_ref()
                                .and_then(|table| table.element_for_ref(reference))
                        })
                        .and_then(element_name);
                    if let Some(name) = name {
                        push_unique(names, name);
                    }
                }
                return;
            }
            let observation = control.and_then(|control| control.observation(bot_id));
            for key in ["from", "to", "start", "end", "source", "target"] {
                if let Some(value) = args.get(key) {
                    push_point_name(observation.as_ref(), target_point(value), names);
                }
            }
            // A flattened drag (`{element_token: grab}`) carries its grab
            // point at the top level.
            push_point_name(observation.as_ref(), target_point(args), names);
        }
        "press_key" | "hotkey" | "browser_press_key" => {
            if !is_enter_like_key(raw_tool, args) {
                return;
            }
            // The browser table carries no focus bit, and a bot's stale
            // window table must never name a page control: a browser key
            // contributes the `confirm` marker alone.
            let target = if browser {
                None
            } else {
                control
                    .and_then(|control| control.observation(bot_id))
                    .and_then(|observation| {
                        focused_element_name(&observation)
                            .or_else(|| last_interaction_element_name(&observation))
                    })
            };
            if let Some(name) = target {
                push_unique(names, name);
            }
            push_unique(names, CONFIRM_TARGET_NAME.to_string());
        }
        "batch_actions" => {
            for key in ["steps", "actions"] {
                let Some(steps) = args.get(key).and_then(Value::as_array) else {
                    continue;
                };
                for step in steps {
                    let step_tool = step
                        .get("tool")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|tool| !tool.is_empty());
                    let step_args = step.get("args").unwrap_or(step);
                    if let Some(step_tool) = step_tool {
                        collect_target_names(
                            server_id,
                            step_tool,
                            step_args,
                            control,
                            bot_id,
                            names,
                            depth + 1,
                        );
                    }
                }
            }
        }
        "computer_act" => {
            // The semantic batch: the tool name alone proves nothing about
            // the steps inside it, exactly like `batch_actions`. Every
            // click-family step is resolved against the same pre-tree a
            // click uses (token → element table, `x,y` target → hit test),
            // and an Enter-like key step contributes the focus fallback plus
            // the `confirm` marker the driver key rule uses. A batch the
            // engine's own parser rejects contributes nothing: the target is
            // then unproven, which under Otomatik is itself evidence
            // (`unresolved_target`), never a silent pass.
            let Ok(steps) = kumo_computer::semantic::parse_act_steps(args) else {
                return;
            };
            let observation = control.and_then(|control| control.observation(bot_id));
            for step in &steps {
                match step.verb {
                    kumo_computer::semantic::StepVerb::Click
                    | kumo_computer::semantic::StepVerb::DoubleClick
                    | kumo_computer::semantic::StepVerb::RightClick => {
                        if let Some(target) = step.target.as_deref() {
                            push_point_name(
                                observation.as_ref(),
                                act_step_point(target),
                                names,
                            );
                        }
                    }
                    kumo_computer::semantic::StepVerb::PressKey
                    | kumo_computer::semantic::StepVerb::Hotkey => {
                        if !is_enter_like_key("hotkey", &enter_key_args(step)) {
                            continue;
                        }
                        if let Some(name) = observation.as_ref().and_then(|observation| {
                            focused_element_name(observation)
                                .or_else(|| last_interaction_element_name(observation))
                        }) {
                            push_unique(names, name);
                        }
                        push_unique(names, CONFIRM_TARGET_NAME.to_string());
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// The step's `keys` text as the argument shape [`is_enter_like_key`] reads
/// (one string, comma or `+` separated: `Enter`, `ctrl+Enter`).
fn enter_key_args(step: &kumo_computer::semantic::ActStep) -> Value {
    serde_json::json!({ "key": step.keys.clone().unwrap_or_default() })
}

/// One `computer_act` step target as a resolvable point: an `x,y` pair
/// (window coordinate space, like a coordinate click) or the
/// `element_token` the step names. The parser is the semantic engine's own
/// coordinate shape (`12,34` / `12 34`), so a target the engine accepts is
/// classified here too.
fn act_step_point(target: &str) -> Option<TargetPoint<'_>> {
    let parts: Vec<&str> = target
        .split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() == 2 {
        if let (Ok(x), Ok(y)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
            if x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 {
                return Some(TargetPoint::Point(x, y));
            }
        }
    }
    Some(TargetPoint::Token(target))
}

/// The name(s) of the element a mutation call targets, or `None` when none
/// can be resolved.
///
/// A `computer-` click resolves its target from the last observation
/// (token, or hit test for a coordinate click). A `browser_` click
/// resolves the snapshot `ref`, falling back to the model's `element`
/// only when no `ref` exists. A `text`/`set_value` write is *not* a send —
/// typing into a field labelled "Send" is not pressing it — so those stay
/// out. A `drag` resolves both endpoints, an Enter-like `press_key`/
/// `hotkey` yields focus + `confirm`, and a `batch_actions` call yields
/// every click-family step inside it.
///
/// Multiple resolved names are returned space-joined, in the order the
/// steps run; the policy side matches them against its own class table,
/// whose detection order picks the single highest class. That is how a
/// batch reports the most severe target it contains.
///
/// The caller (the approval gate) uses this only to *escalate* a call into
/// the sert-sınıf baseline; nothing here can widen an exemption, and a
/// missing name (unwired control, no read, stale snapshot, unprovable ref)
/// is a missing signal, never a fabricated one.
pub(crate) fn mutation_target_element_name(
    server_id: &str,
    raw_tool: &str,
    args: &Value,
    control: Option<&dyn ComputerControlPort>,
    bot_id: &str,
) -> Option<String> {
    let mut names = Vec::new();
    collect_target_names(server_id, raw_tool, args, control, bot_id, &mut names, 0);
    if names.is_empty() {
        None
    } else {
        Some(names.join(" "))
    }
}

/// Playwright's form writes: a `browser-` clone types into a page field
/// exactly like the driver's `type_text`/`set_value`, so the same §8
/// classification governs them.
fn is_browser_form_write_tool(raw_tool: &str) -> bool {
    matches!(raw_tool, "browser_type" | "browser_fill_form")
}

/// The `ref`s one browser form write targets: `browser_type`'s own `ref`,
/// or every `fields[].ref` of `browser_fill_form`.
///
/// `None` when the call does not name its targets completely — a fill with
/// one ref-less field is unprovable as a whole, because the un-named field
/// could be the password box.
fn browser_form_write_refs<'a>(raw_tool: &str, args: &'a Value) -> Option<Vec<&'a str>> {
    match raw_tool {
        "browser_type" => args
            .get(BROWSER_REF_ARG)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|reference| !reference.is_empty())
            .map(|reference| vec![reference]),
        "browser_fill_form" => {
            let fields = args.get("fields").and_then(Value::as_array)?;
            if fields.is_empty() {
                return None;
            }
            let mut refs = Vec::with_capacity(fields.len());
            for field in fields {
                let reference = field
                    .get(BROWSER_REF_ARG)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|reference| !reference.is_empty())?;
                refs.push(reference);
            }
            Some(refs)
        }
        _ => None,
    }
}

/// The §8 verdict for a form write, or `None` when the target cannot be
/// proven (`None` is the fail-closed side: the caller refuses).
///
/// - `computer-` drivers: the `element_token`'s pre-tree metadata
///   ([`resolve_element_meta`] — stale/invalidated snapshots never
///   resolve) and [`classify_form_target`] over it. The password flag is
///   tri-state at parse time ([`PasswordFlag`]), so a read that did not
///   report `is_password` classifies Sensitive.
/// - `browser-` clones: the `ref`s of `browser_type`/`browser_fill_form`
///   against the recorded `browser_snapshot` table. No table, or a ref the
///   table cannot prove, is `None` — the same refusal a driver token with
///   no metadata gets.
pub(crate) fn form_write_target_sensitivity(
    server_id: &str,
    raw_tool: &str,
    args: &Value,
    control: Option<&dyn ComputerControlPort>,
    bot_id: &str,
) -> Option<Sensitivity> {
    if !is_form_write_tool(raw_tool) && !is_browser_form_write_tool(raw_tool) {
        return None;
    }
    let control = control?;
    if server_id.starts_with("browser-") {
        let table = browser_table_for(Some(control), bot_id, server_id)?;
        let refs = browser_form_write_refs(raw_tool, args)?;
        let mut verdict = Sensitivity::Normal;
        for reference in refs {
            let meta = table.element_for_ref(reference)?;
            if classify_form_target(meta) == Sensitivity::Sensitive {
                verdict = Sensitivity::Sensitive;
            }
        }
        return Some(verdict);
    }
    let observation = control.observation(bot_id)?;
    let token = args.get("element_token").and_then(Value::as_str)?;
    let meta = resolve_element_meta(&observation, token)?;
    Some(classify_form_target(meta))
}

/// The §8 verdict for a `computer_act` batch's text steps: the first step
/// whose target token the **pre-tree** proves Sensitive.
///
/// Only a proven token is refused. The semantic engine resolves a natural
/// label (`"Search box"`) itself, so a label the gate cannot classify is the
/// executor's business; inventing a fail-closed "no metadata, no write" rule
/// here would block every legitimate label-targeted write. A token the
/// pre-tree does prove sensitive (password flag tri-state, or a credential
/// name pattern) is refused before the driver ever sees the step.
fn act_batch_sensitive_write(
    args: &Value,
    observation: Option<&ObservationRecord>,
) -> Option<String> {
    let steps = kumo_computer::semantic::parse_act_steps(args).ok()?;
    let observation = observation?;
    for step in &steps {
        if !matches!(
            step.verb,
            kumo_computer::semantic::StepVerb::TypeText
                | kumo_computer::semantic::StepVerb::SetValue
        ) {
            continue;
        }
        let Some(target) = step.target.as_deref() else {
            continue;
        };
        let Some(meta) = resolve_element_meta(observation, target) else {
            continue;
        };
        if classify_form_target(meta) == Sensitivity::Sensitive {
            return Some(format!("{}:{}", step.verb.as_str(), meta.element_token));
        }
    }
    None
}

/// Arguments for one `computer-` driver call: the model's own `risk` claim is
/// removed before dispatch.
///
/// `risk` is a KumoBot gate argument
/// ([`crate::policy::DECLARED_RISK_ARG`]), read by the approval gate from the
/// call's original arguments. A cua-driver tool with a strict input schema may
/// reject an unknown field (and then the model has to retry against a refusal
/// it cannot understand), so the dispatch copy never carries it. Everything
/// else is preserved byte-for-byte, and the original value stays untouched for
/// the audit row and the approval card — both were already built from it.
///
/// A `batch_actions` call carries the same gate argument one level down,
/// inside its `steps[]`/`actions[]` (the model annotates each step with the
/// risk it claims): those copies are stripped too, otherwise the claim
/// reaches the driver as an unknown step field. Only `steps`/`actions`
/// entries are touched — a nested object the driver owns keeps its own
/// `risk` key untouched.
pub(crate) fn driver_dispatch_args(args: &Value) -> Value {
    let Some(object) = args.as_object() else {
        return args.clone();
    };
    let mut stripped = object.clone();
    let mut changed = stripped.remove(crate::policy::DECLARED_RISK_ARG).is_some();
    for key in ["steps", "actions"] {
        if let Some(Value::Array(steps)) = stripped.get_mut(key) {
            for step in steps.iter_mut() {
                changed |= strip_step_risk(step);
            }
        }
    }
    if !changed {
        return args.clone();
    }
    Value::Object(stripped)
}

/// Removes one gate `risk` claim from a batch step (at the step itself and
/// inside its `args` object). Returns whether anything was removed.
fn strip_step_risk(step: &mut Value) -> bool {
    let Some(step) = step.as_object_mut() else {
        return false;
    };
    let mut changed = step.remove(crate::policy::DECLARED_RISK_ARG).is_some();
    if let Some(Value::Object(step_args)) = step.get_mut("args") {
        changed |= step_args.remove(crate::policy::DECLARED_RISK_ARG).is_some();
    }
    changed
}

/// The `(server_id, raw_tool)` pair of a `computer-` driver call, or
/// `None` for every other tool (general MCP, `browser-` surface, builtin).
pub(crate) fn computer_driver_call(tool_name: &str) -> Option<(String, String)> {
    let server_id = mcp_server_id_from_tool_name(tool_name)?;
    if !server_id.starts_with("computer-") {
        return None;
    }
    let raw_tool = mcp_tool_segment_from_tool_name(tool_name)?;
    Some((server_id.to_string(), raw_tool.to_string()))
}

/// One payload call under a timeout, errors phrased like the existing
/// dispatch arm (`external tool '<name>' error: ...`).
async fn call_payload(
    provider: &dyn ExternalToolProvider,
    exposed_name: &str,
    args: Value,
    timeout: Duration,
) -> Result<ToolCallPayload, String> {
    let name = exposed_name.to_string();
    tools::with_tool_timeout(exposed_name, timeout, async move {
        provider
            .call_tool_payload(&name, args)
            .await
            .map_err(|e| format!("external tool '{name}' error: {e}"))
    })
    .await
}

/// Wall-clock milliseconds since `started`, saturating instead of panicking
/// (a clock jump must degrade the measurement, never the turn).
fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Which wiring carried this driver call: `in_process` or `proxy_relay`.
///
/// Structural answer for the native gate: `execute_computer_tool_call` is
/// reached only from the in-process tool loop (`tool_exec.rs`), while the
/// relay (`kumod computer-proxy`) answers through
/// `computer_middleware::execute_computer_tool` inside its own process and
/// never calls this function — so a call logged here always travelled the
/// manager → middleware → driver-child path in this process. A relayed call
/// cannot reach this line at all, which is why `unknown` would erase the
/// only label we have.
///
/// To turn this into a measured fact rather than a structural one, the
/// wiring has to be visible at this boundary: either `ExternalToolProvider`
/// grows a `wiring()` method (`kumo-provider/src/types.rs`) or the gate
/// receives the server's `McpServerConfig` (whose `command`/args carry the
/// `computer-proxy` arg0 for relay configs). Both are out of this file.
fn driver_wiring_label() -> &'static str {
    "in_process"
}

/// The post observation a `batch_actions` call already made for itself.
///
/// A batch that ended with `observe_after` ran one `get_window_state` and
/// reports that read's structured payload under
/// `structuredContent.observation` (with `observed: true`). That IS the
/// gate's §6.2 step 3 post-read: consuming it keeps the mutation at exactly
/// one full tree walk instead of re-walking right after the batch.
///
/// Only a usable record counts: no pid/window/revision means the read did
/// not really observe a window, and the gate then takes its own post-read.
fn batch_embedded_observation(payload: &ToolCallPayload) -> Option<ObservationRecord> {
    let structured = payload.structured.as_ref()?;
    if structured.get("observed").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let observation = structured.get("observation")?.clone();
    if !observation.is_object() {
        return None;
    }
    let record = observation_from_payload(
        &ToolCallPayload {
            text: String::new(),
            is_error: false,
            images: Vec::new(),
            structured: Some(observation),
        },
        false,
    );
    let usable = record.pid.is_some()
        && record.window_id.is_some()
        && record.ui_tree_revision.is_some();
    usable.then_some(record)
}

/// Builds the observation record from one read payload. Revision,
/// snapshot and element fields come from `structuredContent` (§1.8) —
/// never parsed out of the text rendering. `snapshot_id` is recorded
/// only so later `element_token`s can be resolved against it (§8); it is
/// not a change signal.
fn observation_from_payload(payload: &ToolCallPayload, desktop: bool) -> ObservationRecord {
    let mut record = ObservationRecord {
        // Only desktop reads carry a fingerprint: a window read's hash
        // must never become (or overwrite) the desktop baseline.
        fingerprint: if desktop {
            desktop_fingerprint(payload)
        } else {
            None
        },
        desktop,
        ..ObservationRecord::default()
    };
    let Some(structured) = payload.structured.as_ref() else {
        return record;
    };
    // Top-level is the driver's shape (05a-fresh-state evidence); the
    // nested `state` fallback covers wrappers that nest the same fields.
    let field = |key: &str| {
        structured
            .get(key)
            .or_else(|| structured.get("state").and_then(|state| state.get(key)))
    };
    record.pid = field("pid")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    record.window_id = field("window_id").and_then(Value::as_i64);
    record.ui_tree_revision = field("ui_tree_revision").and_then(Value::as_u64);
    record.content_only = !desktop
        && field("content_only_applied")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    record.compact = !desktop
        && field("compact_applied")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    record.snapshot_id = field("snapshot_id")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(invalidated) = field("invalidated_snapshot_ids").and_then(Value::as_array) {
        record.invalidated_snapshot_ids = invalidated
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    if let Some(elements) = field("elements").and_then(Value::as_array) {
        for element in elements {
            let Some(element_token) = element.get("element_token").and_then(Value::as_str) else {
                continue;
            };
            // §8 tri-state: a read that did not say reads as sensitive
            // (`is_password: true`), never as "plain".
            let password = PasswordFlag::from_payload(element.get("is_password"));
            record.facts.push(ElementFacts {
                element_token: element_token.to_string(),
                password,
                frame: element.get("frame").and_then(ElementFrame::from_value),
                focused: element
                    .get("focused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
            record.elements.push(ElementMeta {
                element_token: element_token.to_string(),
                role: element
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                name: element
                    .get("name")
                    .or_else(|| element.get("label"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
                is_password: password.is_sensitive(),
                value: element
                    .get("value")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
    }
    record
}

/// Drops per-read volatile identity keys before fingerprinting: the
/// driver mints a fresh `snapshot_id` (and snapshot-prefixed element
/// tokens) on every read, so hashing them would report a change on
/// every desktop read even when the frame is identical.
fn strip_fingerprint_volatile(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut filtered = serde_json::Map::new();
            for (key, entry) in map {
                if matches!(
                    key.as_str(),
                    "snapshot_id" | "element_token" | "invalidated_snapshot_ids"
                ) {
                    continue;
                }
                filtered.insert(key.clone(), strip_fingerprint_volatile(entry));
            }
            Value::Object(filtered)
        }
        Value::Array(items) => Value::Array(items.iter().map(strip_fingerprint_volatile).collect()),
        other => other.clone(),
    }
}

/// Desktop-path fingerprint (§6.2): FNV over the image blocks' base64
/// text plus the stable structured fields — volatile per-read identity
/// (`snapshot_id`, element tokens) is excluded, so the same frame
/// fingerprints alike across reads and any visible change differs.
/// `None` when the payload carries neither (nothing comparable,
/// honestly `Unverified`).
fn desktop_fingerprint(payload: &ToolCallPayload) -> Option<u64> {
    let mut bytes: Vec<u8> = Vec::new();
    for image in &payload.images {
        bytes.extend_from_slice(image.data_base64.as_bytes());
    }
    if let Some(structured) = payload.structured.as_ref() {
        let stable = strip_fingerprint_volatile(structured);
        let empty = matches!(&stable, Value::Null)
            || matches!(&stable, Value::Object(map) if map.is_empty());
        if !empty {
            if let Ok(text) = serde_json::to_string(&stable) {
                bytes.extend_from_slice(text.as_bytes());
            }
        }
    }
    if bytes.is_empty() {
        None
    } else {
        Some(frame_fingerprint(&bytes))
    }
}

/// The index segment of an element token (`<snapshot>:<index>`), when
/// the token carries one.
fn token_index_suffix(token: &str) -> Option<&str> {
    token.rsplit_once(':').map(|(_, suffix)| suffix)
}

/// `true` when the driver reported a value readback for this write
/// (§6.2 step 4): `evidence[].kind == "value_readback"` on the mutation
/// payload, or the written value visible on the target element in the
/// post tree.
///
/// Post-tree identity is snapshot-independent on purpose: the driver
/// mints a new snapshot on every read, so comparing the args token
/// (old snapshot) with post tokens byte-for-byte can never match. The
/// same element is instead identified by its index suffix plus the
/// pre-tree role, with the written value itself carried in the post
/// tree as the readback. A token without an index suffix falls back
/// to an exact token match (a stable id, matched in the current tree).
fn value_readback_visible(
    mutation_payload: &ToolCallPayload,
    pre: Option<&ObservationRecord>,
    post: Option<&ObservationRecord>,
    args: &Value,
) -> bool {
    if let Some(evidence) = mutation_payload
        .structured
        .as_ref()
        .and_then(|s| s.get("evidence"))
        .and_then(Value::as_array)
    {
        if evidence
            .iter()
            .any(|entry| entry.get("kind").and_then(Value::as_str) == Some("value_readback"))
        {
            return true;
        }
    }
    let (Some(token), Some(written)) = (
        args.get("element_token").and_then(Value::as_str),
        args.get("text")
            .or_else(|| args.get("value"))
            .and_then(Value::as_str),
    ) else {
        return false;
    };
    let Some(post) = post else {
        return false;
    };
    let target_role = pre
        .and_then(|observation| resolve_element_meta(observation, token))
        .map(|meta| meta.role.clone());
    post.elements.iter().any(|element| {
        if element.value.as_deref() != Some(written) {
            return false;
        }
        let same_element = match token_index_suffix(token) {
            Some(index) => token_index_suffix(&element.element_token) == Some(index),
            None => element.element_token == token,
        };
        same_element
            && target_role
                .as_ref()
                .is_none_or(|role| role.is_empty() || *role == element.role)
    })
}

/// Resolves the pre-tree metadata for a form-write token (§8): the
/// token must belong to the last observation's snapshot and must not be
/// in its invalidated list. Any gap means "no metadata" -> fail-closed.
fn resolve_element_meta<'a>(
    observation: &'a ObservationRecord,
    token: &str,
) -> Option<&'a ElementMeta> {
    // A token without ':' carries no snapshot to check; its exact match
    // against the current observation's elements (below) is the gate.
    // Snapshot-carrying tokens must additionally be current and not
    // invalidated — a stale or invalidated prefix never resolves, even
    // if an identical token string sits in the element list.
    let token_snapshot = token.rsplit_once(':').map(|(snapshot, _)| snapshot);
    if let Some(snapshot) = token_snapshot {
        if observation
            .invalidated_snapshot_ids
            .iter()
            .any(|invalidated| invalidated == snapshot)
        {
            return None;
        }
        if let Some(current) = observation.snapshot_id.as_deref() {
            if current != snapshot {
                return None;
            }
        }
    }
    observation
        .elements
        .iter()
        .find(|element| element.element_token == token)
}

/// Pre-approval refusals for a computer-driver call: the §7 mode rule
/// (the driver surface exists only in Bilgisayarım/Sanal Makine mode)
/// and the §4.2 unwired-control refusal. `tool_exec` checks this at
/// the dispatch surface BEFORE the three-mode approval gate (HerŞeyiSor /
/// Otomatik / Açık) asks, so the user is never prompted for a call that
/// cannot run; this gate re-checks it (with `control_wired = true`, since
/// it holds a live control) as defense in depth. Advertise parity is
/// untouched: the surface/advertise verdicts in `mcp_surface` do not
/// consult this.
pub(crate) fn computer_driver_preflight_denial(
    mode: ComputerMode,
    raw_tool: &str,
    control_wired: bool,
) -> Option<String> {
    match mode {
        ComputerMode::Computer => {
            if control_wired {
                None
            } else {
                Some(CONTROL_UNWIRED_REFUSAL.to_string())
            }
        }
        ComputerMode::Vm => Some(
            "VM supervisor is not provisioned yet; refusing to drive host desktop".to_string(),
        ),
        ComputerMode::Browser => Some(format!(
            "computer driver is only available in Bilgisayarım/Sanal Makine mode; \
             this bot is in Browser mode (tool '{raw_tool}' rejected)"
        )),
        ComputerMode::Off => Some(format!("computer mode is Off (tool '{raw_tool}' rejected)")),
    }
}

/// Pre-approval refusal for the bot's flight mode: [`ComputerFlightConfig`]
/// decides *how* a call may be delivered and *whether* it may mutate at all,
/// a separate axis from the surface mode and from the approval level.
///
/// The classification is the engine's own (`kumo_computer::flight`), so the
/// gate cannot drift from the step executor that will really run the call:
///
/// - `None`/`Drive`: nothing is refused — byte-identical to every bot stored
///   before this field existed.
/// - `DryRun`: no mutation runs; reads stay free so the plan needs the
///   observation.
/// - `Guide`: no mutation is withheld silently — the refusal says the target
///   is highlighted for the user instead.
/// - `Background`: a step that needs the user's cursor/focus is refused, and
///   the reason names `Drive` as the fix.
///
/// The gate's own mutation set is the floor for driver verbs
/// ([`is_mutation_tool`]): a name the engine's verb table has never heard of
/// is still a mutation here, while a name the gate knows as a *read*
/// (`wait_for_change`, `bring_to_front`) stays free even though the engine
/// cannot classify it. `computer_act` is classified by its **steps**: the
/// batch needs the foreground only when one of its steps does.
///
/// Every reason carries a stable code (`dry_run_refused`,
/// `guide_mutation_withheld`, `background_foreground_unavailable`) and the
/// refused tool name. The `DryRun` line keeps the model-facing
/// [`DRY_RUN_REFUSAL`] prefix the transcript and its tests pin.
///
/// `args` is the call's own argument object (the gate's copy; the `risk`
/// claim has already been stripped by `tool_exec`, the `steps` have not).
///
/// `tool_exec` checks this at the dispatch surface **before** the three-mode
/// approval gate, so the user is never prompted for a call that will not
/// run; [`execute_computer_tool_call`] re-checks it as defense in depth.
///
/// Deliberately outside the approval/audit path: the refusal itself is not an
/// action, so no `ComputerAction` row and no `computer-action-audit` line is
/// written — the transcript carries the plan and this refusal, which is the
/// whole record of a turn that did not act.
pub(crate) fn computer_flight_denial(
    flight: Option<&ComputerFlightConfig>,
    raw_tool: &str,
    args: &Value,
) -> Option<String> {
    let flight = flight?;
    let mode = flight.effective_mode();
    if mode == ComputerFlightMode::Drive {
        return None;
    }
    let (class, verb) = gate_flight_class(raw_tool, args);
    let refused = match mode {
        // A plan-only flight never mutates: `computer_act` is a mutation by
        // definition (its batch may click), so it is refused whatever its
        // steps are.
        ComputerFlightMode::DryRun | ComputerFlightMode::Guide => class != StepClass::Read,
        ComputerFlightMode::Background => class == StepClass::ForegroundRequired,
        ComputerFlightMode::Drive => false,
    };
    if !refused {
        return None;
    }

    // The reason text comes from the engine for the verb that actually
    // forced the refusal, so the code is one source. Only when the engine
    // cannot classify that verb (the gate's own set is wider than the
    // engine's table) does the refusal fall back to the stable
    // `flight_refused` code — never to a silent `None` that would let the
    // call run.
    let engine_verb = if class == StepClass::ForegroundRequired
        && kumo_computer::flight::step_class(&verb) != StepClass::ForegroundRequired
    {
        // Canonical foreground verb: the batch needs the foreground because
        // of a step like this, and the engine's message names it.
        "click".to_string()
    } else if kumo_computer::flight::step_class(&verb) == StepClass::Read {
        "scroll".to_string()
    } else {
        verb
    };
    let reason = match kumo_computer::flight::flight_denial(Some(flight), &engine_verb) {
        Some(reason) => reason,
        None => format!(
            "flight_refused: this bot flies in {} and `{raw_tool}` is not permitted (tool \
             '{raw_tool}' rejected)",
            kumo_computer::flight::flight_label(Some(flight))
        ),
    };
    if mode == ComputerFlightMode::DryRun {
        return Some(format!(
            "{DRY_RUN_REFUSAL} — {reason} (tool '{raw_tool}' rejected)"
        ));
    }
    Some(format!("{reason} (tool '{raw_tool}' rejected)"))
}

/// The step class the *gate* sees for one call, plus the verb that produced
/// it (the engine's text names that verb).
///
/// Reads the gate knows by construction stay [`StepClass::Read`] even when
/// the engine's verb table cannot classify them (`wait_for_change` is a read
/// that clears the taze-okuma lock; refusing it under `DryRun` would take the
/// recovery path away from a bot that never mutates). Everything in
/// [`is_mutation_tool`] takes the engine's verdict for that verb — so a click
/// is `ForegroundRequired` while a scroll is a background-able `Mutate`. A
/// semantic batch takes the worst class of its steps.
fn gate_flight_class(raw_tool: &str, args: &Value) -> (StepClass, String) {
    let raw_tool = mcp_tool_segment_from_tool_name(raw_tool).unwrap_or(raw_tool);
    if raw_tool == SEMANTIC_ACT_TOOL {
        return act_batch_class(args);
    }
    if !is_mutation_tool(raw_tool) {
        return (StepClass::Read, raw_tool.to_string());
    }
    let class = kumo_computer::flight::step_class(raw_tool);
    // A name this gate already knows as a mutation can never be a free read,
    // whatever the engine's (necessarily partial) verb table says about it.
    if class == StepClass::Read {
        return (StepClass::Mutate, raw_tool.to_string());
    }
    (class, raw_tool.to_string())
}

/// The one mutating semantic tool (proto `COMPUTER_SEMANTIC_TOOLS`'s action
/// arm): a batch of typed steps, classified by the worst step it contains.
const SEMANTIC_ACT_TOOL: &str = "computer_act";

/// Worst step class in one `computer_act` batch, plus the verb that produced
/// it.
///
/// The batch is a mutation by definition (it may click), so the floor is
/// [`StepClass::Mutate`]. A batch the engine's parser rejects is
/// `ForegroundRequired` on purpose: an unreadable batch might hold a click,
/// and an unknown step must never be treated as a free read or as a
/// background-able action.
fn act_batch_class(args: &Value) -> (StepClass, String) {
    let Ok(steps) = kumo_computer::semantic::parse_act_steps(args) else {
        return (
            StepClass::ForegroundRequired,
            SEMANTIC_ACT_TOOL.to_string(),
        );
    };
    let mut first_mutation: Option<&'static str> = None;
    for step in &steps {
        match kumo_computer::flight::step_class(step.verb.as_str()) {
            StepClass::ForegroundRequired => {
                return (StepClass::ForegroundRequired, step.verb.as_str().to_string());
            }
            StepClass::Mutate => {
                first_mutation.get_or_insert(step.verb.as_str());
            }
            StepClass::Read => {}
        }
    }
    (
        StepClass::Mutate,
        first_mutation.unwrap_or(SEMANTIC_ACT_TOOL).to_string(),
    )
}

/// Visual-input policy for one gate call (Faz D §4.4, O-D5): the bot
/// opt-in (`ComputerConfig.visual_input`, default off) AND the model
/// vision capability must both pass — fail-closed, so `None`
/// (unknown) never admits an image.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VisualPolicy {
    pub enabled: bool,
    pub supports_vision: Option<bool>,
}

impl VisualPolicy {
    pub fn allows(self) -> bool {
        self.enabled && self.supports_vision == Some(true)
    }
}

/// Static vision-capability inference by model-id family, mirroring
/// the `kumo-provider` catalog's fail-closed convention
/// (`context_window_for` returns `None` for unknown families instead
/// of guessing): well-known multimodal families read `Some(true)`,
/// everything else — including unknown/proxied ids — reads `None`
/// (unknown), which the gate treats as "no image, text only". The
/// live per-model `supports_vision` from `/models` remains the
/// source of truth when the agent grows a catalog handle; until
/// then this inference is the gate's only signal, and the bot opt-in
/// still defaults off.
pub fn resolve_supports_vision(model_id: &str) -> Option<bool> {
    let id = model_id.trim().to_ascii_lowercase();
    let leaf = id.rsplit('/').next().unwrap_or(id.as_str());
    if leaf.is_empty() {
        return None;
    }
    // Embedding models are not chat models at all: a `gpt-4o-embedding`-style
    // id must never inherit vision from its chat-family prefix (provider 400).
    if leaf
        .split(['-', '.', '_', ':'])
        .any(|segment| segment == "embedding" || segment == "embeddings")
    {
        return None;
    }
    // Anchored family prefix + boundary only: a family name occurring
    // anywhere else (`...-claude-paraphrase`, `my-gpt-4o-...`) proves
    // nothing about the leaf's actual family.
    if is_vision_claude(leaf)
        || (family_prefix(leaf, "gemini")
            && leaf
                .get(7..)
                .and_then(|rest| rest.chars().next())
                .is_some_and(|c| c.is_ascii_digit()))
        || family_prefix(leaf, "gpt-4o")
        || family_prefix(leaf, "gpt-5")
        || family_prefix(leaf, "chatgpt-4o")
        // OpenAI reasoning families (`o1`, `o3`, `o4-mini`) are multimodal.
        || family_prefix(leaf, "o1")
        || family_prefix(leaf, "o3")
        || family_prefix(leaf, "o4")
    {
        return Some(true);
    }
    None
}

/// `leaf == prefix`, or `prefix` immediately followed by a boundary
/// character (`-`, `.`, `_`, `:` — e.g. the `:free` suffix some routers
/// append). `gpt-4o-mini` matches `gpt-4o`; `gpt-4oops` does not.
fn family_prefix(leaf: &str, prefix: &str) -> bool {
    leaf == prefix
        || leaf
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with(['-', '.', '_', ':']))
}

/// Vision-capable Claude generations only: `claude-3*` (`claude-3-5-sonnet`)
/// and the named `claude-{sonnet,opus,haiku}-<gen>=4+` ids
/// (`claude-sonnet-4-20250514`, `claude-opus-4-6`). The text-only Claude 2
/// line (`claude-2.1`, `claude-instant-1.2`) and `claude-20...` digit runs
/// stay unknown (fail-closed).
fn is_vision_claude(leaf: &str) -> bool {
    let Some(rest) = leaf.strip_prefix("claude-") else {
        return false;
    };
    // Leading version number: one digit, then a boundary or end.
    let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len == 1 {
        let generation = rest.as_bytes()[0] - b'0';
        let after = &rest[1..];
        return generation >= 3 && (after.is_empty() || after.starts_with(['-', '.', '_', ':']));
    }
    // Named family: `sonnet-4…`, `opus-4…`, `haiku-4…` (generation >= 4).
    for family in ["sonnet", "opus", "haiku"] {
        if let Some(after) = rest
            .strip_prefix(family)
            .and_then(|tail| tail.strip_prefix('-'))
        {
            let version_len = after.bytes().take_while(|b| b.is_ascii_digit()).count();
            if version_len > 0 {
                if let Ok(generation) = after[..version_len].parse::<u32>() {
                    let tail = &after[version_len..];
                    if generation >= 4
                        && (tail.is_empty() || tail.starts_with(['-', '.', '_', ':']))
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Base64 length ceiling for one forwarded image block, mirroring the
/// producing side's cap (`kumo-mcp` manager: at most one block, at
/// most 1 MiB of base64).
const MAX_VISUAL_INPUT_BASE64_LEN: usize = 1024 * 1024;

/// Picks the image blocks of `payload` that may reach the model under
/// `policy` (Faz D §4.4): at most one block, only when the policy
/// allows, only within the size ceiling. An oversized block is
/// dropped with an honest text note appended to `text`; a block the
/// vision capability blocks is dropped silently for the text path
/// (plus one WARN, §4.4) — the text itself is never altered.
fn forwardable_images(
    payload: &ToolCallPayload,
    policy: VisualPolicy,
    text: &mut String,
) -> Vec<ToolImageBlock> {
    let Some(image) = payload.images.first() else {
        return Vec::new();
    };
    if !policy.allows() {
        // Opt-in off is the user's standing choice (silent); an
        // unconfirmed vision capability on an opted-in bot is the
        // §4.4 WARN case.
        if policy.enabled {
            tracing::warn!(
                mime = %image.mime,
                "visual input dropped: model vision capability is not confirmed (fail-closed)"
            );
        }
        return Vec::new();
    }
    if image.data_base64.len() > MAX_VISUAL_INPUT_BASE64_LEN {
        text.push_str("\n[screenshot omitted: exceeds the 1 MiB visual-input limit]");
        return Vec::new();
    }
    vec![image.clone()]
}

/// The immutable identity of one gate call.
///
/// Every exit writes through it — the refusal arms as well as the surviving
/// mutation path — so a refused call leaves the same shape of record as a
/// performed one: one `ActionRecord` (the last-action pill and the DTO) and
/// one SixClocks line. The alternative (only the happy path measured) made a
/// denial indistinguishable from "the driver was never asked", which is
/// exactly the question a takeover/refusal investigation asks first.
struct GateRecord<'a> {
    control: &'a dyn ComputerControlPort,
    six_clocks: Option<&'a kumo_computer::clocks::SixClocksSink>,
    bot_id: &'a str,
    turn_id: Option<&'a str>,
    action_id: &'a str,
    raw_tool: &'a str,
    flight_label: &'static str,
    /// Gate entry, for the `total_ms` of a call that never parked.
    started: Instant,
}

impl GateRecord<'_> {
    /// Emits a SixClocks telemetry entry without touching `last_action`.
    fn record_clocks(
        &self,
        outcome: ControlOutcome,
        observe_ms: Option<u64>,
        dispatch_ms: Option<u64>,
        total_ms: u64,
    ) {
        if let Some(sink) = self.six_clocks {
            sink.record(&kumo_computer::clocks::SixClocksEntry {
                timestamp: chrono::Utc::now().to_rfc3339(),
                bot_id: self.bot_id.to_string(),
                turn_id: self.turn_id.map(str::to_string),
                action_id: self.action_id.to_string(),
                tool_name: self.raw_tool.to_string(),
                driver_wiring: kumo_computer::clocks::DriverWiring::InProcess,
                flight_mode: self.flight_label.to_string(),
                outcome: outcome.log_label().to_string(),
                observe_ms,
                transport_ms: None,
                infer_ms: None,
                dispatch_ms,
                settle_ms: None,
                feedback_ms: None,
                approval_ms: None,
                total_ms: Some(total_ms),
            });
        }
    }

    /// One `ActionRecord` plus one clocks entry for this call's true outcome.
    ///
    /// A phase that was never measured stays `None`: coercing it to `0`
    /// would report a driver round trip that did not happen.
    fn record_gate_outcome(
        &self,
        outcome: ControlOutcome,
        delivery: Option<String>,
        detail: &str,
        observe_ms: Option<u64>,
        dispatch_ms: Option<u64>,
        total_ms: u64,
    ) {
        self.control.note_action(
            self.bot_id,
            ActionRecord {
                action_id: self.action_id.to_string(),
                tool: self.raw_tool.to_string(),
                outcome,
                delivery,
                detail: Some(detail.to_string()),
            },
        );
        self.record_clocks(outcome, observe_ms, dispatch_ms, total_ms);
    }

    /// A refusal that never reached the driver: nothing was measured.
    fn refuse(&self, detail: &str) {
        self.record_gate_outcome(
            ControlOutcome::Unverified,
            None,
            detail,
            None,
            None,
            elapsed_ms(self.started),
        );
    }
}

/// Executes one `computer-` driver call through the full gate and
/// returns the model-visible [`ToolCallOutcome`] (text + admitted
/// ephemeral images, Faz D §4.1). Approval has
/// already happened in `tool_exec` (§4.3 park point sits immediately
/// after the existing gate); the unwired/mode refusals and the plan-only
/// flight refusal were already checked there before approval (see
/// [`computer_driver_preflight_denial`] and [`computer_flight_denial`])
/// and are re-checked here.
///
/// `goal` is the turn's own request text, used **only** by the shadow
/// measurement arm ([`note_shadow_observation`]). It never reaches the
/// driver arguments, the approval path, the audit row or a persisted
/// message, and `None` simply leaves the observation unmeasured.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_computer_tool_call(
    provider: &dyn ExternalToolProvider,
    control: &dyn ComputerControlPort,
    cancel: &CancelToken,
    bot_id: &str,
    action_id: &str,
    server_id: &str,
    raw_tool: &str,
    exposed_name: &str,
    args: Value,
    mode: ComputerMode,
    flight: Option<ComputerFlightConfig>,
    visual_policy: VisualPolicy,
    tool_timeout: Duration,
    goal: Option<&str>,
) -> ToolCallOutcome {
    execute_computer_tool_call_with_clocks(
        provider,
        control,
        cancel,
        bot_id,
        None,
        action_id,
        server_id,
        raw_tool,
        exposed_name,
        args,
        mode,
        flight,
        visual_policy,
        tool_timeout,
        goal,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_computer_tool_call_with_clocks(
    provider: &dyn ExternalToolProvider,
    control: &dyn ComputerControlPort,
    cancel: &CancelToken,
    bot_id: &str,
    turn_id: Option<&str>,
    action_id: &str,
    server_id: &str,
    raw_tool: &str,
    exposed_name: &str,
    args: Value,
    mode: ComputerMode,
    flight: Option<ComputerFlightConfig>,
    visual_policy: VisualPolicy,
    tool_timeout: Duration,
    _goal: Option<&str>,
    six_clocks: Option<&kumo_computer::clocks::SixClocksSink>,
) -> ToolCallOutcome {
    // Every exit of this call writes one clocks line and one action row
    // through `record` (refusals included), so the ledger never depends on
    // which arm happened to return first.
    let gate_started = Instant::now();
    let record = GateRecord {
        control,
        six_clocks,
        bot_id,
        turn_id,
        action_id,
        raw_tool,
        flight_label: kumo_computer::flight::flight_label(flight.as_ref()),
        started: gate_started,
    };

    // §7 mode rule, re-checked fail-closed (already enforced before
    // approval in `tool_exec`; `control` here is wired by definition).
    if let Some(denial) = computer_driver_preflight_denial(mode, raw_tool, true) {
        record.refuse(&denial);
        return ToolCallOutcome::plain(denial, true);
    }

    // Flight, re-checked (already enforced before approval in `tool_exec`).
    // A dispatch path that skipped the surface check still cannot mutate
    // under `DryRun`/`Guide`, nor take the foreground under `Background`:
    // the classification is the engine's own, so no second list can drift.
    if let Some(denial) = computer_flight_denial(flight.as_ref(), raw_tool, &args) {
        record.refuse(&denial);
        return ToolCallOutcome::plain(denial, true);
    }

    // §1.7 defense in depth: the driver branch re-checks the **driver
    // partition** (the 39-name allowlist, the forbidden code-exec family and
    // the non-ASCII marker) so no dispatch path can reach the driver with
    // `run_script` or an unknown name.
    //
    // It deliberately asks the partition question, not the model-visibility
    // one: v2 hands the model four semantic tools and withholds every driver
    // verb from its surface ([`kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS`]),
    // while KumoBot's own middleware, the relay and the health probe still
    // execute driver verbs through this gate. "Withheld from the model" is
    // not "forbidden", and the model's own door is the surface gate
    // (`mcp_surface::computer_surface_denial`), which refuses a hidden name
    // before approval is ever asked and shares its verdict with the advertise
    // filter.
    if !is_model_surface_tool_allowed(server_id, raw_tool) {
        let denial = format!(
            "tool '{raw_tool}' is not allowed on the computer driver partition of server \
             '{server_id}' (not in the cua-driver allowlist, or a forbidden code-exec name)"
        );
        record.refuse(&denial);
        return ToolCallOutcome::plain(denial, true);
    }

    let mutation = is_mutation_tool(raw_tool);

    // A turn cancelled before this call must never dispatch, even when
    // the bot already holds control (where `wait_until_free` is ready
    // immediately and could otherwise win the race below).
    if cancel.is_cancelled() {
        record.refuse(CANCELLED_REFUSAL);
        return ToolCallOutcome::plain(CANCELLED_REFUSAL, true);
    }

    // §4.3 park: capture the epoch BEFORE waiting, then wait outside
    // the tool timeout (devralma insanın kontrolü bırakmasına kadar
    // sürer; araç zaman aşımına düşmez). The `ParkGuard` is scoped to
    // the `select!` block only, so `parked_calls` counts exactly the
    // waiting span — not the driver call or the post-read after it.
    let admitted_epoch = control.epoch(bot_id);
    // Measurement only: this `Instant` is read once into `park_ms` at the
    // end of the call and never feeds a select, a threshold or a wait.
    let park_started = Instant::now();
    let clearance = {
        let _park_guard = if control.holder(bot_id) == ComputerHolder::User {
            control.park_started(bot_id);
            Some(ParkGuard(control, bot_id))
        } else {
            None
        };
        // `biased` + cancel-first: when both arms are ready (cancel set
        // while the bot holds control), cancellation wins and the
        // mutation never runs on a cancelled turn.
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                record.refuse(CANCELLED_REFUSAL);
                return ToolCallOutcome::plain(CANCELLED_REFUSAL, true);
            }
            clearance = control.wait_until_free(bot_id, admitted_epoch) => clearance,
        }
    };
    let park_ms = elapsed_ms(park_started);
    match clearance {
        Clearance::Stopped { .. } => {
            record.refuse(STOPPED_REFUSAL);
            return ToolCallOutcome::plain(STOPPED_REFUSAL, true);
        }
        Clearance::Granted {
            epoch: granted_epoch,
        } => {
            // §4.3 bayat eylem: the world changed while this call was
            // admitted/parked (take + hand_back). A mutation must not
            // fire on the stale picture; reads proceed and clear the
            // flag (§4.4 step 4).
            if granted_epoch != admitted_epoch && mutation {
                record.refuse(FRESH_READ_REFUSAL);
                return ToolCallOutcome::plain(FRESH_READ_REFUSAL, true);
            }
        }
    }

    // §4.4 taze-okuma kilidi: the first mutation after a hand-back is
    // refused until a successful read lands. The flag stays set.
    if mutation && control.needs_fresh_read(bot_id) {
        record.refuse(FRESH_READ_REFUSAL);
        return ToolCallOutcome::plain(FRESH_READ_REFUSAL, true);
    }

    // §7 UWP/AppContainer: unmeasured target class, mutations refused;
    // reads stay free.
    if mutation && control.target_app_kind(bot_id) == ComputerAppKind::Uwp {
        record.refuse(UWP_REFUSAL);
        return ToolCallOutcome::plain(UWP_REFUSAL, true);
    }

    // Pre-action observation (§6.2 step 0): the post-state comparison
    // baseline and the form rule's classification source (§8 — the
    // PRE tree, never the post tree).
    let pre = control.observation(bot_id);

    // §8 güvenli form: text writes only against an element_token whose
    // pre-tree metadata classifies Normal. Coordinate writes carry no
    // metadata, so they are refused outright in this slice. The verdict
    // comes from one resolver for both surfaces
    // ([`form_write_target_sensitivity`]), so the driver path and the
    // browser clone cannot drift; the password signal is tri-state at
    // parse time ([`PasswordFlag`]), so a read that did not report
    // `is_password` classifies Sensitive and the write is refused.
    if is_form_write_tool(raw_tool) {
        if args.get("element_token").and_then(Value::as_str).is_none() {
            record.refuse(COORDINATE_REFUSAL);
            return ToolCallOutcome::plain(COORDINATE_REFUSAL, true);
        }
        match form_write_target_sensitivity(server_id, raw_tool, &args, Some(control), bot_id) {
            Some(Sensitivity::Sensitive) => {
                record.refuse(SENSITIVE_REFUSAL);
                return ToolCallOutcome::plain(SENSITIVE_REFUSAL, true);
            }
            Some(Sensitivity::Normal) => {}
            // The token exists but no metadata proves it (stale or
            // invalidated snapshot): no classification, no write.
            None => {
                record.refuse(META_MISSING_REFUSAL);
                return ToolCallOutcome::plain(META_MISSING_REFUSAL, true);
            }
        }
    }

    // The same §8 rule for the semantic tool: a `computer_act` batch with a
    // `type_text`/`set_value` step aimed at a token the pre-tree classifies
    // Sensitive is refused before the step executor can type into it. Only a
    // *proven* token is refused here: a step that names a natural label is
    // resolved by the executor itself, and inventing a fail-closed rule for
    // unprovable labels would block every legitimate label-targeted write.
    if raw_tool == SEMANTIC_ACT_TOOL {
        if let Some(sensitive) = act_batch_sensitive_write(&args, pre.as_ref()) {
            tracing::warn!(
                bot_id,
                step = sensitive.as_str(),
                "computer_act refused: a text step targets a sensitive field"
            );
            record.refuse(SENSITIVE_REFUSAL);
            return ToolCallOutcome::plain(SENSITIVE_REFUSAL, true);
        }
    }

    // F3 (SEC-FINAL) son holder kontrolü: `wait_until_free` Granted
    // döndükten sonra, sürücü dispatch'inden hemen önce kontrol hâlâ
    // botta mı diye ucuzca yeniden bakılır. Bu pencerede kullanıcı
    // kontrolü geri aldıysa çağrı gitmez; koşul koşulsuz olduğundan
    // okuma araçları da reddedilir ve aynı metin onlar için de
    // doğrudur (kullanıcı kontroldeyken çağrı çalıştırılmadı).
    // Pencereyi daraltır, kapatmaz: bu kontrolden
    // `call_payload` await'ine kadar kalan yarış belgeli olarak durur
    // (dispatch kilit altında değildir).
    if control.holder(bot_id) != ComputerHolder::Bot {
        record.refuse(USER_TOOK_CONTROL_REFUSAL);
        return ToolCallOutcome::plain(USER_TOOK_CONTROL_REFUSAL, true);
    }

    // Driver call (§6.2 step 1), inside the ordinary tool timeout, raced
    // against cancellation and user takeover so clicking Devral mid-call
    // aborts immediately instead of waiting up to `tool_timeout` (120 s).
    // Measurement only: `action_started` becomes `action_ms` (send + driver
    // round trip, takeover/cancel race included) and nothing reads it back.
    let action_started = Instant::now();
    let payload = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            record.refuse(CANCELLED_REFUSAL);
            return ToolCallOutcome::plain(CANCELLED_REFUSAL, true);
        }
        _ = control.wait_for_takeover(bot_id) => {
            record.refuse(USER_TOOK_CONTROL_REFUSAL);
            return ToolCallOutcome::plain(USER_TOOK_CONTROL_REFUSAL, true);
        }
        res = call_payload(provider, exposed_name, args.clone(), tool_timeout) => match res {
            Ok(payload) => payload,
            Err(error) => {
                record.refuse(&error);
                return ToolCallOutcome::plain(error, true);
            }
        },
    };
    let action_ms = elapsed_ms(action_started);
    if cancel.is_cancelled() {
        record.refuse(CANCELLED_REFUSAL);
        return ToolCallOutcome::plain(CANCELLED_REFUSAL, true);
    }
    if control.holder(bot_id) != ComputerHolder::Bot {
        record.refuse(USER_TOOK_CONTROL_REFUSAL);
        return ToolCallOutcome::plain(USER_TOOK_CONTROL_REFUSAL, true);
    }
    if payload.is_error {
        // Driver refusal (background_unavailable, window_minimized,
        // bounded codes…): passed through verbatim (§4.6 kural 4),
        // never retried, never escalated. The call *did* reach the driver
        // and came back refused, so the row and the timing line are written
        // here too — the measured phases are the ones that really elapsed.
        let detail = payload.text.lines().next().unwrap_or_default().to_string();
        record.record_gate_outcome(
            ControlOutcome::Unverified,
            structured_delivery_mode(&payload),
            &detail,
            None,
            Some(action_ms),
            elapsed_ms(gate_started),
        );
        return ToolCallOutcome::plain(
            tools::cap_tool_output(payload.text, tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES),
            true,
        );
    }
    control.note_driver_ok(bot_id);

    // §8 focus fallback: remember which element this successful mutation
    // touched. A following `press_key` Enter submits whatever holds focus,
    // and drivers do not always report a focus bit — the approval gate then
    // classifies the key against this element instead of guessing. Recorded
    // after the dispatch (and after the error return above), so a refused
    // or failed call never becomes the remembered target.
    if mutation {
        if let Some(interaction) = interaction_target(pre.as_ref(), raw_tool, &args) {
            control.note_last_interaction(bot_id, interaction);
        }
    }

    let capped_text =
        tools::cap_tool_output(payload.text.clone(), tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES);

    if !mutation {
        // §6.2 step 2: reads pass through; a successful fresh read
        // becomes the observation and clears the taze-okuma flag.
        // `bring_to_front`: non-mutation — never clears `needs_fresh_read`,
        // but updates the bound window target when foreground succeeded and
        // respects `foreground_lock_blocked` verification errors.
        if is_fresh_read_tool(raw_tool) {
            let mut obs = observation_from_payload(&payload, raw_tool == "get_desktop_state");
            if raw_tool == "get_window_state"
                && args.get("content_only").and_then(Value::as_bool) == Some(true)
            {
                obs.content_only = true;
            }
            if raw_tool == "get_window_state"
                && args.get("compact").and_then(Value::as_bool) == Some(true)
            {
                obs.compact = true;
            }
            control.note_observation(bot_id, obs);
            record.record_clocks(
                ControlOutcome::Confirmed,
                Some(action_ms),
                None,
                elapsed_ms(gate_started),
            );
        } else if raw_tool == "bring_to_front" {
            if payload
                .structured
                .as_ref()
                .and_then(|s| s.get("foreground_lock_blocked"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                // The driver answered, but its own verification says the
                // foreground was not taken: that is this call's true
                // outcome, not a silent success.
                record.record_gate_outcome(
                    ControlOutcome::Unverified,
                    structured_delivery_mode(&payload),
                    "foreground_lock_blocked",
                    None,
                    Some(action_ms),
                    elapsed_ms(gate_started),
                );
                return ToolCallOutcome::plain(capped_text, true);
            }
            if let Some((pid, window_id)) =
                structured_window_target(&payload).or_else(|| args_window_target(&args))
            {
                control.note_bound_target(bot_id, pid, window_id);
            }
        }
        // Faz D §4.4: a read tool that returned a screenshot forwards
        // it (policy + size permitting) — the model's primary seeing
        // path. Non-read tools never forward images.
        let mut text = capped_text;
        let images = if is_fresh_read_tool(raw_tool) {
            forwardable_images(&payload, visual_policy, &mut text)
        } else {
            Vec::new()
        };
        return ToolCallOutcome {
            text,
            is_error: false,
            images,
        };
    }

    // Re-check right before firing the post-read: never issue a second
    // driver call if the user took control or cancelled in the meantime.
    // The action itself already ran, so the record carries its dispatch span
    // and the honest "unverified, post-read never taken" outcome.
    if cancel.is_cancelled() {
        record.record_gate_outcome(
            ControlOutcome::Unverified,
            structured_delivery_mode(&payload),
            "cancelled before the post-read",
            None,
            Some(action_ms),
            elapsed_ms(gate_started),
        );
        return ToolCallOutcome::plain(CANCELLED_REFUSAL, true);
    }
    if control.holder(bot_id) != ComputerHolder::Bot {
        record.record_gate_outcome(
            ControlOutcome::Unverified,
            structured_delivery_mode(&payload),
            USER_TOOK_CONTROL_REFUSAL,
            None,
            Some(action_ms),
            elapsed_ms(gate_started),
        );
        return ToolCallOutcome::plain(USER_TOOK_CONTROL_REFUSAL, true);
    }

    // §6.2 step 3: exactly ONE post-read per mutation. A `batch_actions`
    // call that already ended with its own observation (`observe_after`)
    // carries that read's revision/snapshot/elements in
    // `structuredContent.observation`, so the gate consumes it instead of
    // walking the tree a second time: one batch = one full walk, never two
    // back to back.
    let embedded_post = if raw_tool == "batch_actions" || raw_tool == SEMANTIC_ACT_TOOL {
        batch_embedded_observation(&payload)
    } else {
        None
    };
    if embedded_post.is_some() {
        tracing::debug!(
            tool = raw_tool,
            "batch observation consumed as the post-read; no second tree walk"
        );
    }

    // §6.2 step 3: exactly ONE post-read, never a mutation retry.
    // For `launch_app`, resolve the newly launched window target from the
    // driver's structured output (falling back to `get_desktop_state` when
    // unknown), NEVER re-reading `pre`'s old window.
    let window_target = if raw_tool == "launch_app" {
        structured_window_target(&payload)
    } else {
        pre.as_ref().and_then(
            |observation| match (observation.pid, observation.window_id) {
                (Some(pid), Some(window_id)) => Some((pid, window_id)),
                _ => None,
            },
        )
    };
    let preserve_content_only =
        raw_tool != "launch_app" && pre.as_ref().is_some_and(|obs| obs.content_only);
    let preserve_compact = raw_tool != "launch_app" && pre.as_ref().is_some_and(|obs| obs.compact);
    // Post-read measurement (`None` = no read was attempted, e.g. a batch
    // that carried its own observation).
    let mut post_read_ms: Option<u64> = None;
    let post_payload = if embedded_post.is_some() {
        None
    } else {
        // The window post-read asks for a screenshot exactly when the visual
        // policy allows forwarding (§4.4): same single post-read, no second
        // read. With `false` the driver returns no frame at all and the
        // Unverified forwarding below could never fire on this (primary)
        // path. The fetched frame is forwarded only on Unverified;
        // Confirmed/ObservedChanged fetch-and-drop it (classified from the
        // same payload, pixels never reach the model).
        let (post_tool, post_args) = match window_target {
            Some((pid, window_id)) => {
                let mut post_args = serde_json::json!({
                    "pid": pid,
                    "window_id": window_id,
                    "include_screenshot": visual_policy.allows(),
                    // The post-read frame is a classification fallback, never
                    // the model's primary view: ask for the 1280x720 class
                    // instead of a full-size capture (KumoBot-only keys the
                    // middleware collapses to the driver's long-edge bound).
                    "max_width": SCREENSHOT_WIDTH,
                    "max_height": SCREENSHOT_HEIGHT,
                    "timeout_ms": 1000,
                });
                if preserve_content_only {
                    post_args["content_only"] = serde_json::json!(true);
                }
                if preserve_compact {
                    post_args["compact"] = serde_json::json!(true);
                }
                ("get_window_state", post_args)
            }
            None => (
                "get_desktop_state",
                serde_json::json!({ "max_image_dimension": 480 }),
            ),
        };
        let post_exposed = format_mcp_tool_name(server_id, post_tool);
        // Measurement only: a failed post-read (`Err`, timeout, `isError`)
        // still lands here with `Some(ms)` — the span really elapsed. Only
        // the batch-embedded path stays `None` (no read was taken at all),
        // so "not measured" and "measured as failed" never collapse.
        let post_read_started = Instant::now();
        let post_payload = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                let post_read_ms = Some(elapsed_ms(post_read_started));
                record.record_gate_outcome(
                    ControlOutcome::Unverified,
                    structured_delivery_mode(&payload),
                    "cancelled during the post-read",
                    post_read_ms,
                    Some(action_ms),
                    elapsed_ms(gate_started),
                );
                return ToolCallOutcome::plain(CANCELLED_REFUSAL, true);
            }
            _ = control.wait_for_takeover(bot_id) => {
                let post_read_ms = Some(elapsed_ms(post_read_started));
                record.record_gate_outcome(
                    ControlOutcome::Unverified,
                    structured_delivery_mode(&payload),
                    USER_TOOK_CONTROL_REFUSAL,
                    post_read_ms,
                    Some(action_ms),
                    elapsed_ms(gate_started),
                );
                return ToolCallOutcome::plain(USER_TOOK_CONTROL_REFUSAL, true);
            }
            res = call_payload(provider, &post_exposed, post_args, POST_READ_TIMEOUT) => res
                .ok()
                .filter(|post| !post.is_error),
        };
        post_read_ms = Some(elapsed_ms(post_read_started));
        post_payload
    };
    if cancel.is_cancelled() {
        record.record_gate_outcome(
            ControlOutcome::Unverified,
            structured_delivery_mode(&payload),
            "cancelled after the post-read",
            post_read_ms,
            Some(action_ms),
            elapsed_ms(gate_started),
        );
        return ToolCallOutcome::plain(CANCELLED_REFUSAL, true);
    }
    if control.holder(bot_id) != ComputerHolder::Bot {
        record.record_gate_outcome(
            ControlOutcome::Unverified,
            structured_delivery_mode(&payload),
            USER_TOOK_CONTROL_REFUSAL,
            post_read_ms,
            Some(action_ms),
            elapsed_ms(gate_started),
        );
        return ToolCallOutcome::plain(USER_TOOK_CONTROL_REFUSAL, true);
    }
    // The post observation is either the batch's own end read or the single
    // post-read taken above; the desktop flag follows which tool produced it
    // (`get_desktop_state` is only used when no window is bound).
    let post = embedded_post.clone().or_else(|| {
        post_payload
            .as_ref()
            .map(|payload| observation_from_payload(payload, window_target.is_none()))
    });
    if let Some(mut post_observation) = post.clone() {
        if preserve_content_only && window_target.is_some() {
            post_observation.content_only = true;
        }
        if preserve_compact && window_target.is_some() {
            post_observation.compact = true;
        }
        // §6.2 step 5: the post tree becomes the observation baseline.
        // A desktop post carries no window identity; keep the pre
        // window binding rather than forgetting which window is bound
        // (except on `launch_app`, which should not keep an old app's bind).
        if window_target.is_none() && raw_tool != "launch_app" {
            if let Some(pre_observation) = pre.as_ref() {
                if post_observation.pid.is_none() {
                    post_observation.pid = pre_observation.pid;
                }
                if post_observation.window_id.is_none() {
                    post_observation.window_id = pre_observation.window_id;
                }
                if post_observation.ui_tree_revision.is_none() {
                    post_observation.ui_tree_revision = pre_observation.ui_tree_revision;
                }
            }
        }
        control.note_observation(bot_id, post_observation);
    }

    // §6.2 step 4: classify. Confirmed needs effect + value readback on
    // a form write; ObservedChanged needs a revision move (window) or a
    // fingerprint move (desktop); everything else is Unverified.
    let effect = payload
        .structured
        .as_ref()
        .and_then(|structured| structured.get("effect"))
        .and_then(Value::as_str);
    let (outcome, reason) = if effect == Some("confirmed")
        && is_form_write_tool(raw_tool)
        && value_readback_visible(&payload, pre.as_ref(), post.as_ref(), &args)
    {
        (ControlOutcome::Confirmed, "value_readback".to_string())
    } else if let Some((old_revision, new_revision)) = match (&pre, &post) {
        (Some(pre), Some(post)) => match (pre.ui_tree_revision, post.ui_tree_revision) {
            (Some(old), Some(new)) if old != new => Some((old, new)),
            _ => None,
        },
        _ => None,
    } {
        (
            ControlOutcome::ObservedChanged,
            format!("revision {old_revision}→{new_revision}"),
        )
    } else if window_target.is_none() {
        match (&pre, &post) {
            (Some(_), None) => (ControlOutcome::Unverified, "post-read failed".to_string()),
            (Some(pre), Some(post)) => match (pre.fingerprint, post.fingerprint) {
                (Some(old), Some(new)) if old != new => (
                    ControlOutcome::ObservedChanged,
                    format!("frame fingerprint {old}→{new}"),
                ),
                (Some(_), Some(_)) => (
                    ControlOutcome::Unverified,
                    "no visible frame change (fingerprint unchanged)".to_string(),
                ),
                _ => (
                    ControlOutcome::Unverified,
                    "post-read carried no comparable frame fingerprint".to_string(),
                ),
            },
            _ => (
                ControlOutcome::Unverified,
                "no prior observation; read the state first".to_string(),
            ),
        }
    } else if pre.is_none() {
        (
            ControlOutcome::Unverified,
            "no prior observation; read the state first".to_string(),
        )
    } else if post.is_none() {
        (ControlOutcome::Unverified, "post-read failed".to_string())
    } else {
        (
            ControlOutcome::Unverified,
            "no visible change (revision unchanged)".to_string(),
        )
    };

    // Measurement only (§ "altı saat"): one line per mutation splits the old
    // `tool_ms` bundle into park / driver action / post-read. Nothing below
    // (or above) reads these numbers — no wait, threshold, timeout or
    // classification depends on them; the line carries durations and the
    // class/wiring label, never screen text or element names.
    tracing::debug!(
        action_ms,
        post_read_ms = ?post_read_ms,
        park_ms,
        outcome = outcome.log_label(),
        driver_wiring = driver_wiring_label(),
        "computer action timing"
    );

    // The surviving mutation path: one clocks line and one action row, exactly
    // the numbers this path already reported (`total_ms` from the park entry,
    // `dispatch_ms` from the driver call, `observe_ms` from the post-read).
    record.record_gate_outcome(
        outcome,
        structured_delivery_mode(&payload),
        &reason,
        post_read_ms,
        Some(action_ms),
        elapsed_ms(park_started),
    );

    let mut text = format!("{capped_text}\npost-state: {} ({reason})", outcome.label());
    if outcome == ControlOutcome::Unverified {
        // §6.2 step 6: the driver's own hint survives, plus the honest
        // "do not repeat blindly" line. Sent, not verified (§6.3).
        if let Some(hint) = payload
            .structured
            .as_ref()
            .and_then(|structured| structured.get("hint"))
            .and_then(Value::as_str)
        {
            text.push_str(&format!("\n{hint}"));
        }
        text.push_str("\nDo not repeat this action blindly; read the state first.");
    }

    // Faz D §4.4: only an Unverified post-state forwards the post-read
    // frame (one frame — the model's only "what happened?" answer);
    // Confirmed/ObservedChanged keep the text line alone. The
    // classification above already consumed the same post payload. When the
    // batch carried its own observation, its frame (only requested via
    // `observe_screenshot`) is the same one-frame answer.
    let images = if outcome == ControlOutcome::Unverified {
        let frame_source = post_payload.as_ref().or(if embedded_post.is_some() {
            Some(&payload)
        } else {
            None
        });
        frame_source
            .map(|post| forwardable_images(post, visual_policy, &mut text))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    ToolCallOutcome {
        text,
        is_error: false,
        images,
    }
}

/// `structuredContent.delivery.mode` (§4.6 kural 1): reported, never
/// invented, never parsed out of text.
fn structured_delivery_mode(payload: &ToolCallPayload) -> Option<String> {
    payload
        .structured
        .as_ref()
        .and_then(|structured| structured.get("delivery"))
        .and_then(|delivery| delivery.get("mode"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn extract_pid_window(obj: &Value) -> Option<(u32, i64)> {
    let pid = obj
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|p| *p != 0)?;
    let window_id = obj
        .get("window_id")
        .and_then(Value::as_i64)
        .filter(|w| *w != 0)?;
    Some((pid, window_id))
}

fn structured_window_target(payload: &ToolCallPayload) -> Option<(u32, i64)> {
    let structured = payload.structured.as_ref()?;
    extract_pid_window(structured)
        .or_else(|| structured.get("observation").and_then(extract_pid_window))
        .or_else(|| structured.get("state").and_then(extract_pid_window))
        .or_else(|| structured.get("window").and_then(extract_pid_window))
}

fn args_window_target(args: &Value) -> Option<(u32, i64)> {
    extract_pid_window(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_provider::{ChatToolDef, ToolCallOutcome, ToolImageBlock};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const BOT: &str = "bot_gate";
    const SERVER: &str = "computer-ccddeeff";

    /// In-memory `ComputerControlPort` fake: holder/epoch/flag/park
    /// counter + observation/action ledgers, `Notify`-parked like the
    /// real lock.
    #[derive(Default)]
    struct FakeControl {
        inner: Mutex<FakeInner>,
        notify: Arc<tokio::sync::Notify>,
    }

    #[derive(Default)]
    struct FakeInner {
        holder: ComputerHolder,
        epoch: u64,
        generation: u64,
        needs_fresh_read: bool,
        parked: u32,
        observation: Option<ObservationRecord>,
        browser: Option<BrowserElements>,
        last_interaction: Option<LastInteraction>,
        app_kind: ComputerAppKind,
        actions: Vec<ActionRecord>,
        driver_ok: usize,
        /// F3 test hook: when set, reading the observation (which the
        /// gate does after the grant, before dispatch) simulates the
        /// user taking control in exactly that window.
        take_on_observation: bool,
    }

    impl FakeControl {
        fn new() -> Self {
            Self::default()
        }

        fn take(&self) {
            let mut inner = self.inner.lock().unwrap();
            if inner.holder == ComputerHolder::Bot {
                inner.holder = ComputerHolder::User;
                inner.epoch += 1;
            }
            drop(inner);
            self.notify.notify_waiters();
        }

        fn hand_back(&self) {
            let mut inner = self.inner.lock().unwrap();
            if inner.holder == ComputerHolder::User {
                inner.holder = ComputerHolder::Bot;
                inner.epoch += 1;
                inner.needs_fresh_read = true;
            }
            drop(inner);
            self.notify.notify_waiters();
        }

        fn stop(&self) {
            self.inner.lock().unwrap().generation += 1;
            self.notify.notify_waiters();
        }

        fn seed(&self, observation: ObservationRecord) {
            self.inner.lock().unwrap().observation = Some(observation);
        }

        fn seed_browser(&self, elements: BrowserElements) {
            self.inner.lock().unwrap().browser = Some(elements);
        }

        fn actions(&self) -> Vec<ActionRecord> {
            self.inner.lock().unwrap().actions.clone()
        }
    }

    impl ComputerControlPort for FakeControl {
        fn epoch(&self, _bot_id: &str) -> u64 {
            self.inner.lock().unwrap().epoch
        }

        fn holder(&self, _bot_id: &str) -> ComputerHolder {
            self.inner.lock().unwrap().holder
        }

        fn needs_fresh_read(&self, _bot_id: &str) -> bool {
            self.inner.lock().unwrap().needs_fresh_read
        }

        fn parked_calls(&self, _bot_id: &str) -> u32 {
            self.inner.lock().unwrap().parked
        }

        fn observation(&self, _bot_id: &str) -> Option<ObservationRecord> {
            let mut inner = self.inner.lock().unwrap();
            if inner.take_on_observation {
                // F3 test hook: the user takes over after the grant but
                // before the driver call — epoch bump included, exactly
                // like `take()`; only the late holder check can still
                // refuse this call.
                inner.holder = ComputerHolder::User;
                inner.epoch += 1;
            }
            let last_interaction = inner.last_interaction.clone();
            let mut record = inner.observation.clone();
            if let Some(record) = record.as_mut() {
                record.last_interaction = last_interaction;
            }
            record
        }

        fn note_observation(&self, _bot_id: &str, observation: ObservationRecord) {
            // Mirrors the production guard: the flag clears only on a
            // desktop-scoped read (fingerprint or not) or a full window
            // triple (pid + window_id + revision); anything else is
            // stored but leaves the fresh-read lock armed. A fresh surface
            // read also retires the browser table (production parity).
            let clears = observation.desktop
                || (observation.pid.is_some()
                    && observation.window_id.is_some()
                    && observation.ui_tree_revision.is_some());
            let mut inner = self.inner.lock().unwrap();
            inner.browser = None;
            inner.observation = Some(observation);
            if clears {
                inner.needs_fresh_read = false;
            }
        }

        fn target_app_kind(&self, _bot_id: &str) -> ComputerAppKind {
            self.inner.lock().unwrap().app_kind
        }

        fn note_action(&self, _bot_id: &str, action: ActionRecord) {
            self.inner.lock().unwrap().actions.push(action);
        }

        fn note_driver_ok(&self, _bot_id: &str) {
            self.inner.lock().unwrap().driver_ok += 1;
        }

        fn park_started(&self, _bot_id: &str) {
            self.inner.lock().unwrap().parked += 1;
        }

        fn park_ended(&self, _bot_id: &str) {
            let mut inner = self.inner.lock().unwrap();
            inner.parked = inner.parked.saturating_sub(1);
        }

        fn note_bound_target(&self, _bot_id: &str, pid: u32, window_id: i64) {
            let mut inner = self.inner.lock().unwrap();
            if inner.needs_fresh_read || pid == 0 || window_id == 0 {
                return;
            }
            if inner
                .observation
                .as_ref()
                .is_some_and(|obs| obs.pid == Some(pid) && obs.window_id == Some(window_id))
            {
                return;
            }
            inner.observation = Some(ObservationRecord {
                pid: Some(pid),
                window_id: Some(window_id),
                ui_tree_revision: Some(0),
                ..ObservationRecord::default()
            });
        }

        fn browser_elements(&self, _bot_id: &str) -> Option<BrowserElements> {
            self.inner.lock().unwrap().browser.clone()
        }

        fn note_browser_elements(&self, _bot_id: &str, elements: BrowserElements) {
            self.inner.lock().unwrap().browser = Some(elements);
        }

        fn note_last_interaction(&self, _bot_id: &str, interaction: LastInteraction) {
            self.inner.lock().unwrap().last_interaction = Some(interaction);
        }

        fn wait_for_takeover<'a>(
            &'a self,
            _bot_id: &'a str,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
            Box::pin(async move {
                loop {
                    if self.inner.lock().unwrap().holder == ComputerHolder::User {
                        return;
                    }
                    let mut notified = Box::pin(self.notify.notified());
                    let _ = notified.as_mut().enable();
                    if self.inner.lock().unwrap().holder == ComputerHolder::User {
                        return;
                    }
                    notified.await;
                }
            })
        }

        fn wait_until_free<'a>(
            &'a self,
            _bot_id: &'a str,
            _admitted_epoch: u64,
        ) -> Pin<Box<dyn Future<Output = Clearance> + Send + 'a>> {
            Box::pin(async move {
                // Sleep-poll keeps the fake free of Notify registration
                // races; the real lock parks on its own notification.
                loop {
                    enum Decision {
                        Granted(u64),
                        Stopped(u64),
                        Wait,
                    }
                    let decision = {
                        let inner = self.inner.lock().unwrap();
                        if inner.generation > 0 && inner.holder == ComputerHolder::User {
                            Decision::Stopped(inner.generation)
                        } else if inner.holder == ComputerHolder::Bot {
                            Decision::Granted(inner.epoch)
                        } else {
                            Decision::Wait
                        }
                    };
                    match decision {
                        Decision::Granted(epoch) => return Clearance::Granted { epoch },
                        Decision::Stopped(generation) => {
                            return Clearance::Stopped { generation };
                        }
                        Decision::Wait => tokio::time::sleep(Duration::from_millis(2)).await,
                    }
                }
            })
        }
    }

    /// Scripted provider: rules matched by raw-tool suffix, every call
    /// recorded by exposed name (and args, for screenshot-flag checks).
    /// Honors `include_screenshot:false` like the real driver: such a
    /// call returns a payload with no image blocks, so a gate that
    /// asks for `false` can never be rescued by a scripted frame.
    struct FakeProvider {
        calls: Arc<Mutex<Vec<String>>>,
        call_args: Arc<Mutex<Vec<(String, Value)>>>,
        rules: Arc<HashMap<String, ToolCallPayload>>,
        /// Per-call sleep before answering. Used only by the timing tests,
        /// so `action_ms`/`post_read_ms` are real measurements and not a
        /// same-millisecond clock flake; every other test keeps it zero.
        delay: Duration,
    }

    impl FakeProvider {
        fn new(rules: Vec<(&str, ToolCallPayload)>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                call_args: Arc::new(Mutex::new(Vec::new())),
                rules: Arc::new(
                    rules
                        .into_iter()
                        .map(|(tool, payload)| (tool.to_string(), payload))
                        .collect(),
                ),
                delay: Duration::ZERO,
            }
        }

        fn with_call_delay(mut self, delay: Duration) -> Self {
            self.delay = delay;
            self
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        /// The `include_screenshot` flag of the most recent call to
        /// `raw_tool`, when the caller sent one at all.
        fn screenshot_flag_for(&self, raw_tool: &str) -> Option<bool> {
            self.call_args
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find(|(name, _)| name.rsplit("__").next() == Some(raw_tool))
                .and_then(|(_, args)| args.get("include_screenshot").and_then(Value::as_bool))
        }

        fn payload_for(&self, name: &str, args: &Value) -> ToolCallPayload {
            self.calls.lock().unwrap().push(name.to_string());
            self.call_args
                .lock()
                .unwrap()
                .push((name.to_string(), args.clone()));
            let raw = name.rsplit("__").next().unwrap_or(name);
            let mut payload = self
                .rules
                .get(raw)
                .cloned()
                .unwrap_or_else(|| ToolCallPayload {
                    text: format!("ok:{raw}"),
                    is_error: false,
                    images: Vec::new(),
                    structured: None,
                });
            if args.get("include_screenshot").and_then(Value::as_bool) == Some(false) {
                payload.images.clear();
            }
            payload
        }
    }

    #[async_trait::async_trait]
    impl ExternalToolProvider for FakeProvider {
        async fn list_tools(&self) -> Vec<ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(&self, name: &str, args: Value) -> anyhow::Result<String> {
            Ok(self.payload_for(name, &args).text)
        }

        async fn call_tool_payload(
            &self,
            name: &str,
            args: Value,
        ) -> anyhow::Result<ToolCallPayload> {
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            Ok(self.payload_for(name, &args))
        }
    }

    /// Provider that records the fake's parked count at driver-call
    /// time, to pin the park guard's scope (#5).
    struct ParkProbeProvider {
        control: Arc<FakeControl>,
        parked_at_call: Arc<Mutex<Vec<u32>>>,
    }

    #[async_trait::async_trait]
    impl ExternalToolProvider for ParkProbeProvider {
        async fn list_tools(&self) -> Vec<ChatToolDef> {
            Vec::new()
        }

        async fn call_tool(&self, _name: &str, _args: Value) -> anyhow::Result<String> {
            Ok("ok".to_string())
        }

        async fn call_tool_payload(
            &self,
            name: &str,
            _args: Value,
        ) -> anyhow::Result<ToolCallPayload> {
            self.parked_at_call
                .lock()
                .unwrap()
                .push(self.control.parked_calls(BOT));
            let _ = name;
            Ok(payload("tree", Some(window_state_structured(7, "s7", ""))))
        }
    }

    fn payload(text: &str, structured: Option<Value>) -> ToolCallPayload {
        ToolCallPayload {
            text: text.to_string(),
            is_error: false,
            images: Vec::new(),
            structured,
        }
    }

    fn window_observation(revision: u64, snapshot: &str, value: &str) -> ObservationRecord {
        ObservationRecord {
            pid: Some(42),
            window_id: Some(1001),
            ui_tree_revision: Some(revision),
            snapshot_id: Some(snapshot.to_string()),
            elements: vec![ElementMeta {
                element_token: format!("{snapshot}:0"),
                role: "Edit".to_string(),
                name: Some("Notes".to_string()),
                is_password: false,
                value: Some(value.to_string()),
            }],
            facts: vec![ElementFacts {
                element_token: format!("{snapshot}:0"),
                password: PasswordFlag::Known(false),
                frame: Some(ElementFrame {
                    x: 100,
                    y: 100,
                    w: 200,
                    h: 40,
                }),
                focused: false,
            }],
            last_interaction: None,
            invalidated_snapshot_ids: Vec::new(),
            fingerprint: None,
            desktop: false,
            content_only: false,
            compact: false,
        }
    }

    fn window_state_structured(revision: u64, snapshot: &str, value: &str) -> Value {
        serde_json::json!({
            "pid": 42,
            "window_id": 1001,
            "ui_tree_revision": revision,
            "snapshot_id": snapshot,
            "invalidated_snapshot_ids": [],
            "elements": [{
                "element_token": format!("{snapshot}:0"),
                "role": "Edit",
                "label": "Notes",
                // The §8 tri-state needs an explicit answer: a read that
                // did not report `is_password` now classifies Sensitive.
                "is_password": false,
                "value": value,
                "frame": { "x": 100, "y": 100, "w": 200, "h": 40 },
            }],
        })
    }

    /// One element with geometry, for the hit-test / target-name fixtures.
    fn element(
        token: &str,
        role: &str,
        name: Option<&str>,
        is_password: bool,
        frame: Option<(i64, i64, i64, i64)>,
    ) -> (ElementMeta, ElementFacts) {
        (
            ElementMeta {
                element_token: token.to_string(),
                role: role.to_string(),
                name: name.map(str::to_string),
                is_password,
                value: None,
            },
            ElementFacts {
                element_token: token.to_string(),
                password: PasswordFlag::Known(is_password),
                frame: frame.map(|(x, y, w, h)| ElementFrame { x, y, w, h }),
                focused: false,
            },
        )
    }

    /// A window observation built from `(ElementMeta, ElementFacts)` pairs
    /// (the two tables stay index-aligned, exactly like the parser's).
    fn window_observation_from(
        revision: u64,
        snapshot: &str,
        pairs: Vec<(ElementMeta, ElementFacts)>,
    ) -> ObservationRecord {
        let mut record = ObservationRecord {
            pid: Some(42),
            window_id: Some(1001),
            ui_tree_revision: Some(revision),
            snapshot_id: Some(snapshot.to_string()),
            ..ObservationRecord::default()
        };
        for (meta, facts) in pairs {
            record.elements.push(meta);
            record.facts.push(facts);
        }
        record
    }

    /// Marks the element at `idx` as the focused control.
    fn with_focus(mut record: ObservationRecord, idx: usize) -> ObservationRecord {
        if let Some(facts) = record.facts.get_mut(idx) {
            facts.focused = true;
        }
        record
    }

    async fn run(
        provider: &FakeProvider,
        control: &FakeControl,
        raw_tool: &str,
        args: Value,
    ) -> (String, bool) {
        run_mode(provider, control, raw_tool, args, ComputerMode::Computer).await
    }

    /// Outcome-returning run (Faz D): existing tests keep the
    /// `(String, bool)` helpers above; visual-input tests read the
    /// full outcome.
    async fn run_outcome(
        provider: &FakeProvider,
        control: &FakeControl,
        raw_tool: &str,
        args: Value,
        policy: VisualPolicy,
    ) -> ToolCallOutcome {
        run_mode_outcome(
            provider,
            control,
            raw_tool,
            args,
            ComputerMode::Computer,
            None,
            policy,
        )
        .await
    }

    /// Runs one gate call against any control port (the production
    /// [`SharedComputerControl`] adapter included).
    async fn run_on(
        provider: &FakeProvider,
        control: &dyn ComputerControlPort,
        raw_tool: &str,
        args: Value,
    ) -> (String, bool) {
        let exposed = format_mcp_tool_name(SERVER, raw_tool);
        let outcome = execute_computer_tool_call(
            provider,
            control,
            &CancelToken::default(),
            BOT,
            "call_1",
            SERVER,
            raw_tool,
            &exposed,
            args,
            ComputerMode::Computer,
            None,
            VisualPolicy::default(),
            Duration::from_secs(5),
            None,
        )
        .await;
        (outcome.text, outcome.is_error)
    }

    /// One desktop payload: a frame image plus stable structured fields
    /// and a per-read `snapshot_id` (which must never drive the
    /// fingerprint).
    fn desktop_payload(image_base64: &str, snapshot: &str) -> ToolCallPayload {
        ToolCallPayload {
            text: "desktop".to_string(),
            is_error: false,
            images: vec![ToolImageBlock {
                mime: "image/png".to_string(),
                data_base64: image_base64.to_string(),
            }],
            structured: Some(serde_json::json!({
                "snapshot_id": snapshot,
                "cursor": { "x": 10, "y": 20 },
            })),
        }
    }

    async fn run_mode(
        provider: &FakeProvider,
        control: &FakeControl,
        raw_tool: &str,
        args: Value,
        mode: ComputerMode,
    ) -> (String, bool) {
        let outcome = run_mode_outcome(
            provider,
            control,
            raw_tool,
            args,
            mode,
            None,
            VisualPolicy::default(),
        )
        .await;
        (outcome.text, outcome.is_error)
    }

    /// Runs one gate call under a flight config (dry-run tests): the gate
    /// re-checks the plan-only refusal, so this covers the defense-in-depth
    /// arm on the real dispatch path.
    async fn run_flight(
        provider: &FakeProvider,
        control: &FakeControl,
        raw_tool: &str,
        args: Value,
        flight: Option<ComputerFlightConfig>,
    ) -> ToolCallOutcome {
        run_mode_outcome(
            provider,
            control,
            raw_tool,
            args,
            ComputerMode::Computer,
            flight,
            VisualPolicy::default(),
        )
        .await
    }

    async fn run_mode_outcome(
        provider: &FakeProvider,
        control: &FakeControl,
        raw_tool: &str,
        args: Value,
        mode: ComputerMode,
        flight: Option<ComputerFlightConfig>,
        policy: VisualPolicy,
    ) -> ToolCallOutcome {
        let exposed = format_mcp_tool_name(SERVER, raw_tool);
        execute_computer_tool_call(
            provider,
            control,
            &CancelToken::default(),
            BOT,
            "call_1",
            SERVER,
            raw_tool,
            &exposed,
            args,
            mode,
            flight,
            policy,
            Duration::from_secs(5),
            None,
        )
        .await
    }

    /// One gate call with a turn id and a clocks sink: the refusal arms write
    /// through the same `GateRecord` as the surviving mutation path, so a test
    /// can read both the action row and the JSONL line back.
    async fn run_with_sink(
        provider: &FakeProvider,
        control: &FakeControl,
        raw_tool: &str,
        args: Value,
        flight: Option<ComputerFlightConfig>,
        sink: &kumo_computer::clocks::SixClocksSink,
    ) -> ToolCallOutcome {
        let exposed = format_mcp_tool_name(SERVER, raw_tool);
        execute_computer_tool_call_with_clocks(
            provider,
            control,
            &CancelToken::default(),
            BOT,
            Some("turn_gate"),
            "call_1",
            SERVER,
            raw_tool,
            &exposed,
            args,
            ComputerMode::Computer,
            flight,
            VisualPolicy::default(),
            Duration::from_secs(5),
            None,
            Some(sink),
        )
        .await
    }

    /// The clocks lines one sink accumulated (newest last).
    fn clocks_entries(sink: &kumo_computer::clocks::SixClocksSink) -> Vec<kumo_computer::clocks::SixClocksEntry> {
        let filename = format!("clocks-{}.jsonl", chrono::Utc::now().format("%Y-%m-%d"));
        let Ok(content) = std::fs::read_to_string(sink.dir().join(filename)) else {
            return Vec::new();
        };
        content
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    #[tokio::test]
    async fn early_refusal_writes_the_action_row_and_a_clocks_line() {
        // §7 UWP refusal: the call never dispatches, and that used to leave the
        // ledger silent — indistinguishable from "the driver was never asked".
        let clock_dir =
            std::env::temp_dir().join(format!("kumo-gate-refusal-clocks-{}", uuid::Uuid::new_v4()));
        let sink = kumo_computer::clocks::SixClocksSink::new(&clock_dir);
        let control = FakeControl::new();
        control.inner.lock().unwrap().app_kind = ComputerAppKind::Uwp;
        let provider = FakeProvider::new(vec![("click", payload("clicked", None))]);

        let outcome = run_with_sink(
            &provider,
            &control,
            "click",
            serde_json::json!({ "element_token": "s1:0" }),
            None,
            &sink,
        )
        .await;
        assert!(outcome.is_error, "the UWP refusal is an honest error");
        assert!(outcome.text.contains(UWP_REFUSAL), "{}", outcome.text);
        assert!(
            provider.calls().is_empty(),
            "the driver must never see a refused call: {:?}",
            provider.calls()
        );

        let actions = control.actions();
        assert_eq!(actions.len(), 1, "exactly one row for one call");
        assert_eq!(actions[0].outcome, ControlOutcome::Unverified);
        assert_eq!(actions[0].tool, "click");
        assert!(
            actions[0]
                .detail
                .as_deref()
                .is_some_and(|detail| detail.contains("UWP")),
            "the row names the real reason: {:?}",
            actions[0].detail
        );

        let entries = clocks_entries(&sink);
        assert_eq!(entries.len(), 1, "one clocks line per call");
        let entry = &entries[0];
        assert_eq!(entry.tool_name, "click");
        assert_eq!(entry.turn_id.as_deref(), Some("turn_gate"));
        assert_eq!(entry.outcome, "unverified");
        assert_eq!(entry.flight_mode, "drive");
        assert_eq!(
            entry.driver_wiring,
            kumo_computer::clocks::DriverWiring::InProcess
        );
        assert!(entry.total_ms.is_some(), "the call really took time");
        assert!(
            entry.dispatch_ms.is_none(),
            "no driver round trip happened, so no dispatch may be reported: {entry:?}"
        );
        let _ = std::fs::remove_dir_all(&clock_dir);
    }

    #[tokio::test]
    async fn driver_error_writes_an_unverified_row_and_a_clocks_line() {
        // The driver answered with `isError`: that used to record Unverified
        // with no timing line. Both now land, with the measured dispatch span.
        let clock_dir = std::env::temp_dir().join(format!(
            "kumo-gate-driver-error-clocks-{}",
            uuid::Uuid::new_v4()
        ));
        let sink = kumo_computer::clocks::SixClocksSink::new(&clock_dir);
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![(
            "click",
            ToolCallPayload {
                text: "background_unavailable: the target window is not foreground".to_string(),
                is_error: true,
                images: Vec::new(),
                structured: Some(serde_json::json!({
                    "delivery": { "mode": "background" }
                })),
            },
        )]);

        let outcome = run_with_sink(
            &provider,
            &control,
            "click",
            serde_json::json!({ "element_token": "s1:0" }),
            None,
            &sink,
        )
        .await;
        assert!(outcome.is_error, "a driver refusal stays an error");
        assert!(outcome.text.contains("background_unavailable"));

        let actions = control.actions();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].outcome, ControlOutcome::Unverified);
        assert_eq!(actions[0].delivery.as_deref(), Some("background"));

        let entries = clocks_entries(&sink);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].outcome, "unverified");
        assert!(
            entries[0].dispatch_ms.is_some(),
            "the driver call really elapsed: {:?}",
            entries[0]
        );
        assert!(entries[0].observe_ms.is_none(), "no post-read was taken");
        let _ = std::fs::remove_dir_all(&clock_dir);
    }

    #[tokio::test]
    async fn fresh_read_writes_six_clocks_observe_ms_without_overwriting_actions() {
        let clock_dir =
            std::env::temp_dir().join(format!("kumo-gate-read-clocks-{}", uuid::Uuid::new_v4()));
        let sink = kumo_computer::clocks::SixClocksSink::new(&clock_dir);
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![(
            "get_window_state",
            payload("tree", Some(window_state_structured(3, "s1", ""))),
        )])
        .with_call_delay(Duration::from_millis(2));

        let outcome = run_with_sink(
            &provider,
            &control,
            "get_window_state",
            serde_json::json!({ "pid": 42, "window_id": 1001 }),
            None,
            &sink,
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            control.actions().is_empty(),
            "fresh reads must not overwrite last_action: {:?}",
            control.actions()
        );

        let entries = clocks_entries(&sink);
        assert_eq!(entries.len(), 1, "one clocks line for one fresh read");
        assert_eq!(entries[0].tool_name, "get_window_state");
        assert_eq!(entries[0].outcome, "confirmed");
        assert!(
            entries[0].observe_ms.is_some_and(|ms| ms > 0),
            "fresh read records observe_ms: {:?}",
            entries[0]
        );
        assert!(
            entries[0].dispatch_ms.is_none(),
            "fresh read must leave dispatch_ms as None: {:?}",
            entries[0]
        );
        assert!(entries[0].total_ms.is_some());
        let _ = std::fs::remove_dir_all(&clock_dir);
    }

    #[tokio::test]
    async fn cancelled_during_post_read_records_post_read_ms() {
        struct CancelDuringPostRead {
            cancel: CancelToken,
        }

        #[async_trait::async_trait]
        impl ExternalToolProvider for CancelDuringPostRead {
            async fn list_tools(&self) -> Vec<ChatToolDef> {
                Vec::new()
            }

            async fn call_tool(&self, _name: &str, _args: Value) -> anyhow::Result<String> {
                Ok(String::new())
            }

            async fn call_tool_payload(
                &self,
                name: &str,
                _args: Value,
            ) -> anyhow::Result<ToolCallPayload> {
                let raw = name.rsplit("__").next().unwrap_or(name);
                if raw == "click" {
                    Ok(payload("clicked", None))
                } else {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    self.cancel.cancel();
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Ok(payload("tree", Some(window_state_structured(2, "s2", ""))))
                }
            }
        }

        let clock_dir = std::env::temp_dir().join(format!(
            "kumo-gate-cancel-post-read-clocks-{}",
            uuid::Uuid::new_v4()
        ));
        let sink = kumo_computer::clocks::SixClocksSink::new(&clock_dir);
        let control = FakeControl::new();
        control.seed(window_observation(1, "s1", ""));
        let cancel = CancelToken::default();
        let provider = CancelDuringPostRead {
            cancel: cancel.clone(),
        };
        let exposed = format_mcp_tool_name(SERVER, "click");
        let outcome = execute_computer_tool_call_with_clocks(
            &provider,
            &control,
            &cancel,
            BOT,
            Some("turn_gate"),
            "call_1",
            SERVER,
            "click",
            &exposed,
            serde_json::json!({ "element_token": "s1:0" }),
            ComputerMode::Computer,
            None,
            VisualPolicy::default(),
            Duration::from_secs(5),
            None,
            Some(&sink),
        )
        .await;
        assert!(outcome.is_error);
        assert_eq!(outcome.text, CANCELLED_REFUSAL);

        let entries = clocks_entries(&sink);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].outcome, "unverified");
        assert!(entries[0].dispatch_ms.is_some());
        assert!(
            entries[0].observe_ms.is_some_and(|ms| ms > 0),
            "cancel during post-read must still record post_read_ms: {:?}",
            entries[0]
        );
        let _ = std::fs::remove_dir_all(&clock_dir);
    }

    #[test]
    fn semantic_tools_classify_into_the_gate_partitions() {
        // The four names the model sees now, in the gate's own partitions.
        assert!(is_mutation_tool("computer_act"));
        assert!(
            is_mutation_tool("mcp__computer-b1__computer_act"),
            "the exposed name resolves to the same segment"
        );
        for read in ["computer_find", "computer_check"] {
            assert!(!is_mutation_tool(read), "{read} is a read");
            assert!(is_fresh_read_tool(read), "{read} returns a fresh observation");
        }
        // Narration is read-class (it never changes the desktop) but carries
        // no observation, so it can never clear the taze-okuma flag.
        assert!(!is_mutation_tool("computer_say"));
        assert!(!is_fresh_read_tool("computer_say"));
        assert!(!is_form_write_tool("computer_say"));
        // The click family is unchanged: the batch itself is not a click.
        assert!(!is_click_tool("computer_act"));
        assert!(is_click_tool("click"));
    }

    #[tokio::test]
    async fn guide_withholds_the_semantic_batch_and_the_driver_verb() {
        let guide = ComputerFlightConfig {
            mode: ComputerFlightMode::Guide,
            ..Default::default()
        };
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![
            ("computer_act", payload("acted", None)),
            ("click", payload("clicked", None)),
        ]);
        for (raw, args) in [
            (
                "computer_act",
                serde_json::json!({ "steps": [{ "verb": "click", "target": "s1:0" }] }),
            ),
            ("click", serde_json::json!({ "element_token": "s1:0" })),
        ] {
            let outcome = run_flight(&provider, &control, raw, args, Some(guide)).await;
            assert!(outcome.is_error, "{raw} is withheld under Guide");
            assert!(
                outcome.text.contains("guide_mutation_withheld"),
                "{raw}: the stable code must be present: {}",
                outcome.text
            );
            assert!(
                outcome.text.contains(&format!("tool '{raw}'"))
                    || outcome.text.contains("computer_act"),
                "{raw}: the refusal names the refused tool: {}",
                outcome.text
            );
        }
        assert!(
            provider.calls().is_empty(),
            "Guide never reaches the driver: {:?}",
            provider.calls()
        );
    }

    #[test]
    fn flight_classifies_the_semantic_batch_by_its_steps() {
        let click_args = serde_json::json!({ "steps": [{ "verb": "click", "target": "s1:0" }] });
        let scroll_args = serde_json::json!({ "steps": [{ "verb": "scroll", "direction": "down" }] });
        let type_args = serde_json::json!({
            "steps": [{ "verb": "type_text", "target": "s1:0", "text": "hello" }]
        });
        let guide = ComputerFlightConfig {
            mode: ComputerFlightMode::Guide,
            ..Default::default()
        };
        let background = ComputerFlightConfig {
            mode: ComputerFlightMode::Background,
            ..Default::default()
        };
        let dry = ComputerFlightConfig {
            mode: ComputerFlightMode::DryRun,
            ..Default::default()
        };

        // Guide withholds every mutation, whatever the steps are.
        for args in [&click_args, &scroll_args, &type_args] {
            let denial = computer_flight_denial(Some(&guide), "computer_act", args)
                .expect("Guide denies computer_act");
            assert!(denial.contains("guide_mutation_withheld"), "{denial}");
            assert!(denial.contains("tool 'computer_act'"), "{denial}");
        }

        // Background refuses a foreground step and names the fix; a batch
        // that only scrolls stays available.
        let denial = computer_flight_denial(Some(&background), "computer_act", &click_args)
            .expect("a click step needs the foreground");
        assert!(
            denial.contains("background_foreground_unavailable"),
            "{denial}"
        );
        assert!(denial.contains("Drive"), "the fix is named: {denial}");
        assert_eq!(
            computer_flight_denial(Some(&background), "computer_act", &scroll_args),
            None,
            "a background-able batch is allowed"
        );
        // A batch the parser cannot read is foreground-classed (fail-closed).
        let denial = computer_flight_denial(
            Some(&background),
            "computer_act",
            &serde_json::json!({}),
        )
        .expect("an unreadable batch is refused, not guessed");
        assert!(denial.contains("background_foreground_unavailable"), "{denial}");

        // DryRun refuses every mutation and keeps the pinned model line.
        let denial = computer_flight_denial(Some(&dry), "computer_act", &scroll_args)
            .expect("DryRun denies computer_act");
        assert!(denial.contains(DRY_RUN_REFUSAL), "{denial}");
        assert!(denial.contains("dry_run_refused"), "{denial}");
        assert!(!denial.contains('\n'), "one model-visible line: {denial}");

        // None/Drive: no behaviour change at all.
        assert_eq!(
            computer_flight_denial(None, "computer_act", &click_args),
            None
        );
        assert_eq!(
            computer_flight_denial(
                Some(&ComputerFlightConfig::default()),
                "computer_act",
                &click_args
            ),
            None
        );
        // Read-class semantic tools stay free under every mode.
        for flight in [&guide, &background, &dry] {
            assert_eq!(
                computer_flight_denial(Some(flight), "computer_find", &click_args),
                None
            );
            assert_eq!(
                computer_flight_denial(Some(flight), "computer_say", &click_args),
                None
            );
        }
    }

    #[test]
    fn semantic_batch_target_names_resolve_like_a_click() {
        // Two buttons: "Apply" is harmless, "Delete" is the sert-sınıf target.
        let control = FakeControl::new();
        control.seed(window_observation_from(
            10,
            "s1",
            vec![
                element("s1:0", "Button", Some("Apply"), false, Some((10, 10, 80, 30))),
                element("s1:1", "Button", Some("Delete"), false, Some((10, 50, 80, 30))),
            ],
        ));
        let apply = serde_json::json!({ "steps": [{ "verb": "click", "target": "s1:0" }] });
        let delete = serde_json::json!({ "steps": [{ "verb": "click", "target": "s1:1" }] });
        let mixed = serde_json::json!({
            "steps": [
                { "verb": "click", "target": "s1:0" },
                { "verb": "click", "target": "s1:1" }
            ]
        });
        let port: &dyn ComputerControlPort = &control;

        assert_eq!(
            mutation_target_element_name(SERVER, "computer_act", &apply, Some(port), BOT)
                .as_deref(),
            Some("Apply")
        );
        assert_eq!(
            mutation_target_element_name(SERVER, "computer_act", &delete, Some(port), BOT)
                .as_deref(),
            Some("Delete"),
            "a later Delete must not hide behind the first harmless step"
        );
        assert_eq!(
            mutation_target_element_name(SERVER, "computer_act", &mixed, Some(port), BOT)
                .as_deref(),
            Some("Apply Delete")
        );
        // An unreadable batch proves nothing (the policy side then asks under
        // Otomatik instead of waving it through).
        assert_eq!(
            mutation_target_element_name(SERVER, "computer_act", &serde_json::json!({}), Some(port), BOT),
            None
        );
        // A coordinate target resolves through the hit test, like a click.
        let by_point = serde_json::json!({ "steps": [{ "verb": "click", "target": "50,60" }] });
        assert_eq!(
            mutation_target_element_name(SERVER, "computer_act", &by_point, Some(port), BOT)
                .as_deref(),
            Some("Delete")
        );
    }

    #[tokio::test]
    async fn paused_dispatch_waits_until_hand_back() {
        // §10.3: take sonrası çağrı park eder; hand_back sonrası read devam eder.
        let control = FakeControl::new();
        control.take();
        let provider = FakeProvider::new(vec![(
            "get_window_state",
            payload("tree", Some(window_state_structured(7, "s1", ""))),
        )]);
        let provider = Arc::new(provider);
        let control = Arc::new(control);
        let task = {
            let provider = provider.clone();
            let control = control.clone();
            tokio::spawn(async move {
                run(
                    &provider,
                    &control,
                    "get_window_state",
                    serde_json::json!({}),
                )
                .await
            })
        };
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(
            !task.is_finished(),
            "the call must stay parked while the user holds control"
        );
        assert_eq!(
            control.parked_calls(BOT),
            1,
            "parked_calls>0 is the DTO BotWaiting reason"
        );
        assert!(
            provider.calls().is_empty(),
            "driver must not be called while parked"
        );

        control.hand_back();
        let (out, is_error) = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("parked call resumes after hand_back")
            .expect("task panicked");
        assert!(!is_error, "the read proceeds after hand_back: {out}");
        assert_eq!(provider.calls().len(), 1);
        assert_eq!(
            control.parked_calls(BOT),
            0,
            "park counter drops after the wait"
        );
    }

    #[tokio::test]
    async fn cancel_while_paused_reports_not_executed() {
        let control = FakeControl::new();
        control.take();
        let provider = FakeProvider::new(vec![]);
        let cancel = CancelToken::default();
        let exposed = format_mcp_tool_name(SERVER, "click");
        let pending = execute_computer_tool_call(
            &provider,
            &control,
            &cancel,
            BOT,
            "call_1",
            SERVER,
            "click",
            &exposed,
            serde_json::json!({ "x": 1, "y": 2 }),
            ComputerMode::Computer,
            None,
            VisualPolicy::default(),
            Duration::from_secs(5),
            None,
        );
        tokio::pin!(pending);
        tokio::select! {
            result = &mut pending => panic!("must stay parked, got {result:?}"),
            _ = tokio::time::sleep(Duration::from_millis(50)) => {}
        }
        cancel.cancel();
        let ToolCallOutcome {
            text: out,
            is_error,
            ..
        } = pending.await;
        assert!(is_error, "cancelled while parked is an honest error");
        assert!(
            out.contains("eylem çalıştırılmadı"),
            "not-executed text: {out}"
        );
        assert!(provider.calls().is_empty(), "provider must see 0 calls");
    }

    #[tokio::test]
    async fn stop_while_paused_reports_stopped() {
        let control = Arc::new(FakeControl::new());
        control.take();
        let provider = Arc::new(FakeProvider::new(vec![]));
        let task = {
            let provider = provider.clone();
            let control = control.clone();
            tokio::spawn(
                async move { run(&provider, &control, "click", serde_json::json!({})).await },
            )
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        control.stop();
        let (out, is_error) = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("stop wakes the parked call")
            .expect("task panicked");
        assert!(is_error, "stopped while parked is an honest error");
        assert!(out.contains("Oturum durduruldu"), "stopped text: {out}");
        assert!(provider.calls().is_empty(), "provider must see 0 calls");
    }

    #[tokio::test]
    async fn first_mutation_after_hand_back_is_refused() {
        // §4.4: needs_fresh_read varken click ret; başarılı read sonrası geçer.
        let mut control = FakeControl::new();
        control.inner = Mutex::new(FakeInner {
            needs_fresh_read: true,
            ..FakeInner::default()
        });
        let provider = FakeProvider::new(vec![
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(9, "s9", ""))),
            ),
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
        ]);

        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(
            is_error,
            "first mutation after hand_back must be refused: {out}"
        );
        assert!(out.contains("read the current state first"), "{out}");
        assert!(
            provider.calls().is_empty(),
            "refused mutation never dispatches"
        );
        assert!(
            control.needs_fresh_read(BOT),
            "the refusal keeps the flag set"
        );

        let (out, is_error) = run(
            &provider,
            &control,
            "get_window_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_error, "the fresh read itself passes: {out}");
        assert!(!control.needs_fresh_read(BOT), "read clears the flag");

        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "mutation passes after the fresh read: {out}");
        assert!(
            out.contains("post-state:"),
            "mutation is post-checked: {out}"
        );
    }

    #[tokio::test]
    async fn stale_epoch_mutation_is_refused_after_hand_back() {
        // §4.3 bayat eylem: park sırasında epoch değiştiyse mutasyon ret alır.
        let control = Arc::new(FakeControl::new());
        control.take();
        let provider = Arc::new(FakeProvider::new(vec![]));
        let task = {
            let provider = provider.clone();
            let control = control.clone();
            tokio::spawn(async move {
                run(&provider, &control, "click", serde_json::json!({ "x": 1 })).await
            })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        control.hand_back();
        let (out, is_error) = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("hand_back wakes the parked call")
            .expect("task panicked");
        assert!(is_error, "stale-epoch mutation must be refused: {out}");
        assert!(out.contains("read the current state first"), "{out}");
        assert!(
            provider.calls().is_empty(),
            "stale mutation never dispatches"
        );
    }

    #[tokio::test]
    async fn post_state_confirmed_on_value_readback() {
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "type_text",
                payload(
                    "wrote",
                    Some(serde_json::json!({
                        "effect": "confirmed",
                        "delivery": { "mode": "background" },
                        "evidence": [{ "kind": "value_readback" }],
                    })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(10, "s2", "hello"))),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hello" }),
        )
        .await;
        assert!(!is_error, "sent action is not an error: {out}");
        assert!(
            out.contains("post-state: confirmed (value_readback)"),
            "{out}"
        );
        let actions = control.actions();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].outcome, ControlOutcome::Confirmed);
        assert_eq!(actions[0].delivery.as_deref(), Some("background"));
    }

    #[tokio::test]
    async fn post_state_observed_changed_on_revision() {
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            // Same snapshot_id, moved revision: the revision is the signal.
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(11, "s1", ""))),
            ),
        ]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: observed-changed (revision 10→11)"),
            "{out}"
        );
    }

    #[tokio::test]
    async fn snapshot_id_bump_is_not_observed_change() {
        // §6.2 V-C0 düzeltmesi: yalnız snapshot_id değişti, revision aynı -> Unverified.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(10, "s2", ""))),
            ),
        ]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: unverified"),
            "must not claim a change: {out}"
        );
        assert!(!out.contains("observed-changed"), "{out}");
        assert!(
            out.contains("Do not repeat this action blindly"),
            "unverified carries the honest warning: {out}"
        );
    }

    #[tokio::test]
    async fn post_state_reads_structured_json_not_text() {
        // Metin revision'ın değiştiğini bağırsa da structured aynıysa
        // sınıf Unverified kalır: kaynak structuredContent (§6.2 step 4).
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked; ui_tree_revision now 99",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                payload(
                    "tree ui_tree_revision: 99",
                    Some(window_state_structured(10, "s2", "")),
                ),
            ),
        ]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: unverified"),
            "text must not drive the class: {out}"
        );
    }

    #[tokio::test]
    async fn post_state_unverified_never_retries() {
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({
                        "effect": "unverifiable",
                        "hint": "a repeat can toggle or double-fire",
                    })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(10, "s2", ""))),
            ),
        ]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "{out}");
        let calls = provider.calls();
        assert_eq!(
            calls
                .iter()
                .filter(|name| name.ends_with("__click"))
                .count(),
            1,
            "the mutation fires exactly once: {calls:?}"
        );
        assert_eq!(
            calls.len(),
            2,
            "mutation + exactly one post-read: {calls:?}"
        );
        assert!(
            out.contains("a repeat can toggle or double-fire"),
            "driver hint survives: {out}"
        );
    }

    #[tokio::test]
    async fn post_state_without_pre_observation_is_unverified() {
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            ("get_desktop_state", payload("desktop", None)),
        ]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "{out}");
        assert!(out.contains("post-state: unverified"), "{out}");
        assert!(
            out.contains("read the state first"),
            "honest next step: {out}"
        );
        let calls = provider.calls();
        assert!(
            calls
                .iter()
                .any(|name| name.ends_with("__get_desktop_state")),
            "no window to re-read, so the desktop post-read runs: {calls:?}"
        );
    }

    #[tokio::test]
    async fn desktop_action_uses_frame_fingerprint() {
        let before = ToolCallPayload {
            text: "desktop".to_string(),
            is_error: false,
            images: vec![ToolImageBlock {
                mime: "image/png".to_string(),
                data_base64: "aW1nLWEtYnl0ZXM=".to_string(),
            }],
            structured: None,
        };
        let control = FakeControl::new();
        control.seed(ObservationRecord {
            fingerprint: desktop_fingerprint(&before),
            ..ObservationRecord::default()
        });
        let after = ToolCallPayload {
            text: "desktop".to_string(),
            is_error: false,
            images: vec![ToolImageBlock {
                mime: "image/png".to_string(),
                data_base64: "aW1nLWItYnl0ZXM=".to_string(),
            }],
            structured: None,
        };
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            ("get_desktop_state", after),
        ]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: observed-changed (frame fingerprint"),
            "desktop change detector: {out}"
        );
    }

    #[tokio::test]
    async fn sensitive_form_write_is_refused() {
        // §8: pre-ağaçta is_password:true -> ret, sürücü çağrısı yok, sır metinde yok.
        let control = FakeControl::new();
        let mut observation = window_observation(10, "s1", "");
        observation.elements[0].is_password = true;
        control.seed(observation);
        let provider = FakeProvider::new(vec![]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hunter2-secret" }),
        )
        .await;
        assert!(is_error, "sensitive write must be refused: {out}");
        assert!(
            out.contains("sensitive field writes need the bot's secret line"),
            "{out}"
        );
        assert!(
            provider.calls().is_empty(),
            "driver must never see the write"
        );
        assert!(
            !out.contains("hunter2"),
            "the secret value never echoes: {out}"
        );
    }

    #[tokio::test]
    async fn coordinate_text_write_is_refused() {
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "x": 100, "y": 50, "text": "hello" }),
        )
        .await;
        assert!(is_error, "coordinate write must be refused: {out}");
        assert!(
            out.contains("coordinate-targeted text writes are not allowed"),
            "{out}"
        );
        assert!(
            provider.calls().is_empty(),
            "driver must never see the write"
        );
    }

    #[tokio::test]
    async fn non_sensitive_form_write_passes() {
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "set_value",
                payload(
                    "wrote",
                    Some(serde_json::json!({
                        "effect": "confirmed",
                        "evidence": [{ "kind": "value_readback" }],
                    })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(10, "s2", "hello"))),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "set_value",
            serde_json::json!({ "element_token": "s1:0", "value": "hello" }),
        )
        .await;
        assert!(!is_error, "non-sensitive token write passes: {out}");
        assert!(out.contains("post-state: confirmed"), "{out}");
        assert!(
            provider
                .calls()
                .iter()
                .any(|name| name.ends_with("__set_value")),
            "the write reached the driver: {:?}",
            provider.calls()
        );
    }

    #[tokio::test]
    async fn computer_tool_denylist_blocks_run_script() {
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![]);
        for raw in [
            "run_script",
            "evaluate_script",
            "execute_script",
            "set_input_files",
        ] {
            let (out, is_error) = run(&provider, &control, raw, serde_json::json!({})).await;
            assert!(is_error, "{raw} must be refused: {out}");
            assert!(
                out.contains("computer driver partition"),
                "{raw}: the refusal names the partition: {out}"
            );
        }
        assert!(provider.calls().is_empty(), "denied tools never dispatch");
    }

    #[tokio::test]
    async fn foreground_delivery_runs_when_gates_pass_and_still_enforces_safety() {
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked fg",
                    Some(serde_json::json!({ "delivery": { "mode": "foreground" } })),
                ),
            ),
            (
                "get_window_state",
                payload("after1", Some(window_state_structured(11, "s2", ""))),
            ),
            (
                "click",
                payload(
                    "clicked fg2",
                    Some(serde_json::json!({ "delivery": { "mode": "foreground" } })),
                ),
            ),
            (
                "get_window_state",
                payload("after2", Some(window_state_structured(12, "s3", ""))),
            ),
        ]);
        for args in [
            serde_json::json!({ "element_token": "s1:0", "delivery_mode": "foreground" }),
            serde_json::json!({ "element_token": "s1:0", "foreground": true }),
        ] {
            let (out, is_error) = run(&provider, &control, "click", args).await;
            assert!(!is_error, "foreground click must succeed when safe: {out}");
        }
        assert_eq!(provider.calls().len(), 4);

        // Sensitive form writes with delivery_mode: "foreground" stay blocked.
        let mut pwd_obs = window_observation(12, "s3", "");
        pwd_obs.elements = vec![ElementMeta {
            element_token: "s3:0".into(),
            role: "Edit".into(),
            name: Some("Password".into()),
            is_password: true,
            value: None,
        }];
        control.seed(pwd_obs);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s3:0", "text": "hunter2", "delivery_mode": "foreground" }),
        )
        .await;
        assert!(
            is_error,
            "sensitive foreground write must stay blocked: {out}"
        );
        assert!(out.contains("sensitive field"), "{out}");
    }

    #[tokio::test]
    async fn batch_actions_is_gated_as_mutation() {
        // `computer_act` is the batch the model can still call; the driver's
        // old `batch_actions` synthetic is gone from the surface, so the
        // mutation-class rule is pinned on the semantic tool (and the driver
        // name stays classified for the partition/probe paths).
        assert!(is_mutation_tool("batch_actions"));
        assert!(is_mutation_tool("computer_act"));
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        control.take();
        control.hand_back();
        let provider = FakeProvider::new(vec![]);
        let (out, is_error) = run(
            &provider,
            &control,
            "computer_act",
            serde_json::json!({ "steps": [{ "verb": "scroll", "direction": "down" }] }),
        )
        .await;
        assert!(
            is_error,
            "the semantic batch must require a fresh read after hand-back: {out}"
        );
        assert!(out.contains("read the current state first"), "{out}");
        assert!(provider.calls().is_empty());
    }

    /// A `computer_act` payload carrying the batch's own end observation
    /// (`observe_after`): revision 11 on snapshot `s2`.
    fn batch_payload_with_observation(image: Option<&str>, revision: u64) -> ToolCallPayload {
        ToolCallPayload {
            text: "batch_actions: 1/1 action(s) executed.\n\n[observe_after]\ntree".to_string(),
            is_error: false,
            images: image
                .map(|data| {
                    vec![ToolImageBlock {
                        mime: "image/png".to_string(),
                        data_base64: data.to_string(),
                    }]
                })
                .unwrap_or_default(),
            structured: Some(serde_json::json!({
                "executed": 1,
                "planned": 1,
                "failed": false,
                "observed": true,
                "ui_tree_revision": revision,
                "observation": window_state_structured(revision, "s2", ""),
            })),
        }
    }

    #[tokio::test]
    async fn batch_observe_after_suppresses_the_gate_post_read() {
        // The batch's `observe_after` read IS the §6.2 step 3 post-read, so
        // the gate consumes it instead of walking the tree a second time:
        // one batch = one walk.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![("computer_act", batch_payload_with_observation(None, 11))]);
        let (out, is_error) = run(
            &provider,
            &control,
            "computer_act",
            serde_json::json!({
                "observe_after": true,
                "steps": [{ "tool": "click", "args": {} }],
            }),
        )
        .await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: observed-changed"),
            "the batch's own observation classifies the post-state: {out}"
        );
        assert!(out.contains("revision 10→11"), "{out}");
        let calls = provider.calls();
        assert_eq!(
            calls.len(),
            1,
            "only the batch call: no second post-read walk: {calls:?}"
        );
        assert!(calls[0].ends_with("__computer_act"), "{calls:?}");
        // The consumed observation became the baseline (fresh tokens).
        let observation = control.observation(BOT).expect("baseline observation");
        assert_eq!(observation.snapshot_id.as_deref(), Some("s2"));
        assert_eq!(observation.ui_tree_revision, Some(11));
        assert_eq!(observation.pid, Some(42));
    }

    #[tokio::test]
    async fn batch_observation_by_default_suppresses_the_gate_post_read() {
        // `observe_after` is the batch default (schema + executor), so the
        // ordinary path is: the batch ends with its own read and the gate
        // consumes it. The args carry no flag here on purpose — the skip is
        // driven by the result marker, never by the caller's flag.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![(
            "computer_act",
            batch_payload_with_observation(None, 11),
        )]);
        let (out, is_error) = run(
            &provider,
            &control,
            "computer_act",
            serde_json::json!({ "steps": [{ "tool": "click", "args": {} }] }),
        )
        .await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: observed-changed"),
            "the batch's default observation classifies the post-state: {out}"
        );
        let calls = provider.calls();
        assert_eq!(
            calls.len(),
            1,
            "one batch = one tree walk, no second post-read: {calls:?}"
        );
        assert!(calls[0].ends_with("__computer_act"), "{calls:?}");
    }

    #[tokio::test]
    async fn batch_embedded_observation_never_bypasses_the_fresh_read_gate() {
        // The embedded observation is a result-side convenience. It must not
        // stand in for the §4.4 fresh-read rule after a user hand-back: the
        // call is refused before the driver, so the approval/freshness side
        // of the gate is untouched by it.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        control.take();
        control.hand_back();
        let provider = FakeProvider::new(vec![(
            "computer_act",
            batch_payload_with_observation(None, 11),
        )]);
        let (out, is_error) = run(
            &provider,
            &control,
            "computer_act",
            serde_json::json!({ "steps": [{ "tool": "click", "args": {} }] }),
        )
        .await;
        assert!(
            is_error,
            "a batch observation cannot replace the fresh read: {out}"
        );
        assert!(out.contains("read the current state first"), "{out}");
        assert!(provider.calls().is_empty());
    }

    #[tokio::test]
    async fn batch_without_observe_after_takes_exactly_one_post_read() {
        // No embedded observation: the historical single post-read still
        // runs (exactly one), never two.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "computer_act",
                payload(
                    "batch_actions: 1/1 action(s) executed.",
                    Some(serde_json::json!({ "executed": 1, "planned": 1 })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(11, "s2", ""))),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "computer_act",
            serde_json::json!({ "steps": [{ "tool": "click", "args": {} }] }),
        )
        .await;
        assert!(!is_error, "{out}");
        let calls = provider.calls();
        assert_eq!(
            calls.len(),
            2,
            "batch + exactly one post-read: {calls:?}"
        );
        assert!(calls[1].ends_with("__get_window_state"), "{calls:?}");
    }

    #[tokio::test]
    async fn batch_unusable_observation_falls_back_to_own_post_read() {
        // `observed: true` but no window identity in the nested record
        // (degraded read): consuming it would drop the baseline, so the
        // gate takes its own post-read instead.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "computer_act",
                payload(
                    "batch_actions: 1/1 action(s) executed.",
                    Some(serde_json::json!({
                        "executed": 1,
                        "observed": true,
                        "observation": { "snapshot_id": "s9" },
                    })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(11, "s2", ""))),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "computer_act",
            serde_json::json!({ "observe_after": true, "steps": [{ "tool": "click", "args": {} }] }),
        )
        .await;
        assert!(!is_error, "{out}");
        let calls = provider.calls();
        assert_eq!(
            calls.len(),
            2,
            "an unusable observation falls back to one post-read: {calls:?}"
        );
    }

    #[tokio::test]
    async fn batch_observation_frame_reaches_unverified_outcome() {
        // A batch that asked for `observe_screenshot` carries the frame; on
        // an Unverified post-state that frame is the one "what happened?"
        // answer — still without any extra read.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![(
            "computer_act",
            batch_payload_with_observation(Some("aW1nLWJhdGNo"), 10),
        )]);
        let outcome = run_outcome(
            &provider,
            &control,
            "computer_act",
            serde_json::json!({ "observe_after": true, "observe_screenshot": true, "steps": [{ "tool": "click", "args": {} }] }),
            enabled_policy(),
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            outcome.text.contains("post-state: unverified"),
            "same revision means no observed change: {outcome:?}"
        );
        assert_eq!(
            provider.calls().len(),
            1,
            "the frame rides the batch payload, no second read"
        );
        assert_eq!(outcome.images.len(), 1);
        assert_eq!(outcome.images[0].data_base64, "aW1nLWJhdGNo");
    }

    #[tokio::test]
    async fn window_post_read_frame_is_pre_downscaled() {
        // The post-read frame only feeds the Unverified fallback, so the
        // gate asks for the 1280x720 class instead of a full-size capture;
        // the screenshot flag itself is untouched.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                window_post_payload("aW1nLWZyYW1l", 10, "s2", ""),
            ),
        ]);
        let _ = run_outcome(
            &provider,
            &control,
            "click",
            serde_json::json!({}),
            enabled_policy(),
        )
        .await;
        assert_eq!(
            provider.screenshot_flag_for("get_window_state"),
            Some(true),
            "the screenshot request itself is unchanged"
        );
        let post_args = provider
            .call_args
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(name, _)| name.ends_with("__get_window_state"))
            .map(|(_, args)| args.clone())
            .expect("post-read args recorded");
        assert_eq!(post_args["max_width"], SCREENSHOT_WIDTH);
        assert_eq!(post_args["max_height"], SCREENSHOT_HEIGHT);
    }

    #[tokio::test]
    async fn background_unavailable_is_passed_through() {
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let refusal = ToolCallPayload {
            text: "refused: background_unavailable (foreground escalation recommended)".to_string(),
            is_error: true,
            images: Vec::new(),
            structured: Some(serde_json::json!({ "status": "refused" })),
        };
        let provider = FakeProvider::new(vec![("click", refusal)]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(is_error, "a driver refusal stays an error: {out}");
        assert!(
            out.contains("background_unavailable"),
            "refusal verbatim: {out}"
        );
        assert_eq!(
            provider.calls().len(),
            1,
            "no retry, no post-read, no escalation"
        );
    }

    #[tokio::test]
    async fn uwp_target_mutation_is_refused() {
        let mut control = FakeControl::new();
        control.inner = Mutex::new(FakeInner {
            app_kind: ComputerAppKind::Uwp,
            ..FakeInner::default()
        });
        let provider = FakeProvider::new(vec![(
            "get_window_state",
            payload("tree", Some(window_state_structured(3, "s3", ""))),
        )]);

        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(is_error, "UWP mutation must be refused: {out}");
        assert!(
            out.contains("UWP/AppContainer targets are not supported"),
            "{out}"
        );
        assert!(
            provider.calls().is_empty(),
            "refused mutation never dispatches"
        );

        let (out, is_error) = run(
            &provider,
            &control,
            "get_window_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_error, "reads stay free on a UWP target: {out}");
    }

    #[tokio::test]
    async fn computer_server_under_browser_mode_is_refused() {
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![]);
        let (out, is_error) = run_mode(
            &provider,
            &control,
            "click",
            serde_json::json!({}),
            ComputerMode::Browser,
        )
        .await;
        assert!(is_error, "Browser mode must refuse the driver: {out}");
        assert!(
            out.contains("only available in Bilgisayarım/Sanal Makine mode"),
            "{out}"
        );
        assert!(provider.calls().is_empty());
    }

    #[tokio::test]
    async fn allowlisted_tool_with_control_passes() {
        let control = FakeControl::new();
        // A model-visible read (`get_screen_size` is withheld from the model
        // surface, so it must never stand in for the happy path here).
        let provider = FakeProvider::new(vec![("list_windows", payload("window list", None))]);
        let (out, is_error) = run(&provider, &control, "list_windows", serde_json::json!({})).await;
        assert!(!is_error, "happy path: {out}");
        assert_eq!(out, "window list");
        assert_eq!(provider.calls().len(), 1, "reads dispatch exactly once");
    }

    #[tokio::test]
    async fn executor_floor_admits_driver_verbs_and_refuses_forbidden_names() {
        // v2 withholds every driver verb from the **model** surface
        // (`kumo_proto::MODEL_HIDDEN_COMPUTER_TOOLS`); "withheld" is not
        // "forbidden". The gate is the executor's floor for every dispatch
        // path (the middleware, the relay, the health probe), so it asks the
        // driver-partition question: an allowlisted driver verb runs for an
        // internal caller, while a code-exec name is never dispatched.
        //
        // The model's own door is `mcp_surface::computer_surface_denial`
        // (pinned by its own tests: advertise and dispatch share one verdict).
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![]);
        for raw in ["get_screen_size", "health_report", "check_permissions", "get_guide"] {
            let (out, is_error) = run(&provider, &control, raw, serde_json::json!({})).await;
            assert!(
                !is_error,
                "{raw} is allowlisted on the driver partition and must run: {out}"
            );
            assert!(
                provider.calls().iter().any(|call| call.ends_with(raw)),
                "{raw} really dispatched: {:?}",
                provider.calls()
            );
        }
        for raw in ["run_script", "run_script_js", "execute_script"] {
            let (out, is_error) = run(&provider, &control, raw, serde_json::json!({})).await;
            assert!(is_error, "{raw} must be refused: {out}");
            assert!(
                out.contains("computer driver partition"),
                "{raw}: the refusal names the reason: {out}"
            );
            assert!(
                !out.contains('\n'),
                "{raw}: the refusal is a single line: {out}"
            );
        }
        assert!(
            !provider
                .calls()
                .iter()
                .any(|call| call.contains("run_script") || call.contains("execute_script")),
            "forbidden names never dispatch: {:?}",
            provider.calls()
        );
    }

    #[tokio::test]
    async fn dry_run_refuses_mutation_but_reads_stay_free() {
        // Plan-only flight: the gate itself re-checks the refusal (the
        // pre-approval copy lives in `tool_exec`, covered by the loop test).
        // A read must still dispatch (the plan needs the observation), a
        // mutation must not, and the refusal is one model-visible line.
        let dry = Some(ComputerFlightConfig {
            dry_run: true,
            ..Default::default()
        });
        let control = FakeControl::new();

        let reads = FakeProvider::new(vec![("list_windows", payload("window list", None))]);
        let read = run_flight(
            &reads,
            &control,
            "list_windows",
            serde_json::json!({}),
            dry,
        )
        .await;
        assert!(!read.is_error, "a read stays free: {}", read.text);
        assert_eq!(read.text, "window list", "the driver result is unchanged");
        assert_eq!(reads.calls().len(), 1, "the read really dispatched");

        let mutations = FakeProvider::new(vec![("click", payload("clicked", None))]);
        let click = run_flight(
            &mutations,
            &control,
            "click",
            serde_json::json!({ "x": 1, "y": 2 }),
            dry,
        )
        .await;
        assert!(click.is_error, "a mutation is an honest error: {}", click.text);
        assert!(click.text.contains(DRY_RUN_REFUSAL), "{}", click.text);
        assert!(
            click.text.contains("planı yaz ve dur"),
            "the model is told what to do instead: {}",
            click.text
        );
        assert!(
            click.text.contains("tool 'click'"),
            "the refusal names the refused tool: {}",
            click.text
        );
        assert!(
            !click.text.contains('\n'),
            "one line, model-visible: {}",
            click.text
        );
        assert!(
            mutations.calls().is_empty(),
            "the driver must never see a dry-run mutation: {:?}",
            mutations.calls()
        );
        assert_eq!(
            control.parked_calls(BOT),
            0,
            "no mutation means no park: the call returns before the gate waits"
        );
    }

    #[tokio::test]
    async fn dry_run_off_keeps_the_dispatch_path_exactly_as_before() {
        // `None` is every bot stored before this field existed; an explicit
        // `dry_run: false` is the same "actions may run". Both must behave
        // exactly like the pre-dry-run gate: the click dispatches and the
        // post-read runs.
        let run_one = |flight: Option<ComputerFlightConfig>| async move {
            let control = FakeControl::new();
            control.seed(window_observation(10, "s1", ""));
            let provider = FakeProvider::new(vec![
                (
                    "click",
                    payload(
                        "clicked",
                        Some(serde_json::json!({ "effect": "unverifiable" })),
                    ),
                ),
                (
                    "get_window_state",
                    payload("tree", Some(window_state_structured(10, "s2", ""))),
                ),
            ]);
            let outcome = run_flight(
                &provider,
                &control,
                "click",
                serde_json::json!({ "element_token": "s1:0" }),
                flight,
            )
            .await;
            (outcome, provider.calls().to_vec())
        };

        let (absent, absent_calls) = run_one(None).await;
        let (explicit_off, off_calls) = run_one(Some(ComputerFlightConfig {
            dry_run: false,
            ..Default::default()
        }))
        .await;

        assert!(!absent.is_error, "no flight config: {}", absent.text);
        assert!(
            !absent.text.contains(DRY_RUN_REFUSAL),
            "no flight config must never mention dry-run: {}",
            absent.text
        );
        assert!(
            absent_calls.iter().any(|c| c.ends_with("__click")),
            "the click dispatches without a flight config: {absent_calls:?}"
        );

        assert_eq!(
            explicit_off.text, absent.text,
            "`dry_run: false` is byte-identical to no flight config"
        );
        assert_eq!(explicit_off.is_error, absent.is_error);
        assert_eq!(off_calls, absent_calls, "same dispatch sequence");
    }

    #[test]
    fn mutation_and_fresh_read_classification_matches_contract_lists() {
        for tool in [
            "click",
            "double_click",
            "right_click",
            "drag",
            "scroll",
            "type_text",
            "press_key",
            "hotkey",
            "set_value",
            "invoke_menu",
            "launch_app",
            "kill_app",
            "set_window_frame",
        ] {
            assert!(is_mutation_tool(tool), "{tool} is a §6.1 mutation");
        }
        for tool in [
            "get_window_state",
            "get_desktop_state",
            "list_windows",
            "move_cursor",
            "bring_to_front",
            "set_agent_cursor_enabled",
            "start_session",
        ] {
            assert!(!is_mutation_tool(tool), "{tool} is not a mutation");
        }
        assert!(is_fresh_read_tool("get_window_state"));
        assert!(is_fresh_read_tool("get_desktop_state"));
        assert!(is_fresh_read_tool("verify_state"));
        assert!(!is_fresh_read_tool("list_windows"));
        // Lane C synthetics: scroll is a mutation, wait is a fresh read.
        assert!(is_mutation_tool("scroll_into_view"));
        assert!(!is_mutation_tool("wait_for_change"));
        assert!(is_fresh_read_tool("wait_for_change"));
        assert!(!is_fresh_read_tool("scroll_into_view"));
    }

    #[test]
    fn sensitivity_uses_is_password_first_then_name_patterns() {
        let password_meta = ElementMeta {
            element_token: "s:0".to_string(),
            role: "Edit".to_string(),
            name: Some("Notes".to_string()),
            is_password: true,
            value: None,
        };
        assert_eq!(classify_form_target(&password_meta), Sensitivity::Sensitive);

        let named_meta = ElementMeta {
            name: Some("Şifre".to_string()),
            is_password: false,
            ..password_meta.clone()
        };
        assert_eq!(
            classify_form_target(&named_meta),
            Sensitivity::Sensitive,
            "name pattern is the second signal"
        );

        let plain_meta = ElementMeta {
            name: Some("Search".to_string()),
            is_password: false,
            ..password_meta
        };
        assert_eq!(classify_form_target(&plain_meta), Sensitivity::Normal);
    }

    #[test]
    fn driver_dispatch_args_strips_only_the_risk_claim() {
        // The model's own `risk` claim is KumoBot's gate argument: the driver
        // copy must not carry it (a strict input schema may reject an
        // unknown field), while everything else survives byte-for-byte and
        // the caller's original value stays intact for the audit row/card.
        let original = serde_json::json!({
            "element_token": "s1:0",
            "risk": "low",
            "payload": { "risk": "nested" },
        });
        let dispatch = driver_dispatch_args(&original);
        assert!(dispatch.get("risk").is_none(), "{dispatch}");
        assert_eq!(
            dispatch.get("element_token"),
            Some(&serde_json::json!("s1:0"))
        );
        assert_eq!(
            dispatch["payload"]["risk"],
            serde_json::json!("nested"),
            "a nested risk belongs to the driver's own payload"
        );
        assert_eq!(
            original.get("risk"),
            Some(&serde_json::json!("low")),
            "the caller keeps the original arguments"
        );

        // No claim, or no object at all: the same value comes back unchanged.
        for args in [
            serde_json::json!({}),
            serde_json::json!({ "element_token": "s1:0" }),
            serde_json::json!(null),
            serde_json::json!("not-an-object"),
            serde_json::json!([1, 2, 3]),
        ] {
            assert_eq!(driver_dispatch_args(&args), args);
        }
        // The key is the gate's, whatever type the model put in it.
        assert!(driver_dispatch_args(&serde_json::json!({ "risk": 0.5 }))
            .get("risk")
            .is_none());
    }

    #[test]
    fn click_target_name_resolves_from_the_element_table_or_the_browser_label() {
        let control = FakeControl::new();
        control.seed(ObservationRecord {
            pid: Some(42),
            window_id: Some(1001),
            ui_tree_revision: Some(7),
            snapshot_id: Some("s1".to_string()),
            elements: vec![
                ElementMeta {
                    element_token: "s1:0".into(),
                    role: "Button".into(),
                    name: Some("Gönder".into()),
                    is_password: false,
                    value: None,
                },
                ElementMeta {
                    element_token: "s1:1".into(),
                    role: "Button".into(),
                    name: Some("   ".into()),
                    is_password: false,
                    value: None,
                },
            ],
            ..ObservationRecord::default()
        });

        // A driver click resolves the label of the token it presses.
        let click = serde_json::json!({ "element_token": "s1:0" });
        let port: &dyn ComputerControlPort = &control;
        assert_eq!(
            mutation_target_element_name("computer-y", "click", &click, Some(port), BOT)
                .as_deref(),
            Some("Gönder")
        );
        // Only the click family: typing into or scrolling the same element
        // is not a click, so its label proves no sert-sınıf class.
        for tool in [
            "type_text",
            "set_value",
            "scroll",
            "invoke_menu",
            "get_window_state",
            "bring_to_front",
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", tool, &click, Some(port), BOT),
                None,
                "{tool}"
            );
        }
        // A blank label, an unknown token, or a token from another snapshot
        // proves nothing (fail-closed: no name, no class).
        for args in [
            serde_json::json!({ "element_token": "s1:1" }),
            serde_json::json!({ "element_token": "s2:0" }),
            serde_json::json!({ "element_token": 7 }),
            serde_json::json!({}),
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", "click", &args, Some(port), BOT),
                None,
                "{args}"
            );
        }
        // No wired control = no provable driver label.
        assert_eq!(
            mutation_target_element_name("computer-y", "click", &click, None, BOT),
            None
        );

        // The browser surface: Playwright's `ref` is the real target, so a
        // call that only carries the model's prose is not evidence when a
        // ref exists (see `browser_click_target_is_the_ref_not_the_label`).
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "element": "Send message", "ref": "s1e5" }),
                None,
                BOT,
            ),
            None,
            "an unresolvable ref proves nothing (fail-closed)"
        );
        // With no ref at all, Playwright resolves the label itself, so the
        // label is the locator and stays an escalation signal.
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "element": "Send message" }),
                None,
                BOT,
            )
            .as_deref(),
            Some("Send message")
        );
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "element": "   " }),
                None,
                BOT,
            ),
            None
        );
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_navigate",
                &serde_json::json!({ "element": "Send" }),
                None,
                BOT,
            ),
            None,
            "navigation is not a click"
        );
    }

    #[test]
    fn browser_click_target_is_the_ref_not_the_label() {
        // BLOCKER: `element` is the model's own prose, so `{element:"Button"}`
        // used to hide a click on "Gönder". The snapshot `ref` is the
        // authoritative target and must win.
        let control = FakeControl::new();
        control.seed_browser(BrowserElements {
            server_id: "browser-b1".to_string(),
            elements: vec![
                ElementMeta {
                    element_token: "s1e5".into(),
                    role: "Button".into(),
                    name: Some("Gönder".into()),
                    is_password: false,
                    value: None,
                },
                ElementMeta {
                    element_token: "s1e9".into(),
                    role: "Button".into(),
                    name: Some("Ara".into()),
                    is_password: false,
                    value: None,
                },
            ],
        });
        let port: &dyn ComputerControlPort = &control;

        // The ref decides, whatever the label claims.
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "element": "Button", "ref": "s1e5" }),
                Some(port),
                BOT,
            )
            .as_deref(),
            Some("Gönder"),
            "the ref names the real target"
        );
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "element": "Delete account", "ref": "s1e9" }),
                Some(port),
                BOT,
            )
            .as_deref(),
            Some("Ara"),
            "the model cannot talk the table into a class"
        );
        // A ref the table cannot prove proves no name — and the label is
        // NOT substituted for it.
        for args in [
            serde_json::json!({ "element": "Gönder", "ref": "s9e1" }),
            serde_json::json!({ "element": "Gönder", "ref": "  s1e5  extra " }),
        ] {
            assert_eq!(
                mutation_target_element_name("browser-b1", "browser_click", &args, Some(port), BOT),
                None,
                "{args}"
            );
        }
        // No table recorded (no browser read wired yet) = no ref resolution.
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "element": "Gönder", "ref": "s1e5" }),
                None,
                BOT,
            ),
            None
        );
        let empty = FakeControl::new();
        let empty_port: &dyn ComputerControlPort = &empty;
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "element": "Gönder", "ref": "s1e5" }),
                Some(empty_port),
                BOT,
            ),
            None
        );
    }

    #[test]
    fn coordinate_click_and_drag_resolve_the_element_under_the_point() {
        // BLOCKER: `click {x,y}` carried no token, so it classified as
        // nothing at all. The point is resolved against the last read's
        // element boxes (smallest named box wins).
        let pairs = vec![
            element("s1:0", "Document", None, false, Some((0, 0, 800, 600))),
            element("s1:1", "Button", Some("Ara"), false, Some((10, 10, 80, 30))),
            element(
                "s1:2",
                "Button",
                Some("Gönder"),
                false,
                Some((600, 540, 120, 40)),
            ),
            // A decorative box inside the button's own box with no name:
            // it must not shadow the named element it sits in.
            element("s1:3", "Image", None, false, Some((650, 545, 10, 10))),
            element(
                "s1:4",
                "Button",
                Some("Sil"),
                false,
                Some((300, 540, 120, 40)),
            ),
        ];
        let control = FakeControl::new();
        control.seed(window_observation_from(11, "s1", pairs));
        let port: &dyn ComputerControlPort = &control;

        // A coordinate click lands on the button the driver would hit.
        for (x, y, expected) in [
            (650.0, 560.0, "Gönder"),
            (40.0, 20.0, "Ara"),
            (350.0, 555.0, "Sil"),
        ] {
            assert_eq!(
                mutation_target_element_name(
                    "computer-y",
                    "click",
                    &serde_json::json!({ "x": x, "y": y }),
                    Some(port),
                    BOT,
                )
                .as_deref(),
                Some(expected),
                "click at ({x},{y})"
            );
        }
        // Outside every named box: no name at all (the approval side's
        // fail-closed path, never a guess).
        for args in [
            serde_json::json!({ "x": 700.0, "y": 100.0 }),
            serde_json::json!({ "x": 1000.0, "y": 1000.0 }),
            serde_json::json!({ "x": "not-a-number", "y": 5 }),
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", "click", &args, Some(port), BOT),
                None,
                "{args}"
            );
        }
        // No observation at all: nothing to hit-test.
        assert_eq!(
            mutation_target_element_name(
                "computer-y",
                "click",
                &serde_json::json!({ "x": 650.0, "y": 560.0 }),
                Some(&FakeControl::new() as &dyn ComputerControlPort),
                BOT,
            ),
            None
        );

        // BLOCKER: `drag` named no target. Both endpoints are resolved, so
        // a drag from a delete row into a send button cannot hide behind
        // the tool name.
        for args in [
            serde_json::json!({
                "from": { "element_token": "s1:4" },
                "to": { "x": 650.0, "y": 560.0 },
            }),
            serde_json::json!({
                "source": { "element_token": "s1:4" },
                "target": { "element_token": "s1:2" },
            }),
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", "drag", &args, Some(port), BOT)
                    .as_deref(),
                Some("Sil Gönder"),
                "{args}"
            );
        }
        // A drag whose endpoints cannot be proven yields nothing.
        assert_eq!(
            mutation_target_element_name(
                "computer-y",
                "drag",
                &serde_json::json!({ "from": { "element_token": "s9:0" }, "to": { "x": 5.0, "y": 5.0 } }),
                Some(port),
                BOT,
            ),
            None
        );
    }

    #[test]
    fn press_key_enter_targets_focus_or_last_interaction_with_a_confirm_marker() {
        // BLOCKER: Enter/Return submits a form and classified as nothing.
        let pairs = vec![
            element("s1:0", "Edit", Some("Notes"), false, Some((100, 100, 200, 40))),
            element(
                "s1:1",
                "Button",
                Some("Gönder"),
                false,
                Some((600, 540, 120, 40)),
            ),
            element(
                "s1:2",
                "Button",
                Some("Sil"),
                false,
                Some((300, 540, 120, 40)),
            ),
        ];
        let control = FakeControl::new();
        control.seed(with_focus(window_observation_from(11, "s1", pairs), 1));
        let port: &dyn ComputerControlPort = &control;

        // Focus wins, and the confirm marker rides along so the policy
        // table can pick its own precedence (send before confirm).
        for args in [
            serde_json::json!({ "key": "Enter" }),
            serde_json::json!({ "key": "Return" }),
            serde_json::json!({ "key": "KP_Enter" }),
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", "press_key", &args, Some(port), BOT)
                    .as_deref(),
                Some("Gönder confirm"),
                "{args}"
            );
        }
        // Ctrl+Enter is the same commit through the combination path.
        for args in [
            serde_json::json!({ "keys": ["ctrl", "enter"] }),
            serde_json::json!({ "keys": "CTRL+Return" }),
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", "hotkey", &args, Some(port), BOT)
                    .as_deref(),
                Some("Gönder confirm"),
                "{args}"
            );
        }
        // Keys that do not commit a form prove nothing.
        for (tool, args) in [
            ("press_key", serde_json::json!({ "key": "Tab" })),
            ("press_key", serde_json::json!({ "key": "ArrowDown" })),
            ("hotkey", serde_json::json!({ "keys": ["ctrl", "s"] })),
            ("press_key", serde_json::json!({})),
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", tool, &args, Some(port), BOT),
                None,
                "{tool} {args}"
            );
        }

        // No focus bit in the read: the last interaction element supplies
        // the name (the driver reports no focus for most controls).
        let no_focus = FakeControl::new();
        no_focus.seed(window_observation_from(
            11,
            "s1",
            vec![
                element("s1:2", "Button", Some("Sil"), false, Some((300, 540, 120, 40))),
            ],
        ));
        no_focus.inner.lock().unwrap().last_interaction = Some(LastInteraction {
            element_token: "s1:2".to_string(),
            name: Some("Sil".to_string()),
        });
        let no_focus_port: &dyn ComputerControlPort = &no_focus;
        assert_eq!(
            mutation_target_element_name(
                "computer-y",
                "press_key",
                &serde_json::json!({ "key": "Enter" }),
                Some(no_focus_port),
                BOT,
            )
            .as_deref(),
            Some("Sil confirm")
        );

        // Nothing provable — no read, unwired control — still escalates:
        // an unknown Enter is the form-commit class, not a free key.
        assert_eq!(
            mutation_target_element_name(
                "computer-y",
                "press_key",
                &serde_json::json!({ "key": "Enter" }),
                None,
                BOT,
            )
            .as_deref(),
            Some("confirm")
        );
        assert_eq!(
            mutation_target_element_name(
                "computer-y",
                "press_key",
                &serde_json::json!({ "key": "Enter" }),
                Some(&FakeControl::new() as &dyn ComputerControlPort),
                BOT,
            )
            .as_deref(),
            Some("confirm")
        );
    }

    #[test]
    fn batch_actions_target_is_the_deepest_class_inside_its_steps() {
        // BLOCKER: the batch name alone proved nothing about the steps.
        let pairs = vec![
            element("s1:0", "Button", Some("Ara"), false, Some((10, 10, 80, 30))),
            element("s1:1", "Button", Some("Sil"), false, Some((300, 540, 120, 40))),
            element(
                "s1:2",
                "Button",
                Some("Gönder"),
                false,
                Some((600, 540, 120, 40)),
            ),
        ];
        let control = FakeControl::new();
        control.seed(window_observation_from(11, "s1", pairs));
        let port: &dyn ComputerControlPort = &control;

        let args = serde_json::json!({
            "steps": [
                { "tool": "click", "args": { "element_token": "s1:0" } },
                // Writing into a field is not a press: it proves no class.
                { "tool": "type_text", "args": { "element_token": "s1:1", "text": "x" } },
                { "tool": "double_click", "args": { "element_token": "s1:1" } },
                { "tool": "right_click", "args": { "element_token": "s1:2" } },
                { "tool": "press_key", "args": { "key": "Enter" } },
            ]
        });
        assert_eq!(
            mutation_target_element_name("computer-y", "batch_actions", &args, Some(port), BOT)
                .as_deref(),
            // Every resolved target, in step order: the policy table's own
            // detection order picks the highest class out of them.
            Some("Ara Sil Gönder confirm")
        );

        // The same steps under `actions[]` (the flattened shape).
        let actions = serde_json::json!({
            "actions": [
                { "tool": "click", "args": { "x": 650.0, "y": 560.0 } },
                { "tool": "drag", "args": { "from": { "element_token": "s1:1" }, "to": { "x": 650.0, "y": 560.0 } } }
            ]
        });
        assert_eq!(
            mutation_target_element_name("computer-y", "batch_actions", &actions, Some(port), BOT)
                .as_deref(),
            Some("Gönder Sil"),
            "the drag endpoints join the click target"
        );

        // Nothing resolvable inside the batch: no name, never a guess.
        for args in [
            serde_json::json!({ "steps": [{ "tool": "type_text", "args": { "element_token": "s1:0", "text": "hi" } }] }),
            serde_json::json!({ "steps": [{ "tool": "click", "args": { "element_token": "s9:0" } }] }),
            serde_json::json!({ "steps": [] }),
            serde_json::json!({}),
        ] {
            assert_eq!(
                mutation_target_element_name("computer-y", "batch_actions", &args, Some(port), BOT),
                None,
                "{args}"
            );
        }
        // A nested batch is not a shape this gate dispatches: one level only.
        let nested = serde_json::json!({
            "steps": [{ "tool": "batch_actions", "args": { "steps": [{ "tool": "click", "args": { "element_token": "s1:2" } }] } }]
        });
        assert_eq!(
            mutation_target_element_name("computer-y", "batch_actions", &nested, Some(port), BOT),
            None
        );
    }

    #[test]
    fn batch_step_approval_input_is_unchanged_by_the_observation_default() {
        // Approval is decided from the CALLER's arguments, before dispatch,
        // so every step still feeds it: the batch's own end observation
        // (now the default) is a result-side convenience and can neither
        // mask a hard-class step nor stand in for the decision.
        let pairs = vec![
            element("s1:0", "Button", Some("Ara"), false, Some((10, 10, 80, 30))),
            element("s1:2", "Button", Some("Gönder"), false, Some((600, 540, 120, 40))),
        ];
        let control = FakeControl::new();
        control.seed(window_observation_from(11, "s1", pairs));
        let port: &dyn ComputerControlPort = &control;
        for observe in [None, Some(true), Some(false)] {
            let mut args = serde_json::json!({
                "steps": [
                    { "tool": "click", "args": { "element_token": "s1:0" } },
                    { "tool": "click", "args": { "element_token": "s1:2" } },
                ]
            });
            if let Some(flag) = observe {
                args["observe_after"] = serde_json::json!(flag);
            }
            assert_eq!(
                mutation_target_element_name("computer-y", "batch_actions", &args, Some(port), BOT)
                    .as_deref(),
                Some("Ara Gönder"),
                "every step still feeds the approval class table: {args}"
            );
        }
        assert!(
            is_mutation_tool("batch_actions"),
            "the batch stays a gated mutation, whatever it observes"
        );
    }

    #[test]
    fn batch_dispatch_args_strip_every_step_risk_claim() {
        let original = serde_json::json!({
            "risk": "low",
            "steps": [
                { "tool": "click", "risk": "low", "args": { "element_token": "s1:0", "risk": "high" } },
                { "tool": "type_text", "args": { "element_token": "s1:1", "text": "hi" } },
            ],
            "actions": [{ "tool": "click", "args": { "element_token": "s1:2" } }],
            "payload": { "risk": "nested" },
        });
        let dispatch = driver_dispatch_args(&original);
        assert!(dispatch.get("risk").is_none(), "{dispatch}");
        assert!(
            dispatch["steps"][0].get("risk").is_none(),
            "the step's own claim is a gate argument: {dispatch}"
        );
        assert!(
            dispatch["steps"][0]["args"].get("risk").is_none(),
            "the claim nested in step args must not reach the driver: {dispatch}"
        );
        assert_eq!(
            dispatch["steps"][0]["args"]["element_token"],
            serde_json::json!("s1:0"),
            "the step arguments themselves survive byte-for-byte: {dispatch}"
        );
        assert_eq!(
            dispatch["payload"]["risk"],
            serde_json::json!("nested"),
            "a nested object the driver owns keeps its own key"
        );
        assert_eq!(
            original["steps"][0]["risk"],
            serde_json::json!("low"),
            "the caller keeps the original arguments"
        );

        // Nothing to strip anywhere: the same value comes back unchanged.
        for args in [
            serde_json::json!({ "steps": [{ "tool": "click", "args": { "element_token": "s1:0" } }] }),
            serde_json::json!({ "steps": "not-an-array" }),
            serde_json::json!({}),
        ] {
            assert_eq!(driver_dispatch_args(&args), args);
        }
    }

    #[test]
    fn sensitive_name_patterns_cover_credentials_and_separators() {
        // MAJOR: the old table missed API keys, tokens, OTP/2FA and the
        // Turkish/local spellings, and a separator-renamed label slipped
        // past a plain substring match.
        let meta = |name: &str| ElementMeta {
            element_token: "s:0".to_string(),
            role: "Edit".to_string(),
            name: Some(name.to_string()),
            is_password: false,
            value: None,
        };
        for name in [
            "Password",
            "Şifre",
            "ŞİFRE",
            "Parola",
            "PAROLA",
            "PIN",
            "PİN",
            "CVV",
            "Kart Numarası",
            "KART NUMARASI",
            "Card number",
            "Security code",
            "Güvenlik Kodu",
            "GÜVENLİK KODU",
            "Doğrulama Kodu",
            "DOĞRULAMA KODU",
            "API_KEY",
            "API-Key field",
            "api key",
            "access key",
            "Access Token",
            "client secret",
            "CLIENT_SECRET",
            "Secret",
            "OTP",
            "2FA code",
            "one-time code",
            "One Time Code",
            "Contraseña",
        ] {
            assert_eq!(
                classify_form_target(&meta(name)),
                Sensitivity::Sensitive,
                "{name}"
            );
        }
        for name in ["Notes", "Search", "Ara", "Comment", "Gönder"] {
            assert_eq!(
                classify_form_target(&meta(name)),
                Sensitivity::Normal,
                "{name} is not a credential field"
            );
        }
        // The driver's own flag still wins outright, and a blank name adds
        // no evidence of its own.
        assert_eq!(
            classify_form_target(&ElementMeta {
                name: Some("Notes".to_string()),
                is_password: true,
                ..meta("x")
            }),
            Sensitivity::Sensitive
        );
        assert_eq!(
            classify_form_target(&ElementMeta {
                name: Some("   ".to_string()),
                ..meta("x")
            }),
            Sensitivity::Normal
        );
    }

    #[test]
    fn password_flag_is_three_state_and_unknown_reads_as_sensitive() {
        // MAJOR: a silent read used to mean "plain field" (fail-open).
        assert_eq!(
            PasswordFlag::from_payload(Some(&serde_json::json!(true))),
            PasswordFlag::Known(true)
        );
        assert_eq!(
            PasswordFlag::from_payload(Some(&serde_json::json!(false))),
            PasswordFlag::Known(false)
        );
        for silent in [
            None,
            Some(&serde_json::json!(null)),
            Some(&serde_json::json!("false")),
            Some(&serde_json::json!(0)),
        ] {
            assert_eq!(PasswordFlag::from_payload(silent), PasswordFlag::Unknown);
        }
        assert!(!PasswordFlag::Known(false).is_sensitive());
        assert!(PasswordFlag::Known(true).is_sensitive());
        assert!(
            PasswordFlag::Unknown.is_sensitive(),
            "an unknown flag is the sensitive side"
        );
    }

    #[tokio::test]
    async fn silent_password_flag_refuses_the_write_and_a_known_false_one_passes() {
        // MAJOR end to end: the read never said `is_password`.
        let silent = observation_from_payload(
            &payload(
                "tree",
                Some(serde_json::json!({
                    "pid": 42,
                    "window_id": 1001,
                    "ui_tree_revision": 10,
                    "snapshot_id": "s1",
                    "elements": [{ "element_token": "s1:0", "role": "Edit", "label": "Notes" }],
                })),
            ),
            false,
        );
        assert!(
            silent.elements[0].is_password,
            "the projection is fail-closed"
        );
        assert_eq!(silent.facts[0].password, PasswordFlag::Unknown);
        let control = FakeControl::new();
        control.seed(silent);
        let provider = FakeProvider::new(vec![]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hello" }),
        )
        .await;
        assert!(is_error, "a silent flag must refuse the write: {out}");
        assert!(
            out.contains("sensitive field writes need the bot's secret line"),
            "{out}"
        );
        assert!(provider.calls().is_empty(), "driver must never see it");

        // An explicit `false` is a known plain field: the write still passes.
        let known = observation_from_payload(
            &payload(
                "tree",
                Some(serde_json::json!({
                    "pid": 42,
                    "window_id": 1001,
                    "ui_tree_revision": 10,
                    "snapshot_id": "s1",
                    "elements": [{ "element_token": "s1:0", "role": "Edit", "label": "Notes", "is_password": false }],
                })),
            ),
            false,
        );
        assert_eq!(known.facts[0].password, PasswordFlag::Known(false));
        control.seed(known);
        let provider = FakeProvider::new(vec![
            (
                "set_value",
                payload(
                    "wrote",
                    Some(serde_json::json!({
                        "effect": "confirmed",
                        "evidence": [{ "kind": "value_readback" }],
                    })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(10, "s2", "hello"))),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "set_value",
            serde_json::json!({ "element_token": "s1:0", "value": "hello" }),
        )
        .await;
        assert!(!is_error, "a known false flag keeps writing free: {out}");
        assert!(out.contains("post-state: confirmed"), "{out}");
    }

    #[test]
    fn browser_form_writes_classify_from_the_snapshot_table_or_refuse() {
        // MAJOR: Playwright's own form writes are the browser clone's
        // `type_text`/`set_value`; an unprovable target is a refusal.
        let control = FakeControl::new();
        let port: &dyn ComputerControlPort = &control;
        // No recorded snapshot table yet (the browser read arm is not
        // wired): every target is unknown, so the caller stays fail-closed.
        assert_eq!(
            form_write_target_sensitivity(
                "browser-b1",
                "browser_type",
                &serde_json::json!({ "element": "Password", "ref": "s1e3", "text": "x" }),
                Some(port),
                BOT,
            ),
            None
        );
        control.seed_browser(BrowserElements {
            server_id: "browser-b1".to_string(),
            elements: vec![
                ElementMeta {
                    element_token: "s1e3".into(),
                    role: "textbox".into(),
                    name: Some("Search".into()),
                    is_password: false,
                    value: None,
                },
                ElementMeta {
                    element_token: "s1e4".into(),
                    role: "textbox".into(),
                    name: Some("Password".into()),
                    is_password: false,
                    value: None,
                },
                ElementMeta {
                    element_token: "s1e5".into(),
                    role: "textbox".into(),
                    name: Some("API key".into()),
                    is_password: false,
                    value: None,
                },
            ],
        });
        assert_eq!(
            form_write_target_sensitivity(
                "browser-b1",
                "browser_type",
                &serde_json::json!({ "element": "Password", "ref": "s1e3", "text": "x" }),
                Some(port),
                BOT,
            ),
            Some(Sensitivity::Normal),
            "the ref, not the label, decides"
        );
        for (reference, expected) in [
            ("s1e4", Sensitivity::Sensitive),
            ("s1e5", Sensitivity::Sensitive),
        ] {
            assert_eq!(
                form_write_target_sensitivity(
                    "browser-b1",
                    "browser_type",
                    &serde_json::json!({ "ref": reference, "text": "x" }),
                    Some(port),
                    BOT,
                ),
                Some(expected),
                "{reference}"
            );
        }
        // An unknown ref, or a field with no ref at all, proves nothing.
        for args in [
            serde_json::json!({ "ref": "s9e1", "text": "x" }),
            serde_json::json!({ "element": "Search", "text": "x" }),
            serde_json::json!({}),
        ] {
            assert_eq!(
                form_write_target_sensitivity("browser-b1", "browser_type", &args, Some(port), BOT),
                None,
                "{args}"
            );
        }
        // `browser_fill_form`: the most sensitive field decides, and one
        // unprovable field is enough to make the whole call unknown.
        assert_eq!(
            form_write_target_sensitivity(
                "browser-b1",
                "browser_fill_form",
                &serde_json::json!({
                    "fields": [
                        { "ref": "s1e3", "value": "a" },
                        { "ref": "s1e4", "value": "b" },
                    ]
                }),
                Some(port),
                BOT,
            ),
            Some(Sensitivity::Sensitive)
        );
        assert_eq!(
            form_write_target_sensitivity(
                "browser-b1",
                "browser_fill_form",
                &serde_json::json!({
                    "fields": [
                        { "ref": "s1e3", "value": "a" },
                        { "name": "no-ref", "value": "b" },
                    ]
                }),
                Some(port),
                BOT,
            ),
            None
        );
        // Only form writes are classified here; a click is not one.
        assert_eq!(
            form_write_target_sensitivity(
                "browser-b1",
                "browser_click",
                &serde_json::json!({ "ref": "s1e4" }),
                Some(port),
                BOT,
            ),
            None
        );
    }

    #[test]
    fn browser_key_and_drag_targets_stay_fail_closed() {
        // The browser clone has the same commits as the driver: Enter in a
        // page form, and a drag between two page elements (both `ref`
        // named). An unprovable ref contributes no name; a key press
        // contributes only the `confirm` marker, because a page snapshot
        // carries no focus bit and a stale window table must never name a
        // page control.
        let control = FakeControl::new();
        control.seed_browser(BrowserElements {
            server_id: "browser-b1".to_string(),
            elements: vec![
                ElementMeta {
                    element_token: "s1e7".into(),
                    role: "button".into(),
                    name: Some("Gönder".into()),
                    is_password: false,
                    value: None,
                },
                ElementMeta {
                    element_token: "s1e8".into(),
                    role: "listitem".into(),
                    name: Some("Sil".into()),
                    is_password: false,
                    value: None,
                },
            ],
        });
        // A stale window table is present too: it must not leak a name into
        // the browser verdict.
        control.seed(window_observation_from(
            11,
            "w1",
            vec![element(
                "w1:0",
                "Button",
                Some("Delete account"),
                false,
                Some((10, 10, 80, 30)),
            )],
        ));
        let port: &dyn ComputerControlPort = &control;

        for args in [
            serde_json::json!({ "key": "Enter" }),
            serde_json::json!({ "key": "Return" }),
        ] {
            assert_eq!(
                mutation_target_element_name(
                    "browser-b1",
                    "browser_press_key",
                    &args,
                    Some(port),
                    BOT,
                )
                .as_deref(),
                Some("confirm"),
                "{args}"
            );
        }
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_press_key",
                &serde_json::json!({ "key": "Escape" }),
                Some(port),
                BOT,
            ),
            None
        );

        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_drag",
                &serde_json::json!({
                    "startElement": ["Sil"],
                    "startRef": "s1e8",
                    "endElement": ["Gönder"],
                    "endRef": "s1e7",
                }),
                Some(port),
                BOT,
            )
            .as_deref(),
            Some("Sil Gönder")
        );
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_drag",
                &serde_json::json!({ "startRef": "s1e8", "endRef": "s9e9" }),
                Some(port),
                BOT,
            )
            .as_deref(),
            Some("Sil"),
            "only the provable endpoint names anything"
        );
        assert_eq!(
            mutation_target_element_name(
                "browser-b1",
                "browser_drag",
                &serde_json::json!({ "startRef": "s9e8", "endRef": "s9e7" }),
                Some(port),
                BOT,
            ),
            None
        );
    }

    #[tokio::test]
    async fn mutated_click_records_the_last_interaction_for_later_keys() {
        // The focus fallback has to come from somewhere: a successful
        // mutation records the element it acted on.
        let control = FakeControl::new();
        control.seed(window_observation_from(
            10,
            "s1",
            vec![element(
                "s1:0",
                "Button",
                Some("Gönder"),
                false,
                Some((600, 540, 120, 40)),
            )],
        ));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(11, "s2", ""))),
            ),
        ]);
        let (_, is_error) = run(
            &provider,
            &control,
            "click",
            serde_json::json!({ "x": 650.0, "y": 560.0 }),
        )
        .await;
        assert!(!is_error, "the click itself passes");
        let recorded = control.inner.lock().unwrap().last_interaction.clone();
        assert_eq!(
            recorded,
            Some(LastInteraction {
                element_token: "s1:0".to_string(),
                name: Some("Gönder".to_string()),
            }),
            "the clicked element is remembered for a following Enter"
        );
    }

    #[tokio::test]
    async fn desktop_fresh_read_clears_lock_through_production_adapter() {
        // Kritik #1: take -> hand_back -> get_desktop_state -> mutasyon,
        // üretim adaptörü (SharedComputerControl, FakeControl değil)
        // üzerinden. Desktop okuma bayrağı temizlemezse mutasyonlar
        // kalıcı kilitlenir.
        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        let control = SharedComputerControl::new(lock.clone());
        lock.take(BOT, "r1");
        lock.hand_back(BOT, "r2");
        assert!(
            control.needs_fresh_read(BOT),
            "hand_back arms the fresh-read lock"
        );

        let provider = FakeProvider::new(vec![
            ("get_desktop_state", desktop_payload("ZnJhbWUtYQ==", "d1")),
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
        ]);

        // Okumadan önce mutasyon ret alır, sürücü hiç çağrılmaz.
        let (out, is_error) = run_on(&provider, &control, "click", serde_json::json!({})).await;
        assert!(
            is_error,
            "mutation before a fresh desktop read is refused: {out}"
        );
        assert!(out.contains("read the current state first"), "{out}");
        assert!(
            provider.calls().is_empty(),
            "refused mutation never dispatches"
        );

        // Masaüstü okuması bayrağı temizler ve baseline'ı yazar.
        let (out, is_error) = run_on(
            &provider,
            &control,
            "get_desktop_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_error, "desktop fresh read passes: {out}");
        assert!(
            !control.needs_fresh_read(BOT),
            "desktop read must clear the flag via note_desktop_observation"
        );
        assert!(
            lock.desktop_fingerprint(BOT).is_some_and(
                |fp| Some(fp) == desktop_fingerprint(&desktop_payload("ZnJhbWUtYQ==", "d1"))
            ),
            "desktop baseline recorded"
        );

        // Artık mutasyon geçer (post-state sınıfı ne olursa olsun kapıdan geçti).
        let (out, is_error) = run_on(&provider, &control, "click", serde_json::json!({})).await;
        assert!(
            !is_error,
            "mutation passes after the desktop fresh read: {out}"
        );
        assert!(
            provider
                .calls()
                .iter()
                .any(|name| name.ends_with("__click")),
            "the mutation reached the driver: {:?}",
            provider.calls()
        );
    }

    #[tokio::test]
    async fn imageless_desktop_fresh_read_clears_lock_through_production_adapter() {
        // #1 kenarı: take -> hand_back -> görüntüsüz desktop okuma
        // (fingerprint None, window üçlüsü de yok) -> mutasyon geçer.
        // Üretim adaptörü (SharedComputerControl) üzerinden.
        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        let control = SharedComputerControl::new(lock.clone());
        lock.take(BOT, "r1");
        lock.hand_back(BOT, "r2");
        assert!(
            control.needs_fresh_read(BOT),
            "hand_back arms the fresh-read lock"
        );
        // Önceden yazılmış baseline, parmak izisiz okumayla bozulmamalı.
        lock.note_desktop_fingerprint(BOT, 555);

        let provider = FakeProvider::new(vec![
            // Görüntüsüz + structured'sız başarılı desktop payload:
            // fingerprint None, pid/window/revision da yok.
            ("get_desktop_state", payload("desktop", None)),
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
        ]);

        let (out, is_error) = run_on(&provider, &control, "click", serde_json::json!({})).await;
        assert!(
            is_error,
            "mutation before the imageless read is refused: {out}"
        );
        assert!(
            provider.calls().is_empty(),
            "refused mutation never dispatches"
        );

        let (out, is_error) = run_on(
            &provider,
            &control,
            "get_desktop_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_error, "imageless desktop fresh read passes: {out}");
        assert!(
            !control.needs_fresh_read(BOT),
            "a successful imageless desktop read must clear the flag"
        );
        assert_eq!(
            lock.desktop_fingerprint(BOT),
            Some(555),
            "no fingerprint invented or overwritten by the imageless read"
        );

        let (out, is_error) = run_on(&provider, &control, "click", serde_json::json!({})).await;
        assert!(
            !is_error,
            "mutation passes after the imageless desktop read: {out}"
        );
        assert!(
            provider
                .calls()
                .iter()
                .any(|name| name.ends_with("__click")),
            "the mutation reached the driver: {:?}",
            provider.calls()
        );
    }

    #[test]
    fn fake_control_flag_clearing_mirrors_production_guard() {
        // #4: Fake, üretim guard'ını aynalar — desktop okuma (parmak izi
        // olsun olmasın) veya tam window üçlüsü bayrağı temizler; eksik
        // kayıt temizlemez.
        let control = FakeControl::new();
        control.inner.lock().unwrap().needs_fresh_read = true;

        control.note_observation(
            BOT,
            ObservationRecord {
                pid: Some(42),
                ..ObservationRecord::default()
            },
        );
        assert!(
            control.needs_fresh_read(BOT),
            "incomplete window record must not clear the flag"
        );

        control.note_observation(
            BOT,
            ObservationRecord {
                desktop: true,
                ..ObservationRecord::default()
            },
        );
        assert!(
            !control.needs_fresh_read(BOT),
            "imageless desktop record clears like the production adapter"
        );

        control.inner.lock().unwrap().needs_fresh_read = true;
        control.note_observation(
            BOT,
            ObservationRecord {
                pid: Some(42),
                window_id: Some(1001),
                ui_tree_revision: Some(7),
                ..ObservationRecord::default()
            },
        );
        assert!(
            !control.needs_fresh_read(BOT),
            "full window triple clears like the production guard"
        );
    }

    #[test]
    fn desktop_fingerprint_ignores_snapshot_id_but_tracks_visual_change() {
        // Orta #4: snapshot_id her okumada değişir; görüntü aynıysa
        // parmak izi aynı kalmalı, kararlı alan/görüntü değişirse değişmeli.
        let base = desktop_payload("aW1nLWEtYnl0ZXM=", "snap-1");
        let same_frame = desktop_payload("aW1nLWEtYnl0ZXM=", "snap-2");
        assert_eq!(
            desktop_fingerprint(&base),
            desktop_fingerprint(&same_frame),
            "a snapshot bump alone is not a visible change"
        );

        let changed_frame = desktop_payload("aW1nLWItYnl0ZXM=", "snap-1");
        assert_ne!(
            desktop_fingerprint(&base),
            desktop_fingerprint(&changed_frame),
            "different frame bytes differ"
        );

        let mut moved_cursor = desktop_payload("aW1nLWEtYnl0ZXM=", "snap-1");
        moved_cursor.structured = Some(serde_json::json!({
            "snapshot_id": "snap-1",
            "cursor": { "x": 99, "y": 20 },
        }));
        assert_ne!(
            desktop_fingerprint(&base),
            desktop_fingerprint(&moved_cursor),
            "a stable structured field change still differs"
        );
    }

    #[tokio::test]
    async fn window_read_does_not_pollute_desktop_baseline() {
        // Orta #4 (pencere-karışık senaryo): masaüstü baseline'ı yazıldıktan
        // sonra bir pencere okuması onu bozamaz.
        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        let control = SharedComputerControl::new(lock.clone());
        let provider = FakeProvider::new(vec![
            (
                "get_desktop_state",
                desktop_payload("aW1nLWEtYnl0ZXM=", "d1"),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(5, "w1", ""))),
            ),
        ]);

        let (out, is_error) = run_on(
            &provider,
            &control,
            "get_desktop_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_error, "{out}");
        let baseline = lock.desktop_fingerprint(BOT);
        assert!(baseline.is_some(), "desktop read sets the baseline");

        let (out, is_error) = run_on(
            &provider,
            &control,
            "get_window_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_error, "{out}");
        assert_eq!(
            lock.desktop_fingerprint(BOT),
            baseline,
            "a window read must not overwrite the desktop baseline"
        );
        assert_eq!(
            control.observation(BOT).and_then(|obs| obs.fingerprint),
            baseline,
            "the merged observation still reports the desktop baseline"
        );
    }

    #[test]
    fn adapter_window_observation_never_writes_desktop_fingerprint() {
        // Adaptör koruması: pencere kaydının el ile taşınan fingerprint'i
        // bile desktop baseline'ına yazılamaz; yalnız desktop dalı yazar.
        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        let control = SharedComputerControl::new(lock.clone());

        control.note_observation(
            BOT,
            ObservationRecord {
                fingerprint: Some(111),
                desktop: true,
                ..ObservationRecord::default()
            },
        );
        assert_eq!(lock.desktop_fingerprint(BOT), Some(111));

        control.note_observation(
            BOT,
            ObservationRecord {
                pid: Some(42),
                window_id: Some(1001),
                ui_tree_revision: Some(7),
                snapshot_id: Some("w1".to_string()),
                fingerprint: Some(999),
                desktop: false,
                ..ObservationRecord::default()
            },
        );
        assert_eq!(
            lock.desktop_fingerprint(BOT),
            Some(111),
            "window observation must not move the desktop baseline"
        );
        let lock_observation = lock.observation(BOT).expect("window observation lands");
        assert_eq!(lock_observation.ui_tree_revision, 7);
        assert!(!control.needs_fresh_read(BOT));
    }

    #[tokio::test]
    async fn post_state_confirmed_on_post_tree_readback_without_evidence() {
        // Orta #3: evidence yok; post ağaç yeni snapshot (s2:0) ile yazılan
        // değeri taşır. İndeks+rol eşleşmesi Confirmed vermeli — tam token
        // karşılaştırması bu senaryoda hiç tutmazdı.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "type_text",
                payload("wrote", Some(serde_json::json!({ "effect": "confirmed" }))),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(10, "s2", "hello"))),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hello" }),
        )
        .await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: confirmed (value_readback)"),
            "{out}"
        );
        let actions = control.actions();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].outcome, ControlOutcome::Confirmed);
    }

    #[tokio::test]
    async fn value_readback_at_wrong_index_is_not_confirmed() {
        // Orta #3 karşı senaryo: yazılan değer başka indekste görünürse
        // Confirmed verilmez (revision hareketi ObservedChanged bırakır).
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "type_text",
                payload("wrote", Some(serde_json::json!({ "effect": "confirmed" }))),
            ),
            (
                "get_window_state",
                payload(
                    "tree",
                    Some(serde_json::json!({
                        "pid": 42,
                        "window_id": 1001,
                        "ui_tree_revision": 11,
                        "snapshot_id": "s2",
                        "invalidated_snapshot_ids": [],
                        "elements": [
                            { "element_token": "s2:0", "role": "Edit", "label": "Notes", "value": "other" },
                            { "element_token": "s2:1", "role": "Edit", "label": "Notes", "value": "hello" },
                        ],
                    })),
                ),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hello" }),
        )
        .await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: observed-changed"),
            "wrong-index readback must not confirm: {out}"
        );
        assert!(!out.contains("post-state: confirmed"), "{out}");
    }

    #[tokio::test]
    async fn stale_or_invalidated_snapshot_token_is_refused_before_dispatch() {
        // Küçük #9: yanlış snapshot ve invalidated token ret yolu —
        // eleman listede dursa bile snapshot kontrolü tek başına reddetmeli,
        // sürücü 0 çağrı görmeli.
        // (a) Yanlış snapshot: eleman token'ı listede, snapshot_id güncelden farklı.
        let control = FakeControl::new();
        let mut observation = window_observation(10, "s1", "");
        observation.snapshot_id = Some("s2".to_string());
        control.seed(observation);
        let provider = FakeProvider::new(vec![]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hello" }),
        )
        .await;
        assert!(is_error, "stale snapshot token must be refused: {out}");
        assert!(out.contains("element metadata not found"), "{out}");
        assert!(provider.calls().is_empty(), "driver must see 0 calls");

        // (b) Invalidated: snapshot güncel ama invalidated listesinde.
        let control = FakeControl::new();
        let mut observation = window_observation(10, "s1", "");
        observation.invalidated_snapshot_ids = vec!["s1".to_string()];
        control.seed(observation);
        let provider = FakeProvider::new(vec![]);
        let (out, is_error) = run(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hello" }),
        )
        .await;
        assert!(is_error, "invalidated token must be refused: {out}");
        assert!(out.contains("element metadata not found"), "{out}");
        assert!(provider.calls().is_empty(), "driver must see 0 calls");
    }

    #[tokio::test]
    async fn token_without_snapshot_prefix_matches_current_element_exactly() {
        // Küçük #9 karşı senaryo: ':' taşımayan token snapshot kontrolünü
        // atlar; güncel ağaçtaki birebir eşleşmesi yeterli kapıdır.
        let control = FakeControl::new();
        let mut observation = window_observation(10, "s1", "");
        observation.elements[0].element_token = "plain0".to_string();
        control.seed(observation);
        let provider = FakeProvider::new(vec![
            (
                "set_value",
                payload(
                    "wrote",
                    Some(serde_json::json!({
                        "effect": "confirmed",
                        "evidence": [{ "kind": "value_readback" }],
                    })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(10, "s2", "hello"))),
            ),
        ]);
        let (out, is_error) = run(
            &provider,
            &control,
            "set_value",
            serde_json::json!({ "element_token": "plain0", "value": "hello" }),
        )
        .await;
        assert!(
            !is_error,
            "prefix-less token in the current tree passes: {out}"
        );
        assert!(
            provider
                .calls()
                .iter()
                .any(|name| name.ends_with("__set_value")),
            "the write reached the driver: {:?}",
            provider.calls()
        );
    }

    #[tokio::test]
    async fn park_count_covers_only_the_wait_not_the_driver_call() {
        // Orta #5: guard yalnız select bloğunu kapsar; sürücü çağrısı
        // sırasında parked=0 olmalı.
        let control = Arc::new(FakeControl::new());
        control.take();
        let parked_at_call = Arc::new(Mutex::new(Vec::new()));
        let provider = Arc::new(ParkProbeProvider {
            control: control.clone(),
            parked_at_call: parked_at_call.clone(),
        });
        let exposed = format_mcp_tool_name(SERVER, "get_window_state");
        let task = {
            let control = control.clone();
            let provider = provider.clone();
            tokio::spawn(async move {
                execute_computer_tool_call(
                    provider.as_ref(),
                    control.as_ref(),
                    &CancelToken::default(),
                    BOT,
                    "call_1",
                    SERVER,
                    "get_window_state",
                    &exposed,
                    serde_json::json!({}),
                    ComputerMode::Computer,
                    None,
                    VisualPolicy::default(),
                    Duration::from_secs(5),
                    None,
                )
                .await
            })
        };
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(
            !task.is_finished(),
            "the read stays parked while the user holds"
        );
        assert_eq!(
            control.parked_calls(BOT),
            1,
            "the waiting span counts as parked"
        );

        control.hand_back();
        let ToolCallOutcome {
            text: out,
            is_error,
            ..
        } = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("hand_back wakes the parked read")
            .expect("task panicked");
        assert!(!is_error, "{out}");
        assert_eq!(
            parked_at_call.lock().unwrap().as_slice(),
            [0],
            "the driver call itself is not parked"
        );
        assert_eq!(control.parked_calls(BOT), 0);
    }

    #[tokio::test]
    async fn pre_cancelled_turn_never_runs_mutation_even_when_bot_holds() {
        // Orta #6: bot tutarken cancel önceden set ise Granted yarışı
        // mutasyonu çalıştırmamalı.
        // Kapsam notu: bu test biased select! kolunu izole etmez; erken cancel kontrolünün dönüşünü doğrular.
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![]);
        let cancel = CancelToken::default();
        cancel.cancel();
        let exposed = format_mcp_tool_name(SERVER, "click");
        let ToolCallOutcome {
            text: out,
            is_error,
            ..
        } = tokio::time::timeout(
            Duration::from_secs(2),
            execute_computer_tool_call(
                &provider,
                &control,
                &cancel,
                BOT,
                "call_1",
                SERVER,
                "click",
                &exposed,
                serde_json::json!({ "x": 1, "y": 2 }),
                ComputerMode::Computer,
                None,
                VisualPolicy::default(),
                Duration::from_secs(5),
                None,
            ),
        )
        .await
        .expect("pre-cancelled call returns immediately, never parks or dispatches");
        assert!(is_error, "cancelled turn is an honest error: {out}");
        assert!(
            out.contains("eylem çalıştırılmadı"),
            "not-executed text: {out}"
        );
        assert!(provider.calls().is_empty(), "provider must see 0 calls");
    }

    #[tokio::test]
    async fn desktop_post_read_failure_is_named_post_read_failed() {
        // Küçük #12: masaüstü post-okuma hata dönerse sebep "post-read
        // failed" olmalı; "no prior observation" yanıltıcı olurdu.
        let control = FakeControl::new();
        control.seed(ObservationRecord {
            fingerprint: desktop_fingerprint(&desktop_payload("aW1nLWEtYnl0ZXM=", "d1")),
            desktop: true,
            ..ObservationRecord::default()
        });
        let failed = ToolCallPayload {
            text: "refused: capture failed".to_string(),
            is_error: true,
            images: Vec::new(),
            structured: None,
        };
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            ("get_desktop_state", failed),
        ]);
        let (out, is_error) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_error, "{out}");
        assert!(
            out.contains("post-state: unverified (post-read failed)"),
            "honest post-read failure reason: {out}"
        );
        assert!(!out.contains("no prior observation"), "{out}");
        assert!(!out.contains("no frame fingerprint"), "{out}");
    }

    /// `Visit` sink that records every field of one event as `name=value`.
    struct TimingVisitor(Vec<String>);

    impl tracing::field::Visit for TimingVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0.push(format!("{}={value}", field.name()));
        }
    }

    /// Minimal subscriber capturing one joined string per event, so the
    /// timing line can be asserted without a `tracing-subscriber`
    /// dependency or process-env mutation (same shape as `policy.rs`).
    struct TimingCapture(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for TimingCapture {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = TimingVisitor(Vec::new());
            event.record(&mut visitor);
            if let Ok(mut events) = self.0.lock() {
                events.push(visitor.0.join(" "));
            }
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    /// The one captured event whose text contains `needle`; fails loudly
    /// when the line was never emitted.
    fn captured_event(captured: &[String], needle: &str) -> String {
        captured
            .iter()
            .find(|event| event.contains(needle))
            .cloned()
            .unwrap_or_else(|| panic!("no `{needle}` event in {captured:?}"))
    }

    /// One `key=value` token of a captured event, fail-fast on absence.
    fn field_token<'a>(event: &'a str, key: &str) -> &'a str {
        let prefix = format!("{key}=");
        event
            .split_whitespace()
            .find(|token| token.starts_with(&prefix))
            .unwrap_or_else(|| panic!("no `{prefix}` field in {event:?}"))
    }

    #[tokio::test(flavor = "current_thread")]
    async fn mutation_timing_line_splits_action_and_post_read() {
        // (a) One successful mutation emits exactly the measurement line:
        // `action_ms` is a real (non-zero) span and `post_read_ms` is
        // `Some`, i.e. the read was timed rather than skipped.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(11, "s2", ""))),
            ),
        ])
        .with_call_delay(Duration::from_millis(2));

        let events = Arc::new(Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(TimingCapture(events.clone()));
        let outcome = run_outcome(
            &provider,
            &control,
            "click",
            serde_json::json!({ "x": 1, "y": 2 }),
            VisualPolicy::default(),
        )
        .await;
        drop(guard);

        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            outcome.text.contains("post-state: observed-changed"),
            "revision moved, so the class is observed change: {outcome:?}"
        );
        let captured = events.lock().unwrap().clone();
        let line = captured_event(&captured, "computer action timing");
        let action = field_token(&line, "action_ms");
        let action_ms: u64 = action
            .trim_start_matches("action_ms=")
            .parse()
            .expect("action_ms is an integer");
        assert!(action_ms > 0, "driver round trip must be measured: {line}");
        assert!(
            field_token(&line, "post_read_ms").starts_with("post_read_ms=Some("),
            "the single post-read must be timed, not skipped: {line}"
        );
        assert!(
            field_token(&line, "park_ms").starts_with("park_ms="),
            "park span is always measured (≈0 when the bot holds): {line}"
        );
        assert_eq!(
            field_token(&line, "outcome"),
            "outcome=observed_changed",
            "{line}"
        );
        assert_eq!(
            field_token(&line, "driver_wiring"),
            "driver_wiring=in_process",
            "{line}"
        );
        // Durations and labels only: no screen text or element name rides
        // along in the line.
        assert!(!line.contains("Notes"), "no element text in the line: {line}");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn failed_post_read_still_reports_a_duration_and_unverified() {
        // (b) A post-read that errors is still a *measured* span: the line
        // carries `post_read_ms=Some(..)` plus `outcome=unverified`, and the
        // turn itself survives (`is_error` stays false — §6.3).
        let control = FakeControl::new();
        control.seed(ObservationRecord {
            fingerprint: desktop_fingerprint(&desktop_payload("aW1nLWEtYnl0ZXM=", "d1")),
            desktop: true,
            ..ObservationRecord::default()
        });
        let failed = ToolCallPayload {
            text: "refused: capture failed".to_string(),
            is_error: true,
            images: Vec::new(),
            structured: None,
        };
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            ("get_desktop_state", failed),
        ])
        .with_call_delay(Duration::from_millis(2));

        let events = Arc::new(Mutex::new(Vec::new()));
        let guard = tracing::subscriber::set_default(TimingCapture(events.clone()));
        let outcome = run_outcome(
            &provider,
            &control,
            "click",
            serde_json::json!({ "x": 1, "y": 2 }),
            VisualPolicy::default(),
        )
        .await;
        drop(guard);

        assert!(!outcome.is_error, "a failed post-read never fails the turn: {outcome:?}");
        assert!(
            outcome.text.contains("post-state: unverified (post-read failed)"),
            "{outcome:?}"
        );
        let captured = events.lock().unwrap().clone();
        let line = captured_event(&captured, "computer action timing");
        assert!(
            field_token(&line, "post_read_ms").starts_with("post_read_ms=Some("),
            "a failed read still elapsed a measurable span: {line}"
        );
        assert_eq!(
            field_token(&line, "outcome"),
            "outcome=unverified",
            "{line}"
        );
    }

    #[tokio::test]
    async fn holder_take_after_grant_refuses_before_dispatch() {
        // F3 (SEC-FINAL): `wait_until_free` returns Granted while the bot
        // holds control; the user then takes over before the driver
        // call (simulated by the fake flipping the holder when the gate
        // reads its pre-action observation — a point after the grant
        // and before dispatch). admitted==granted and the fresh-read
        // flag is clear, so only the final holder check can refuse:
        // the mutation must not reach the driver.
        let mut control = FakeControl::new();
        control.inner = Mutex::new(FakeInner {
            take_on_observation: true,
            ..FakeInner::default()
        });
        let provider = FakeProvider::new(vec![(
            "click",
            payload(
                "clicked",
                Some(serde_json::json!({ "effect": "unverifiable" })),
            ),
        )]);

        let (out, is_error) = run(
            &provider,
            &control,
            "click",
            serde_json::json!({ "x": 1, "y": 2 }),
        )
        .await;
        assert!(is_error, "post-grant take must refuse the call: {out}");
        assert!(
            out.contains(USER_TOOK_CONTROL_REFUSAL),
            "F3 refusal must say the user took control: {out}"
        );
        assert!(
            !out.contains("control returned to the bot"),
            "F3 refusal must not use the fresh-read text: {out}"
        );
        assert!(
            provider.calls().is_empty(),
            "the mutation never reaches the driver: {:?}",
            provider.calls()
        );
        assert_eq!(
            control.holder(BOT),
            ComputerHolder::User,
            "sanity: the take really happened before the refusal"
        );
    }

    fn enabled_policy() -> VisualPolicy {
        VisualPolicy {
            enabled: true,
            supports_vision: Some(true),
        }
    }

    #[test]
    fn visual_policy_requires_opt_in_and_confirmed_vision() {
        // Faz D §4.4/O-D5: bot opt-in'i VE Some(true) yetenek şart;
        // None (bilinmiyor) dahil öteki her kombinasyon fail-closed.
        assert!(enabled_policy().allows());
        assert!(!VisualPolicy::default().allows());
        assert!(!VisualPolicy {
            enabled: true,
            supports_vision: None,
        }
        .allows());
        assert!(!VisualPolicy {
            enabled: true,
            supports_vision: Some(false),
        }
        .allows());
        assert!(!VisualPolicy {
            enabled: false,
            supports_vision: Some(true),
        }
        .allows());
    }

    #[test]
    fn resolve_supports_vision_by_family_fail_closed_on_unknown() {
        assert_eq!(
            resolve_supports_vision("claude-sonnet-4-20250514"),
            Some(true)
        );
        assert_eq!(
            resolve_supports_vision("anthropic/claude-opus-4-6"),
            Some(true)
        );
        assert_eq!(
            resolve_supports_vision("claude-3-5-sonnet-20241022"),
            Some(true)
        );
        assert_eq!(resolve_supports_vision("gpt-4o"), Some(true));
        assert_eq!(resolve_supports_vision("gpt-4o-mini"), Some(true));
        assert_eq!(resolve_supports_vision("gpt-5-codex"), Some(true));
        assert_eq!(resolve_supports_vision("chatgpt-4o-latest"), Some(true));
        assert_eq!(resolve_supports_vision("gemini-2.5-pro"), Some(true));
        assert_eq!(resolve_supports_vision("o3-mini"), Some(true));
        assert_eq!(resolve_supports_vision("deepseek-chat"), None);
        assert_eq!(resolve_supports_vision("gpt-3.5-turbo"), None);
        assert_eq!(resolve_supports_vision("totally-unknown"), None);
        assert_eq!(resolve_supports_vision(""), None);
    }

    #[test]
    fn resolve_supports_vision_rejects_unanchored_and_non_vision_ids() {
        // A family name merely occurring inside the leaf proves nothing:
        // paraphrase/proxy ids must stay unknown (fail-closed), or the
        // provider 400s on images it cannot accept.
        assert_eq!(resolve_supports_vision("foo-claude-paraphrase"), None);
        assert_eq!(resolve_supports_vision("prefix-gpt-4o-alias"), None);
        assert_eq!(resolve_supports_vision("xclaude-sonnet-4"), None);
        // The text-only Claude 2 line (and instant) has no vision.
        assert_eq!(resolve_supports_vision("claude-2.1"), None);
        assert_eq!(resolve_supports_vision("claude-instant-1.2"), None);
        assert_eq!(resolve_supports_vision("claude-2-sonnet"), None);
        // Embedding models never inherit vision from a chat prefix.
        assert_eq!(resolve_supports_vision("gpt-4o-embedding"), None);
        assert_eq!(resolve_supports_vision("gemini-embedding-001"), None);
        assert_eq!(resolve_supports_vision("text-embedding-3-small"), None);
        assert_eq!(resolve_supports_vision("my-gpt-5-embedding"), None);
    }

    #[tokio::test]
    async fn read_tool_image_reaches_outcome_when_policy_allows() {
        // Faz D §4.4 satır 1: okuma aracı görseli (politika açıkken)
        // araç çıktısı olarak modele gider; metin olduğu gibi kalır.
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![(
            "get_desktop_state",
            desktop_payload("ZnJhbWUtYQ==", "d1"),
        )]);
        let outcome = run_outcome(
            &provider,
            &control,
            "get_desktop_state",
            serde_json::json!({}),
            enabled_policy(),
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert_eq!(outcome.text, "desktop");
        assert_eq!(outcome.images.len(), 1);
        assert_eq!(outcome.images[0].mime, "image/png");
        assert_eq!(outcome.images[0].data_base64, "ZnJhbWUtYQ==");
    }

    #[tokio::test]
    async fn vision_unknown_model_gets_text_only() {
        // Faz D §4.4 yetenek kapısı: supports_vision=None -> görsel
        // hiç eklenmez, metin yolu birebir korunur.
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![(
            "get_desktop_state",
            desktop_payload("ZnJhbWUtYQ==", "d1"),
        )]);
        let outcome = run_outcome(
            &provider,
            &control,
            "get_desktop_state",
            serde_json::json!({}),
            VisualPolicy {
                enabled: true,
                supports_vision: None,
            },
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert_eq!(outcome.text, "desktop");
        assert!(outcome.images.is_empty(), "no image without vision");
    }

    #[tokio::test]
    async fn read_tool_image_dropped_when_visual_input_disabled() {
        // O-D5 varsayılanı kapalı: bot bayrağı kapalıyken vision'lı
        // model bile görsel almaz.
        let control = FakeControl::new();
        let provider = FakeProvider::new(vec![(
            "get_desktop_state",
            desktop_payload("ZnJhbWUtYQ==", "d1"),
        )]);
        let outcome = run_outcome(
            &provider,
            &control,
            "get_desktop_state",
            serde_json::json!({}),
            VisualPolicy {
                enabled: false,
                supports_vision: Some(true),
            },
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert_eq!(outcome.text, "desktop");
        assert!(outcome.images.is_empty());
    }

    fn window_post_payload(
        image_base64: &str,
        revision: u64,
        snapshot: &str,
        value: &str,
    ) -> ToolCallPayload {
        ToolCallPayload {
            text: "tree".to_string(),
            is_error: false,
            images: vec![ToolImageBlock {
                mime: "image/png".to_string(),
                data_base64: image_base64.to_string(),
            }],
            structured: Some(window_state_structured(revision, snapshot, value)),
        }
    }

    #[tokio::test]
    async fn unverified_post_read_image_reaches_outcome() {
        // Faz D §4.4 satır 3: Unverified post-okuma karesi (1 kare)
        // araç çıktısı olarak eklenir; sınıflandırma aynı payload'dan.
        // The fake honors `include_screenshot`, so this only passes if
        // the window post-read actually requested the frame — with
        // `false` the driver (and the fake) would return no image.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                window_post_payload("aW1nLWZyYW1l", 10, "s2", ""),
            ),
        ]);
        let outcome = run_outcome(
            &provider,
            &control,
            "click",
            serde_json::json!({}),
            enabled_policy(),
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            outcome.text.contains("post-state: unverified"),
            "{outcome:?}"
        );
        assert_eq!(
            provider.screenshot_flag_for("get_window_state"),
            Some(true),
            "window post-read must request the frame when policy allows"
        );
        assert_eq!(outcome.images.len(), 1);
        assert_eq!(outcome.images[0].data_base64, "aW1nLWZyYW1l");
    }

    #[tokio::test]
    async fn unverified_post_read_has_no_frame_when_visual_policy_disabled() {
        // Policy kapalıyken pencere post-read'i kare istemez
        // (`include_screenshot:false`); dürüst sahte/sürücü görselsiz
        // döner ve Unverified bile piksel taşımaz — metin yolu aynen.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                window_post_payload("aW1nLWZyYW1l", 10, "s2", ""),
            ),
        ]);
        let outcome = run_outcome(
            &provider,
            &control,
            "click",
            serde_json::json!({}),
            VisualPolicy {
                enabled: false,
                supports_vision: Some(true),
            },
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            outcome.text.contains("post-state: unverified"),
            "{outcome:?}"
        );
        assert_eq!(
            provider.screenshot_flag_for("get_window_state"),
            Some(false),
            "window post-read must not request a frame when policy is off"
        );
        assert!(
            outcome.images.is_empty(),
            "no frame arrives when the post-read did not ask for one"
        );
    }

    #[tokio::test]
    async fn confirmed_mutation_drops_post_read_image() {
        // Faz D §4.4 satır 2: Confirmed sonrası piksel taşınmaz,
        // metin satırı yeterlidir.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "type_text",
                payload(
                    "wrote",
                    Some(serde_json::json!({
                        "effect": "confirmed",
                        "evidence": [{ "kind": "value_readback" }],
                    })),
                ),
            ),
            (
                "get_window_state",
                window_post_payload("aW1nLWZyYW1l", 10, "s2", "hello"),
            ),
        ]);
        let outcome = run_outcome(
            &provider,
            &control,
            "type_text",
            serde_json::json!({ "element_token": "s1:0", "text": "hello" }),
            enabled_policy(),
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            outcome.text.contains("post-state: confirmed"),
            "{outcome:?}"
        );
        assert_eq!(
            provider.screenshot_flag_for("get_window_state"),
            Some(true),
            "policy açıkken kare çekildi; düşürme iletimde olur"
        );
        assert!(outcome.images.is_empty(), "confirmed carries no frame");
    }

    #[tokio::test]
    async fn observed_changed_drops_post_read_image() {
        // Faz D §4.4 satır 2 (ObservedChanged varyantı): pencere
        // post-read'i kare çeker ama revision hareketi ObservedChanged
        // bırakırsa piksel modele gitmez; metin satırı yeterlidir.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                window_post_payload("aW1nLWZyYW1l", 11, "s2", ""),
            ),
        ]);
        let outcome = run_outcome(
            &provider,
            &control,
            "click",
            serde_json::json!({}),
            enabled_policy(),
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            outcome.text.contains("post-state: observed-changed"),
            "{outcome:?}"
        );
        assert_eq!(
            provider.screenshot_flag_for("get_window_state"),
            Some(true),
            "policy açıkken kare çekildi; düşürme iletimde olur"
        );
        assert!(
            outcome.images.is_empty(),
            "observed-changed carries no frame"
        );
    }

    #[tokio::test]
    async fn oversized_post_read_image_is_dropped_with_note() {
        // 1 MiB base64 tavanı aşılırsa blok düşürülür, metne dürüst
        // not eklenir; sınıflandırma ve metin yolu bozulmaz.
        let control = FakeControl::new();
        control.seed(window_observation(10, "s1", ""));
        let oversized = "A".repeat(1024 * 1024 + 1);
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                window_post_payload(&oversized, 10, "s2", ""),
            ),
        ]);
        let outcome = run_outcome(
            &provider,
            &control,
            "click",
            serde_json::json!({}),
            enabled_policy(),
        )
        .await;
        assert!(!outcome.is_error, "{outcome:?}");
        assert!(
            outcome.text.contains("post-state: unverified"),
            "{outcome:?}"
        );
        assert!(outcome.images.is_empty(), "oversized frame dropped");
        assert!(
            outcome.text.contains("[screenshot omitted"),
            "honest drop note: {outcome:?}"
        );
    }

    #[tokio::test]
    async fn desktop_read_after_window_read_does_not_mix_stale_window_ids() {
        let lock = Arc::new(kumo_security::computer_control::ComputerControl::new());
        let control = SharedComputerControl::new(lock.clone());
        let provider = FakeProvider::new(vec![
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(5, "w1", ""))),
            ),
            (
                "get_desktop_state",
                desktop_payload("aW1nLWEtYnl0ZXM=", "d1"),
            ),
        ]);

        let (_, is_err) = run_on(
            &provider,
            &control,
            "get_window_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_err);
        let obs1 = control.observation(BOT).expect("window observation");
        assert!(!obs1.desktop);
        assert_eq!(obs1.pid, Some(42));
        assert_eq!(obs1.window_id, Some(1001));

        let (_, is_err) = run_on(
            &provider,
            &control,
            "get_desktop_state",
            serde_json::json!({}),
        )
        .await;
        assert!(!is_err);
        let obs2 = control.observation(BOT).expect("desktop observation");
        assert!(obs2.desktop);
        assert_eq!(
            obs2.pid, None,
            "stale window pid must not leak into desktop"
        );
        assert_eq!(obs2.window_id, None);
        assert_eq!(obs2.ui_tree_revision, None);
        assert_eq!(obs2.snapshot_id.as_deref(), Some("d1"));
    }

    #[tokio::test]
    async fn takeover_mid_call_aborts_waiting_and_skips_post_read() {
        struct SlowClickProvider {
            calls: Arc<Mutex<Vec<String>>>,
        }
        #[async_trait::async_trait]
        impl ExternalToolProvider for SlowClickProvider {
            async fn list_tools(&self) -> Vec<ChatToolDef> {
                Vec::new()
            }
            async fn call_tool(&self, _name: &str, _args: Value) -> anyhow::Result<String> {
                Ok("ok".into())
            }
            async fn call_tool_payload(
                &self,
                name: &str,
                _args: Value,
            ) -> anyhow::Result<ToolCallPayload> {
                self.calls.lock().unwrap().push(name.to_string());
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(payload("ok", None))
            }
        }

        let control = Arc::new(FakeControl::new());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let provider = Arc::new(SlowClickProvider {
            calls: calls.clone(),
        });
        let exposed = format_mcp_tool_name(SERVER, "click");
        let task = {
            let control = control.clone();
            let provider = provider.clone();
            tokio::spawn(async move {
                execute_computer_tool_call(
                    provider.as_ref(),
                    control.as_ref(),
                    &CancelToken::default(),
                    BOT,
                    "call_1",
                    SERVER,
                    "click",
                    &exposed,
                    serde_json::json!({ "x": 10, "y": 20 }),
                    ComputerMode::Computer,
                    None,
                    VisualPolicy::default(),
                    Duration::from_secs(30),
                    None,
                )
                .await
            })
        };

        tokio::time::sleep(Duration::from_millis(50)).await;
        control.take();

        let outcome = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("mid-call takeover must wake and abort without waiting 30s")
            .expect("task ok");
        assert!(outcome.is_error);
        assert!(outcome.text.contains(USER_TOOK_CONTROL_REFUSAL));
        assert_eq!(
            calls.lock().unwrap().len(),
            1,
            "post-read must not run after takeover"
        );
    }

    #[tokio::test]
    async fn launch_app_post_read_uses_new_window_and_preserves_content_only_for_same_window() {
        let control = FakeControl::new();
        control.seed(ObservationRecord {
            pid: Some(42),
            window_id: Some(1001),
            ui_tree_revision: Some(5),
            content_only: true,
            ..ObservationRecord::default()
        });
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "launch_app",
                payload(
                    "launched",
                    Some(serde_json::json!({ "pid": 99, "window_id": 2002 })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(8, "s2", ""))),
            ),
        ]);

        let (_, is_err) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_err);
        let (_, click_post_args) = provider
            .call_args
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(n, _)| n.ends_with("__get_window_state"))
            .cloned()
            .expect("post get_window_state");
        assert_eq!(click_post_args["pid"], 42);
        assert_eq!(click_post_args["content_only"], true);

        let (_, is_err) = run(
            &provider,
            &control,
            "launch_app",
            serde_json::json!({ "app": "notepad.exe" }),
        )
        .await;
        assert!(!is_err);
        let (_, launch_post_args) = provider
            .call_args
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(n, _)| n.ends_with("__get_window_state"))
            .cloned()
            .expect("launch post get_window_state");
        assert_eq!(launch_post_args["pid"], 99);
        assert_eq!(launch_post_args["window_id"], 2002);
        assert!(launch_post_args.get("content_only").is_none());
    }

    #[tokio::test]
    async fn mutation_post_read_preserves_compact_projection() {
        let control = FakeControl::new();
        control.seed(ObservationRecord {
            pid: Some(42),
            window_id: Some(1001),
            ui_tree_revision: Some(5),
            compact: true,
            ..ObservationRecord::default()
        });
        let provider = FakeProvider::new(vec![
            (
                "click",
                payload(
                    "clicked",
                    Some(serde_json::json!({ "effect": "unverifiable" })),
                ),
            ),
            (
                "get_window_state",
                payload("tree", Some(window_state_structured(8, "s2", ""))),
            ),
        ]);

        let (_, is_err) = run(&provider, &control, "click", serde_json::json!({})).await;
        assert!(!is_err);
        let (_, post_args) = provider
            .call_args
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(n, _)| n.ends_with("__get_window_state"))
            .cloned()
            .expect("post get_window_state");
        assert_eq!(post_args["compact"], true);
        assert!(
            control.observation(BOT).is_some_and(|obs| obs.compact),
            "post-observation keeps the compact projection flag"
        );
    }

    #[test]
    fn vm_mode_refuses_host_desktop_preflight_fail_closed() {
        let denial = computer_driver_preflight_denial(ComputerMode::Vm, "click", true)
            .expect("ComputerMode::Vm must fail closed");
        assert!(
            denial.contains("VM supervisor is not provisioned yet"),
            "unexpected denial: {denial}"
        );
        assert!(
            computer_driver_preflight_denial(ComputerMode::Computer, "click", true).is_none()
        );
    }
}
