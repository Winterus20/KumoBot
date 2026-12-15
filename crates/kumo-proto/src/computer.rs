//! Computer-use session contract types (Phase C, slice C2; Phase D slice
//! D4 adds the additive `VmSessionInfo` snapshot, contract O-D6).
//!
//! Runtime-only surface: session state, driver status, frame metadata and
//! the takeover/target/stop request-response pairs. No frames or secrets
//! travel in these DTOs — frame bytes come from the dedicated frame
//! endpoint. Every field defaults individually, so payloads written before
//! a field existed still deserialize (frozen-contract additive rule).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::bot::{ComputerMode, VmPlacement};

/// Computer session state. The variant set mirrors the Rune label
/// dictionary one-to-one (11 variants) so the UI never grows a second enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerSessionState {
    /// Session not started (mode off, or daemon never started).
    #[default]
    Off,
    /// `POST .../start` accepted a driver and is bringing the session up.
    Starting,
    /// Session is up; no turn is actively driving.
    Ready,
    /// A bot turn is actively driving the computer surface.
    BotDriving,
    /// The user holds control (takeover active).
    UserDriving,
    /// The user holds control and at least one bot call is parked.
    BotWaiting,
    /// The surface is blocked on a login the user must complete.
    LoginPending,
    /// A computer action is waiting on an approval decision.
    ApprovalPending,
    /// Session was explicitly stopped (restartable via `start`).
    Stopped,
    /// The driver stopped answering (written by the server on GET).
    Disconnected,
    /// No usable driver binary/daemon (see `driver.reason`).
    NoDriver,
}

/// Who currently holds computer control. Exactly one holder at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerControlHolder {
    #[default]
    Bot,
    User,
}

/// Why the driver is unavailable. `UnsupportedVersion` (binary outside the
/// accepted range) and `Incompatible` (binary fine, daemon contract
/// mismatch) are distinct: the second can happen with a correct binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerDriverUnavailableReason {
    MissingBinary,
    UnsupportedVersion,
    UnsupportedPlatform,
    Incompatible,
    SpawnFailed,
    HandshakeFailed,
    NotStarted,
}

/// How the driver binary was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerDriverSource {
    /// `KUMO_COMPUTER_DRIVER_BIN` override (operator-specified).
    Env,
    /// Pinned install under `<home>/tools/cua-driver`.
    Pinned,
    /// Found on `PATH` (identity unverified).
    Path,
}

/// Resolved driver status shown to the user (never a fake "ready").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerDriverStatus {
    #[serde(default)]
    pub available: bool,
    /// `None` when no binary was found at all.
    #[serde(default)]
    pub source: Option<ComputerDriverSource>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub binary_path: Option<String>,
    /// `false` for PATH-resolved binaries (no runtime signature check).
    #[serde(default)]
    pub identity_verified: bool,
    #[serde(default)]
    pub reason: Option<ComputerDriverUnavailableReason>,
    /// Single honest detail line for the UI.
    #[serde(default)]
    pub detail: Option<String>,
}

/// Which surface a frame was captured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerFrameSource {
    #[default]
    Window,
    Desktop,
}

/// Metadata for the most recent captured frame. Bytes travel separately
/// (`GET .../computer/frame`); `seq` is the source of the
/// `X-Kumo-Frame-Seq` header, `age_ms` is computed by the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerFrameInfo {
    #[serde(default)]
    pub source: ComputerFrameSource,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub fingerprint: u64,
    #[serde(default)]
    pub seq: u64,
    /// RFC3339 capture instant.
    #[serde(default)]
    pub captured_at: String,
    #[serde(default)]
    pub age_ms: u64,
}

/// Post-state classification of the last mutating driver action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerControlOutcome {
    Confirmed,
    ObservedChanged,
    /// The safe default: nothing was proven to have happened.
    #[default]
    Unverified,
}

/// Application kind of a bound target, from the driver's own `list_apps`
/// output (`kind` field). `Uwp` targets are fail-closed for mutation
/// (unmeasured AppContainer class).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerAppKind {
    Desktop,
    Uwp,
    #[default]
    Unknown,
}

/// One bound (or candidate) window target.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerTargetInfo {
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub window_id: i64,
    #[serde(default)]
    pub app_name: Option<String>,
    #[serde(default)]
    pub app_kind: ComputerAppKind,
    /// RFC3339 bind instant; re-bound when the window changes.
    #[serde(default)]
    pub bound_at: String,
}

/// The most recent mutating driver action and its classification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerLastAction {
    /// Model tool call id.
    #[serde(default)]
    pub action_id: String,
    /// Raw driver tool name (`click`, `type_text`, ...).
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub outcome: ComputerControlOutcome,
    /// Driver-reported `delivery.mode` (`background` | `foreground`).
    #[serde(default)]
    pub delivery: Option<String>,
    /// RFC3339 instant.
    #[serde(default)]
    pub at: String,
    /// One-line classification reason as shown to the model.
    #[serde(default)]
    pub detail: Option<String>,
}

/// Power state of a bot's VM, as shown in the session DTO. The vocabulary
/// mirrors the `kumo-computer` supervisor surface (Faz D kontratı §2.1) —
/// one enum, defined on the wire so the DTO never grows a second one.
/// `Stopped` is the neutral default: a VM that never started must not be
/// shown as running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum VmPower {
    Provisioning,
    Running,
    Saved,
    #[default]
    Stopped,
    Failed,
}

/// VM snapshot inside [`ComputerSessionDto`] (additive, O-D6): a `None` on
/// the DTO means the bot is not in VM mode — the server never invents a VM
/// identity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct VmSessionInfo {
    #[serde(default)]
    pub vm_id: String,
    #[serde(default)]
    pub power: VmPower,
    /// Reuses the existing placement enum unchanged (Faz D §5.1).
    #[serde(default)]
    pub placement: VmPlacement,
    /// Single honest detail line (e.g. why provisioning was refused).
    #[serde(default)]
    pub detail: Option<String>,
}

/// Full computer session snapshot for one bot. Carries no frame bytes and
/// no secrets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerSessionDto {
    #[serde(default)]
    pub bot_id: String,
    /// `computer-<8>` clone id for this bot.
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub state: ComputerSessionState,
    /// RFC3339 instant the current state was entered.
    #[serde(default)]
    pub state_since: String,
    /// The bot's configured computer mode (visibility only).
    #[serde(default)]
    pub mode: ComputerMode,
    #[serde(default)]
    pub driver: ComputerDriverStatus,
    /// Currently bound window, if any.
    #[serde(default)]
    pub target: Option<ComputerTargetInfo>,
    /// Candidate windows (at most 5). Empty in the standard tier, where
    /// discovery belongs to the driver.
    #[serde(default)]
    pub targets: Vec<ComputerTargetInfo>,
    /// Who holds control, when a control lock is wired. `None` means no
    /// control is wired (unwired) — no holder is proven, so the DTO must
    /// stay neutral instead of claiming `Bot` (SEC-F4). Payloads written
    /// before this field was optional still parse: a present `holder`
    /// (`"bot"`/`"user"`) deserializes to `Some(...)`, an absent or
    /// `null` one to `None`.
    #[serde(default)]
    pub holder: Option<ComputerControlHolder>,
    /// RFC3339 instant the current holder took control.
    #[serde(default)]
    pub holder_since: Option<String>,
    /// Parked bot calls while the user holds control (`> 0` explains
    /// `BotWaiting`).
    #[serde(default)]
    pub parked_calls: u32,
    /// Control was handed back and the first fresh read is still pending.
    #[serde(default)]
    pub needs_fresh_read: bool,
    /// Reserved (frozen contract): no producer in this slice — the
    /// server always sends `None` rather than inventing a turn id.
    #[serde(default)]
    pub paused_turn_id: Option<String>,
    /// Most recent frame metadata; `None` means the UI draws no frame.
    #[serde(default)]
    pub frame: Option<ComputerFrameInfo>,
    /// Milliseconds since the last successful driver call; `None` when no
    /// call has succeeded yet (never fabricated).
    #[serde(default)]
    pub liveness_age_ms: Option<u64>,
    #[serde(default)]
    pub last_action: Option<ComputerLastAction>,
    /// Driver session label, when the driver reported one. Reserved
    /// (frozen contract): the driver reports no label in this slice, so
    /// the server always sends the empty default.
    #[serde(default)]
    pub session_label: String,
    /// VM snapshot; `None` outside VM mode. No producer in this slice —
    /// the server sends `None` rather than fabricating a VM (D4 stub).
    #[serde(default)]
    pub vm: Option<VmSessionInfo>,
}

/// Takeover toggle action (`Devral` / `Ajana geri ver`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ComputerTakeoverAction {
    Take,
    HandBack,
}

/// `POST /api/bots/{id}/computer/takeover` request. `request_id` is
/// client-generated and is the replay key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerTakeoverRequest {
    pub action: ComputerTakeoverAction,
    #[serde(default)]
    pub request_id: String,
}

/// Takeover response: whether anything changed, whether this was a replay
/// of an already-seen `request_id`, and the resulting session snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerTakeoverResponse {
    #[serde(default)]
    pub applied: bool,
    #[serde(default)]
    pub replayed: bool,
    #[serde(default)]
    pub session: ComputerSessionDto,
}

/// `POST /api/bots/{id}/computer/stop` request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerStopRequest {
    #[serde(default)]
    pub reason: Option<String>,
}

/// `POST /api/bots/{id}/computer/target` request: bind this window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerTargetRequest {
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub window_id: i64,
}

/// Stop response: whether anything stopped, whether a running bot turn was
/// cancelled, and the resulting session snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerStopResponse {
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub cancelled_turn: bool,
    #[serde(default)]
    pub session: ComputerSessionDto,
}

/// Bound candidate lists are capped so a misbehaving discovery source can
/// never flood the DTO.
pub const COMPUTER_TARGETS_MAX: usize = 5;

/// Keep at most [`COMPUTER_TARGETS_MAX`] candidates, order preserved.
pub fn bound_computer_targets(targets: Vec<ComputerTargetInfo>) -> Vec<ComputerTargetInfo> {
    let mut targets = targets;
    targets.truncate(COMPUTER_TARGETS_MAX);
    targets
}

/// One row of the computer privacy sheet: a destination screen content may
/// reach, and whether the user left it switched on.
///
/// Rows are pure data: the server builds them, the UI renders them verbatim,
/// so the sheet and the collapsed header line
/// ([`ComputerEgressSummary::summary_line`]) can never disagree about what
/// actually leaves the machine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerEgressRow {
    /// Row label as the sheet shows it (`Ekran`, `Ekran görseli`, ...).
    #[serde(default)]
    pub name: String,
    /// Destination this row stands for (a host, a local sink). Empty means the
    /// row exists but names no destination yet.
    #[serde(default)]
    pub target: String,
    /// `false` means the destination is off: nothing leaves through it.
    #[serde(default)]
    pub enabled: bool,
}

/// Single source of the computer privacy sheet (`GET .../computer/egress`).
///
/// Carries no frame bytes, no secret and no timestamp: the same summary always
/// renders the same line, so the UI can prove what it shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ComputerEgressSummary {
    /// Every egress destination, in the order the sheet shows them.
    #[serde(default)]
    pub rows: Vec<ComputerEgressRow>,
    /// Host the configured provider endpoint talks to; empty when no provider
    /// endpoint is configured.
    #[serde(default)]
    pub provider_host: String,
    /// Host the decision layer talks to; empty when the decision layer is off.
    #[serde(default)]
    pub decision_host: String,
}

impl ComputerEgressSummary {
    /// How many rows are actually live: `enabled` *and* naming a non-blank
    /// target. A switched-on row with no target sends nothing anywhere.
    pub fn enabled_target_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.enabled && !row.target.trim().is_empty())
            .count()
    }

    /// One deterministic Turkish line for the collapsed header
    /// (`Ekran → 1 hedef · sağlayıcı → api.x · karar → yok`).
    ///
    /// No clock, no network, no randomness: the same summary always yields the
    /// same line, and an unwired destination reads `yok` instead of a blank.
    pub fn summary_line(&self) -> String {
        format!(
            "Ekran → {} hedef · sağlayıcı → {} · karar → {}",
            self.enabled_target_count(),
            destination_or_none(&self.provider_host),
            destination_or_none(&self.decision_host),
        )
    }
}

/// `host` trimmed, or `yok` when it names nothing.
fn destination_or_none(host: &str) -> &str {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        "yok"
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proto_computer_session_defaults_parse_without_new_fields() {
        // Empty object: every field defaults (additive contract).
        let dto: ComputerSessionDto = serde_json::from_str("{}").unwrap();
        assert_eq!(dto.state, ComputerSessionState::Off);
        // No holder field at all: unwired/neutral, never a fabricated Bot.
        assert_eq!(dto.holder, None);
        assert_eq!(dto.mode, ComputerMode::Off);
        assert!(!dto.driver.available);
        assert!(dto.target.is_none());
        assert!(dto.targets.is_empty());
        assert!(dto.frame.is_none());
        assert!(dto.liveness_age_ms.is_none());
        // Additive VM field: absent means "not VM mode", never a fake VM.
        assert!(dto.vm.is_none());
        let null_vm: ComputerSessionDto = serde_json::from_str(r#"{"vm":null}"#).unwrap();
        assert!(null_vm.vm.is_none());

        // Pre-field payload: only the identity fields present.
        let dto: ComputerSessionDto =
            serde_json::from_str(r#"{"bot_id":"bot_1","server_id":"computer-12345678"}"#).unwrap();
        assert_eq!(dto.bot_id, "bot_1");
        assert_eq!(dto.server_id, "computer-12345678");
        assert_eq!(dto.state, ComputerSessionState::Off);

        // Nested defaults ride along.
        let driver: ComputerDriverStatus = serde_json::from_str("{}").unwrap();
        assert!(!driver.available);
        assert!(!driver.identity_verified);
        let target: ComputerTargetInfo = serde_json::from_str("{}").unwrap();
        assert_eq!(target.app_kind, ComputerAppKind::Unknown);
        let frame: ComputerFrameInfo = serde_json::from_str("{}").unwrap();
        assert_eq!(frame.source, ComputerFrameSource::Window);
        assert_eq!(frame.seq, 0);
    }

    #[test]
    fn holder_option_backward_compat() {
        // Pre-Option payloads carried a plain `holder` string: both
        // values still parse, as `Some(...)`.
        let bot: ComputerSessionDto = serde_json::from_str(r#"{"holder":"bot"}"#).unwrap();
        assert_eq!(bot.holder, Some(ComputerControlHolder::Bot));
        let user: ComputerSessionDto = serde_json::from_str(r#"{"holder":"user"}"#).unwrap();
        assert_eq!(user.holder, Some(ComputerControlHolder::User));
        // Absent or explicit-null holder (unwired) reads neutral `None`.
        let absent: ComputerSessionDto = serde_json::from_str("{}").unwrap();
        assert_eq!(absent.holder, None);
        let null: ComputerSessionDto = serde_json::from_str(r#"{"holder":null}"#).unwrap();
        assert_eq!(null.holder, None);
        // Serializing `None` emits an explicit null (not a dropped field
        // shape consumers could mistake), and it round-trips back.
        let json = serde_json::to_string(&absent).unwrap();
        assert!(json.contains(r#""holder":null"#), "{json}");
        let back: ComputerSessionDto = serde_json::from_str(&json).unwrap();
        assert_eq!(back.holder, None);
    }

    #[test]
    fn session_state_variants_match_rune_labels() {
        // The 11 wire names must stay identical to the Rune label
        // dictionary (computer_labels.rs); the UI maps these names only.
        let expected = [
            "off",
            "starting",
            "ready",
            "bot_driving",
            "user_driving",
            "bot_waiting",
            "login_pending",
            "approval_pending",
            "stopped",
            "disconnected",
            "no_driver",
        ];
        let variants = [
            ComputerSessionState::Off,
            ComputerSessionState::Starting,
            ComputerSessionState::Ready,
            ComputerSessionState::BotDriving,
            ComputerSessionState::UserDriving,
            ComputerSessionState::BotWaiting,
            ComputerSessionState::LoginPending,
            ComputerSessionState::ApprovalPending,
            ComputerSessionState::Stopped,
            ComputerSessionState::Disconnected,
            ComputerSessionState::NoDriver,
        ];
        assert_eq!(variants.len(), 11);
        for (variant, name) in variants.iter().zip(expected) {
            let wire = serde_json::to_value(variant).unwrap();
            assert_eq!(wire.as_str().unwrap(), name);
            let back: ComputerSessionState = serde_json::from_value(wire).unwrap();
            assert_eq!(&back, variant);
        }
        assert_eq!(ComputerSessionState::default(), ComputerSessionState::Off);
        assert_eq!(ComputerControlHolder::default(), ComputerControlHolder::Bot);
        assert_eq!(ComputerAppKind::default(), ComputerAppKind::Unknown);
        assert_eq!(ComputerFrameSource::default(), ComputerFrameSource::Window);
    }

    #[test]
    fn computer_dto_roundtrips() {
        let dto = ComputerSessionDto {
            bot_id: "bot_1".into(),
            server_id: "computer-12345678".into(),
            state: ComputerSessionState::BotWaiting,
            state_since: "2026-12-12T00:00:00Z".into(),
            mode: ComputerMode::Computer,
            driver: ComputerDriverStatus {
                available: true,
                source: Some(ComputerDriverSource::Pinned),
                version: Some("0.73.7".into()),
                binary_path: Some("C:/tools/cua-driver.exe".into()),
                identity_verified: true,
                reason: None,
                detail: None,
            },
            target: Some(ComputerTargetInfo {
                pid: 42,
                window_id: 7,
                app_name: Some("Notepad".into()),
                app_kind: ComputerAppKind::Desktop,
                bound_at: "2026-12-12T00:00:00Z".into(),
            }),
            targets: Vec::new(),
            holder: Some(ComputerControlHolder::User),
            holder_since: Some("2026-12-12T00:00:00Z".into()),
            parked_calls: 1,
            needs_fresh_read: false,
            paused_turn_id: None,
            frame: Some(ComputerFrameInfo {
                source: ComputerFrameSource::Window,
                width: 800,
                height: 600,
                mime: "image/jpeg".into(),
                bytes: 12345,
                fingerprint: 99,
                seq: 3,
                captured_at: "2026-12-12T00:00:00Z".into(),
                age_ms: 120,
            }),
            liveness_age_ms: Some(120),
            last_action: Some(ComputerLastAction {
                action_id: "call_1".into(),
                tool: "click".into(),
                outcome: ComputerControlOutcome::ObservedChanged,
                delivery: Some("background".into()),
                at: "2026-12-12T00:00:00Z".into(),
                detail: None,
            }),
            session_label: "kumo".into(),
            vm: Some(VmSessionInfo {
                vm_id: "kumo-vm-12345678".into(),
                power: VmPower::Saved,
                placement: VmPlacement::Local,
                detail: Some("saved state".into()),
            }),
        };
        let json = serde_json::to_string(&dto).unwrap();
        let back: ComputerSessionDto = serde_json::from_str(&json).unwrap();
        assert_eq!(dto, back);
    }

    #[test]
    fn egress_summary_is_the_single_privacy_sheet_source() {
        // Defaults: nothing wired, and the line is still readable (never a
        // blank, never a fabricated destination).
        let empty = ComputerEgressSummary::default();
        assert_eq!(
            empty.summary_line(),
            "Ekran → 0 hedef · sağlayıcı → yok · karar → yok"
        );
        // Absent fields default individually (additive contract).
        let parsed: ComputerEgressSummary = serde_json::from_str("{}").unwrap();
        assert!(parsed.rows.is_empty());
        assert_eq!(parsed, empty);

        // Only switched-on rows that name a destination count as a live target:
        // a row without a target sends nothing anywhere.
        let summary = ComputerEgressSummary {
            rows: vec![
                ComputerEgressRow {
                    name: "Ekran".into(),
                    target: "api.example".into(),
                    enabled: true,
                },
                ComputerEgressRow {
                    name: "Ekran görseli".into(),
                    target: String::new(),
                    enabled: true,
                },
                ComputerEgressRow {
                    name: "Ses".into(),
                    target: "disabled.example".into(),
                    enabled: false,
                },
            ],
            provider_host: "api.example".into(),
            decision_host: "  ".into(),
        };
        assert_eq!(summary.enabled_target_count(), 1);
        assert_eq!(
            summary.summary_line(),
            "Ekran → 1 hedef · sağlayıcı → api.example · karar → yok"
        );
        // Deterministic: same summary, same line, byte for byte.
        assert_eq!(summary.summary_line(), summary.summary_line());

        // A wired decision host is named, trimmed, and never dropped.
        let decision = ComputerEgressSummary {
            provider_host: String::new(),
            decision_host: "decisions.example\n".into(),
            ..summary
        };
        assert_eq!(
            decision.summary_line(),
            "Ekran → 1 hedef · sağlayıcı → yok · karar → decisions.example"
        );

        // Wire shape: snake_case struct fields, rows as a plain array, and the
        // whole summary round-trips (the UI reads it verbatim).
        let json = serde_json::to_string(&decision).unwrap();
        assert!(json.contains(r#""provider_host":"""#), "{json}");
        assert!(json.contains(r#""decision_host":""#), "{json}");
        let back: ComputerEgressSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(decision, back);
        // A pre-field row parses with every field defaulted.
        let row: ComputerEgressRow = serde_json::from_str(r#"{"name":"Ekran"}"#).unwrap();
        assert_eq!(row.name, "Ekran");
        assert!(row.target.is_empty());
        assert!(!row.enabled);
    }

    #[test]
    fn targets_list_is_bounded() {
        let many: Vec<ComputerTargetInfo> = (0..9)
            .map(|i| ComputerTargetInfo {
                pid: i,
                window_id: i64::from(i),
                ..Default::default()
            })
            .collect();
        let bounded = bound_computer_targets(many);
        assert_eq!(bounded.len(), COMPUTER_TARGETS_MAX);
        assert_eq!(bounded[0].pid, 0);
    }

    #[test]
    fn takeover_request_wire_shape() {
        let req = ComputerTakeoverRequest {
            action: ComputerTakeoverAction::HandBack,
            request_id: "r1".into(),
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains(r#""action":"hand_back""#), "{json}");
        let back: ComputerTakeoverRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(req, back);
        // Missing request_id defaults to empty (handler rejects it as 400);
        // the action itself is required.
        let bare: ComputerTakeoverRequest = serde_json::from_str(r#"{"action":"take"}"#).unwrap();
        assert!(bare.request_id.is_empty());
        assert!(serde_json::from_str::<ComputerTakeoverRequest>(r#"{"request_id":"r2"}"#).is_err());
    }

    #[test]
    fn vm_power_wire_names_and_default() {
        let expected = ["provisioning", "running", "saved", "stopped", "failed"];
        let variants = [
            VmPower::Provisioning,
            VmPower::Running,
            VmPower::Saved,
            VmPower::Stopped,
            VmPower::Failed,
        ];
        assert_eq!(variants.len(), 5);
        for (variant, name) in variants.iter().zip(expected) {
            let wire = serde_json::to_value(variant).unwrap();
            assert_eq!(wire.as_str().unwrap(), name);
            let back: VmPower = serde_json::from_value(wire).unwrap();
            assert_eq!(&back, variant);
        }
        // Neutral default: never shown as running before anything ran.
        assert_eq!(VmPower::default(), VmPower::Stopped);
    }

    #[test]
    fn vm_session_info_defaults_and_roundtrips() {
        // Absent fields default individually (additive contract).
        let info: VmSessionInfo = serde_json::from_str("{}").unwrap();
        assert!(info.vm_id.is_empty());
        assert_eq!(info.power, VmPower::Stopped);
        assert_eq!(info.placement, VmPlacement::Local);
        assert!(info.detail.is_none());

        let full = VmSessionInfo {
            vm_id: "kumo-vm-12345678".into(),
            power: VmPower::Running,
            placement: VmPlacement::Vps,
            detail: None,
        };
        let json = serde_json::to_string(&full).unwrap();
        assert!(json.contains(r#""placement":"vps""#), "{json}");
        assert!(json.contains(r#""power":"running""#), "{json}");
        let back: VmSessionInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(full, back);

        // Nested in the DTO: a pre-VM payload stays VM-less.
        let dto: ComputerSessionDto = serde_json::from_str(r#"{"bot_id":"bot_1"}"#).unwrap();
        assert!(dto.vm.is_none());
    }
}
