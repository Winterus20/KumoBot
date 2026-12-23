//! The one dictionary for computer-use wording (U1 slice): mode, permission,
//! browser profile, CAPTCHA policy, VM placement, session state, frame
//! freshness and the action buttons. Every surface (the Bot tab picker,
//! the right panel's Bilgisayar card, the future overlay and rail badge)
//! reads its visible text here; a label typed twice is the bug this file
//! exists to prevent.
//!
//! Banned synonyms ("Bırak", "Take over", "Hand back", "Kontrol al"):
//! the takeover pair is "Devral" / "Ajana geri ver" everywhere, and the
//! unit test at the bottom keeps the old names out of the dictionary.
//!
//! Frame freshness thresholds (3 s live, 10 s gone) are interpreted here
//! from the server-reported frame age (`frame_state_for_age`); the age
//! itself never comes from a local clock, so a stale label can only say
//! what the server measured ("Son kare N sn önce").

use kumo_proto::{
    BrowserProfileKind, CaptchaPolicy, ComputerAppKind, ComputerEgressRow, ComputerFlightMode,
    ComputerMode, ComputerPermissionLevel, ComputerSessionState, ComputerTakeoverAction,
    VmPlacement,
};

/// Whether `server_id` names a computer-surface MCP server. Only the
/// `browser-` / `computer-` prefixes count (the Wave 2 registration
/// pattern `browser-<bot_id>`); ids that merely contain those words
/// (`my-browser-1`, `browserx`) are general-purpose.
///
/// Before F14 moves the rule to
/// `kumo_proto::mcp::is_computer_surface_server`, this is its single UI
/// copy: the bot panel's allowlist section and the privacy sheet both
/// read it here, so the two surfaces cannot disagree about what counts.
pub(crate) fn is_computer_surface_server(server_id: &str) -> bool {
    server_id.starts_with("browser-") || server_id.starts_with("computer-")
}

/// Mode pick text. "Bilgisayarım" is the host machine, "Sanal Makine" the
/// isolated VM; both are nouns the user picks, not states.
pub(crate) fn mode_label(mode: ComputerMode) -> &'static str {
    match mode {
        ComputerMode::Off => "Kapalı",
        ComputerMode::Browser => "Tarayıcı",
        ComputerMode::Computer => "Bilgisayarım",
        ComputerMode::Vm => "Sanal Makine",
    }
}

/// Permission-level text — the three-mode approval gate, in reading order
/// (the safest mode first): "Her şeyi sor" names the whole gate (changing
/// actions ask, reads pass), "Otomatik" is the model-declared-risk mode,
/// "Açık" asks nothing. The old three-word ladder (Rahat/Sor/Sıkı) is gone
/// with the old proto enum; no surface may resurrect it.
pub(crate) fn permission_label(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::AskAll => "Her şeyi sor",
        ComputerPermissionLevel::Automatic => "Otomatik",
        ComputerPermissionLevel::Open => "Açık",
    }
}

/// The picks the bot panel offers, in reading order (safest first).
pub(crate) const PERMISSION_LEVELS: [ComputerPermissionLevel; 3] = [
    ComputerPermissionLevel::AskAll,
    ComputerPermissionLevel::Automatic,
    ComputerPermissionLevel::Open,
];

/// One line of plain text per mode: what the bot will actually do. This is
/// a warning, not a caption — a user picking a mode must be able to know
/// what it costs without reading the docs. It mirrors the gate in
/// `kumo-agent/src/policy.rs` mode by mode.
pub(crate) fn permission_description(level: ComputerPermissionLevel) -> &'static str {
    match level {
        ComputerPermissionLevel::AskAll => {
            "Değiştiren her eylemde sorar; okumalar sormaz."
        }
        ComputerPermissionLevel::Automatic => {
            "Model risk beyan eder, düşükse geçer, yüksekse sorar; gönder/sil/öde gibi sert sınıflar her hâlükârda sorar."
        }
        ComputerPermissionLevel::Open => {
            "Hiçbir şey sormaz; her karar kalıcı denetim kaydına yazılır. Risk sana aittir."
        }
    }
}

/// Whether the mode's line carries a risk the user owns. Only Açık does:
/// it is the one mode where nothing interrupts the bot, so its description
/// is drawn as a warning instead of as secondary text.
pub(crate) fn permission_carries_risk(level: ComputerPermissionLevel) -> bool {
    level == ComputerPermissionLevel::Open
}

/// Heading over the bot panel's decision list.
pub(crate) const AUDIT_TITLE: &str = "Denetim kaydı";

/// One-line scope note under the audit heading: whose decisions these are,
/// which clock they carry, and why the list exists at all (an explicit
/// decision never passes without a stored row).
pub(crate) const AUDIT_SCOPE_NOTE: &str =
    "Bu botun bilgisayar kararları; en yeni üstte. Saatler sunucu saatidir (UTC).";

/// Shown while the first answer for this bot has not landed yet.
pub(crate) const AUDIT_LOADING_LINE: &str = "Denetim kaydı yükleniyor…";

/// The honest empty state: no decision has been stored for this bot yet.
pub(crate) const AUDIT_EMPTY_LINE: &str =
    "Bu bot için kayıtlı bilgisayar kararı yok. İlk bilgisayar aracı çağrısından sonra burada listelenir.";

/// The list's truncation note; a bounded list must say it was bounded
/// instead of passing for the whole history.
pub(crate) const AUDIT_LIMITED_LINE: &str =
    "En yeni {count} karar gösteriliyor; daha eskileri bu listede yok.";

// -- Karar modeli (opt-in decision layer) --------------------------------
//
// Wording only: the default model id, the threshold bounds and the
// default vault key name are the proto's (`ComputerDecisionConfig`),
// and the tests at the bottom pin the placeholders to those defaults
// so the panel can never advertise a value the runtime does not use.

/// Heading of the decision block (the expander title).
pub(crate) const DECISION_TITLE: &str = "Karar modeli";

/// The two states the closed summary reads. "Açık"/"Kapalı" are the
/// section's own words for every switch, not new names for this one.
pub(crate) const DECISION_ON_WORD: &str = "Açık";
pub(crate) const DECISION_OFF_WORD: &str = "Kapalı";

/// The fact that makes an "Açık" line untrue while it applies: the
/// switch is on but no Vault key backs it, so the layer cannot run.
/// Lowercase on purpose — it rides a summary row, not a sentence.
pub(crate) const DECISION_KEY_MISSING_SHORT: &str = "anahtar yok";

/// Closed-header summary: state, model and threshold on one line (a
/// closed section that hides its own setting is a black box), plus the
/// missing-key fact when it applies. An empty model reads as its own
/// honest word instead of a blank gap.
pub(crate) fn decision_summary(
    enabled: bool,
    model: &str,
    threshold_pct: u8,
    key_missing: bool,
) -> String {
    let state = if enabled {
        DECISION_ON_WORD
    } else {
        DECISION_OFF_WORD
    };
    let model = model.trim();
    let model = if model.is_empty() {
        DECISION_MODEL_MISSING
    } else {
        model
    };
    let key_note = if key_missing {
        format!(" · {DECISION_KEY_MISSING_SHORT}")
    } else {
        String::new()
    };
    format!("{state} · {model} · eşik %{threshold_pct}{key_note}")
}

/// What the layer is for, in one line: what may be handed to it and what
/// never is (the approval gate and the hard-class floor are untouched).
pub(crate) const DECISION_SCOPE_NOTE: &str = "Hızlı karar modeli rutin adımları seçer; her eylem onay kapısından ve sert sınıf filtresinden geçer, güven eşiğinin altında kalan adımı ana model sürer.";

/// The switch row's label and description. The description states the
/// cost of turning it off too, so neither side is a guess.
pub(crate) const DECISION_SWITCH_LABEL: &str = "Karar modelini kullan";
pub(crate) const DECISION_SWITCH_DESC: &str = "Kapalıyken her adımı ana model sürer. Açıkken rutin adımları hızlı karar modeli seçer; onay kapısı ve sert sınıf filtresi aynen çalışır.";

/// Field labels of the block.
pub(crate) const DECISION_MODEL_FIELD: &str = "Model";
pub(crate) const DECISION_THRESHOLD_FIELD: &str = "Güven eşiği";
pub(crate) const DECISION_KEY_NAME_FIELD: &str = "Vault anahtar adı";
pub(crate) const DECISION_API_KEY_FIELD: &str = "API anahtarı";

/// Empty-model word the summary falls back to (the proto needs a model
/// for `is_usable`, so the field is never stored empty).
pub(crate) const DECISION_MODEL_MISSING: &str = "model yok";

/// Placeholders carry the proto's defaults so a fresh bot shows the id
/// the runtime actually serves (never an invented one).
pub(crate) const DECISION_MODEL_PLACEHOLDER: &str = "gemini-decision-1";
pub(crate) const DECISION_KEY_NAME_PLACEHOLDER: &str = "gemini_decision";

/// What the key field invites the user to do (the value itself is never
/// shown, so the placeholder carries the action, not a sample value).
pub(crate) const DECISION_API_KEY_PLACEHOLDER: &str = "API anahtarını yapıştır";

/// One line under the threshold: what the number does and where it sits.
pub(crate) const DECISION_THRESHOLD_NOTE: &str =
    "Güven bu eşiğin altında kalırsa adımı ana model sürer.";

/// The threshold's value as the user reads it (a percentage, not a
/// probability: the stored field is a whole percent).
pub(crate) fn decision_threshold_value_text(pct: u8) -> String {
    format!("%{pct}")
}

/// Save button of the API-key field (the saving state is its own word,
/// the Settings Vault pane's pattern).
pub(crate) const DECISION_SAVE: &str = "Kaydet";
pub(crate) const DECISION_SAVING: &str = "Kaydediliyor…";

/// The honest line while the switch is on and no key backs it: the layer
/// cannot run, so the block says so instead of letting the switch promise
/// something it cannot deliver.
pub(crate) const DECISION_KEY_MISSING_LINE: &str =
    "Anahtar yok — karar modeli çalışmaz. API anahtarını gir ve kaydet.";

/// The key exists: the server's masked preview, never the value.
pub(crate) fn decision_key_saved_line(masked: &str) -> String {
    format!("Kayıtlı: {masked}")
}

/// The list is on its way (first answer or an explicit refresh).
pub(crate) const DECISION_KEY_LOADING_LINE: &str = "Anahtar listesi yükleniyor…";

/// Where the value goes and what this field will never do again.
pub(crate) const DECISION_KEY_STORAGE_NOTE: &str =
    "Anahtar Vault'ta şifreli saklanır; kaydedildikten sonra değeri burada bir daha görünmez.";

/// The key state could not be read: the list request failed.
pub(crate) fn decision_key_failed_line(message: &str) -> String {
    format!("Anahtar listesi alınamadı: {message}")
}

/// Field-level refusals (recorded in the block's own error slot; nothing
/// is sent when one of them applies).
pub(crate) const DECISION_MODEL_EMPTY: &str = "Model boş olamaz.";
pub(crate) const DECISION_KEY_NAME_EMPTY: &str = "Vault anahtar adı boş olamaz.";
pub(crate) const DECISION_KEY_EMPTY: &str = "API anahtarı boş olamaz.";

/// The mode token the gate stored (`ask_all` / `automatic` / `open`) as its
/// pick text. An unknown token stays visible verbatim: a mode this build
/// does not know yet is still a stored fact.
pub(crate) fn audit_mode_label(token: &str) -> String {
    match token.trim() {
        "ask_all" => permission_label(ComputerPermissionLevel::AskAll).to_string(),
        "automatic" => permission_label(ComputerPermissionLevel::Automatic).to_string(),
        "open" => permission_label(ComputerPermissionLevel::Open).to_string(),
        other => other.to_string(),
    }
}

/// What happened to one action. `auto_allow` is the case the audit exists
/// for: the bot acted and nobody was asked.
pub(crate) fn audit_decision_label(token: &str) -> String {
    match token.trim() {
        "auto_allow" => "Sorulmadan geçti".to_string(),
        "asked_approved" => "Onaylandı".to_string(),
        "asked_denied" => "Reddedildi".to_string(),
        "ask_interrupted" => "Onay yarıda kesildi".to_string(),
        other => other.to_string(),
    }
}

/// Why the gate reached that decision (`GateReason` tokens).
pub(crate) fn audit_reason_label(token: &str) -> String {
    match token.trim() {
        "open_mode" => "Açık mod".to_string(),
        "read_exempt" => "Okuma, sormaz".to_string(),
        "automatic_low_risk" => "Otomatik · düşük risk".to_string(),
        "ask_all_action" => "Değiştiren eylem".to_string(),
        "automatic_high_risk" => "Otomatik · yüksek risk".to_string(),
        "hard_class" => "Sert sınıf".to_string(),
        "not_computer_surface" => "Bilgisayar dışı araç".to_string(),
        other => other.to_string(),
    }
}

/// Sert sınıf names as the user reads them (the gate stores the tokens).
pub(crate) fn audit_hard_class_label(token: &str) -> String {
    match token.trim() {
        "send" => "gönder".to_string(),
        "delete" => "sil".to_string(),
        "pay" => "öde".to_string(),
        "share" => "paylaş".to_string(),
        "publish" => "yayınla".to_string(),
        "identity_change" => "kimlik değişikliği".to_string(),
        "shell" => "kabuk".to_string(),
        other => other.to_string(),
    }
}

/// Semantic computer-tool names as the user reads them in audit rows.
/// Unknown tool tokens stay verbatim so non-semantic, driver or custom
/// tools keep their stored identifier.
pub(crate) fn semantic_tool_label(token: &str) -> String {
    match token.trim() {
        "computer_act" => "Ekran eylemi".to_string(),
        "computer_find" => "Ekranda bul".to_string(),
        "computer_check" => "Durum kontrolü".to_string(),
        "computer_say" => "Kullanıcıya anlat".to_string(),
        other => other.to_string(),
    }
}

/// Approval-wait picks the bot panel offers (seconds; `None` = wait
/// until the user decides). The store accepts any finite value in
/// `5..=3600`; these five are the choices the panel presents, in
/// reading order (indefinite first, then growing windows).
pub(crate) const APPROVAL_TIMEOUT_OPTIONS: [Option<u64>; 5] =
    [None, Some(30), Some(60), Some(120), Some(300)];

/// Approval-timeout pick text. A stored finite value outside the
/// offered picks (written through another surface) still reads
/// honestly as its seconds — no chip matches it, but the words stay
/// true.
pub(crate) fn approval_timeout_label(secs: Option<u64>) -> String {
    match secs {
        None => "Süresiz".to_string(),
        Some(secs) => format!("{secs} sn"),
    }
}

/// Browser-profile text. The possessive in "Gerçek profilim" is deliberate:
/// the line names whose profile it is, since the bot may be driving it.
pub(crate) fn profile_label(kind: BrowserProfileKind) -> &'static str {
    match kind {
        BrowserProfileKind::Isolated => "İzole profil",
        BrowserProfileKind::Real => "Gerçek profilim",
    }
}

/// CAPTCHA policy text ("Bana devret" is handing the challenge to the user).
pub(crate) fn captcha_label(policy: CaptchaPolicy) -> &'static str {
    match policy {
        CaptchaPolicy::Try => "Bot denesin",
        CaptchaPolicy::Handback => "Bana devret",
        CaptchaPolicy::Never => "Hiç dokunma",
    }
}

/// VM placement names (the Bot tab shows them as one read-only line until
/// the placement picker lands).
pub(crate) fn vm_placement_label(placement: VmPlacement) -> &'static str {
    match placement {
        VmPlacement::Local => "Bu makinede",
        VmPlacement::Vps => "Kendi VPS'im",
        VmPlacement::Cloud => "Bulut",
    }
}

// -- Uçuş (flight) -------------------------------------------------------
//
// Flight is a separate axis from the mode (which surface exists) and from
// the permission level (how much it asks): it says *how* an action is
// delivered and *whether it may mutate at all*. The four picks mirror
// `kumo_proto::ComputerFlightMode` one for one, default first.

/// The picks the Bot tab offers, in reading order (the default first).
pub(crate) const FLIGHT_MODES: [ComputerFlightMode; 4] = [
    ComputerFlightMode::Drive,
    ComputerFlightMode::Background,
    ComputerFlightMode::Guide,
    ComputerFlightMode::DryRun,
];

/// Flight pick text. "Sürüş" is the mode every bot already had; the
/// other three are constrained variants of it, each named by what it
/// refuses rather than by a metaphor.
pub(crate) fn flight_label(mode: ComputerFlightMode) -> &'static str {
    match mode {
        ComputerFlightMode::Drive => "Sürüş",
        ComputerFlightMode::Background => "Arka plan",
        ComputerFlightMode::Guide => "Rehber",
        ComputerFlightMode::DryRun => "Deneme",
    }
}

/// One line per flight: what it will actually do to the machine and to
/// the user's cursor/focus. Wording mirrors the proto doc of
/// `ComputerFlightMode`; a pick the user cannot predict is a pick they
/// cannot make.
pub(crate) fn flight_description(mode: ComputerFlightMode) -> &'static str {
    match mode {
        ComputerFlightMode::Drive => {
            "Arka plan çağrısı destekleniyorsa onu kullanır, gerekirse gerçek girişe döner; imleç görünür ve Esc×2 ile devralma açık kalır."
        }
        ComputerFlightMode::Background => {
            "İmleci ve odağı hiç ele almaz; ön plan gereken adımı sessizce çalmak yerine açık hatayla reddeder."
        }
        ComputerFlightMode::Guide => {
            "Değiştiren aracı modelin elinden alır; bot yalnız bulur, bakar ve anlatır, eylemi sen yaparsın."
        }
        ComputerFlightMode::DryRun => {
            "Değiştiren adım onay kapısından önce reddedilir; hiçbir şey çalışmaz ve soru sorulmaz, okumalar serbest kalır."
        }
    }
}

/// Field label of the flight picker.
pub(crate) const FLIGHT_FIELD: &str = "Uçuş modu";

/// Closed-header summary of the picker: the flight is a safety setting,
/// so the closed section carries its word (DESIGN §6 "izin/mod gibi
/// kritik bilgi kapalı başlıkta da görünür").
pub(crate) fn flight_summary(mode: ComputerFlightMode) -> String {
    format!("Uçuş: {}", flight_label(mode))
}

// -- Gizlilik / egress (the privacy sheet's single source) ----------------
//
// One row = one channel screen content or an action may take. Rows come
// ONLY from the stored config (surface mode, computer-surface servers,
// permission level, flight, visual input, the decision layer): nothing is
// listed that the config does not prove, so the sheet and the collapsed
// header line ("Ekran → n hedef") can never disagree.

/// Sheet title (page-level heading inside the overlay).
pub(crate) const EGRESS_TITLE: &str = "Ekran gizliliği";
/// What the sheet is, in one line under its title.
pub(crate) const EGRESS_SCOPE_NOTE: &str =
    "Bu botun bilgisayarından çıkabilecek her yol gerçek ayardan okunur; burada listelenmeyen bir hedef yoktur.";
/// Row names, in the fixed order the sheet draws them: the channels the
/// config proves, never a fabricated destination.
pub(crate) const EGRESS_SCREEN: &str = "Ekran";
pub(crate) const EGRESS_VISUAL: &str = "Ekran görseli";
pub(crate) const EGRESS_SERVER: &str = "Bilgisayar MCP";
/// The decision row wears the block's own title: one thing, one name.
pub(crate) const EGRESS_DECISION: &str = DECISION_TITLE;
/// The action channel: what the bot may do on that surface *without being
/// asked*. It shares the surface's destination, so it is a second channel
/// on the same machine, and the sheet says which one it is.
pub(crate) const EGRESS_ACTION: &str = "Sorulmadan eylem";
/// A row that is on but names no destination yet ("nothing leaves
/// through it" — the proto's own rule for a targetless row).
pub(crate) const EGRESS_NO_TARGET: &str = "hedef yok";
/// The sheet's honest empty state: the config proves no channel at all.
pub(crate) const EGRESS_EMPTY_LINE: &str =
    "Bu bot için açık bir ekran yolu yok: bilgisayar kapalı ve görsel girdi kapalı.";
/// The header pill's words: how many destinations are live. Same count
/// the sheet's summary line reports, so the two cannot disagree.
pub(crate) fn egress_pill_text(enabled_targets: usize) -> String {
    format!("Ekran → {enabled_targets} hedef")
}
/// The pill's accessible name / tooltip: the sheet it opens, by name
/// (one thing, one name — it reuses the sheet title).
pub(crate) const EGRESS_PILL_HELP: &str = EGRESS_TITLE;
/// The sheet's visible way out (a scrim tap does the same).
pub(crate) const EGRESS_CLOSE: &str = "Kapat";
/// The screen surface words, which are also the row's target: the
/// destination that actually receives the picture.
pub(crate) const SURFACE_LOCAL: &str = "bu makine";
pub(crate) const SURFACE_BROWSER: &str = "yerel tarayıcı";

/// Where the selected surface sends the picture, or `""` when the mode
/// is off (nothing leaves; the row still exists so the sheet can say
/// "Kapalı" instead of hiding the axis).
pub(crate) fn egress_surface_target(mode: ComputerMode, placement: VmPlacement) -> &'static str {
    match mode {
        ComputerMode::Off => "",
        ComputerMode::Browser => SURFACE_BROWSER,
        ComputerMode::Computer => SURFACE_LOCAL,
        ComputerMode::Vm => vm_placement_label(placement),
    }
}

/// The privacy sheet's rows, derived from the stored config only.
///
/// Fixed order: Ekran, Ekran görseli, one row per computer-surface MCP
/// server (allowlist order preserved), Karar modeli, Sorulmadan eylem.
///
/// Every row is a *channel* with the destination it reaches: the surface
/// rows name the real sink, the server rows the granted server id, the
/// decision row the stored model. The flight mode and the permission
/// level gate the action channel instead of adding rows of their own —
/// Guide withholds the mutating tool and Deneme refuses it, and only the
/// open level runs an action unattended. `decision_ready` is the caller's
/// proven fact that the decision layer can actually run (switch on *and* a
/// Vault key listing it); a disabled surface yields `enabled: false`,
/// general MCP ids never get a row (Settings owns them), and a row that
/// cannot name a destination stays targetless so the header count never
/// claims a host the config does not prove.
pub(crate) fn egress_rows(
    config: &kumo_proto::ComputerConfig,
    decision_ready: bool,
) -> Vec<ComputerEgressRow> {
    let surface_on = config.mode != ComputerMode::Off;
    let surface_target = egress_surface_target(config.mode, config.vm_placement).to_string();
    let flight = config.flight.unwrap_or_default().effective_mode();
    let mut rows = vec![
        ComputerEgressRow {
            name: EGRESS_SCREEN.to_string(),
            target: if surface_on {
                surface_target.clone()
            } else {
                String::new()
            },
            enabled: surface_on,
        },
        ComputerEgressRow {
            // The picture itself goes to the model endpoint, which lives
            // on the bot profile, not in the computer config: this build
            // cannot name that host here, so the row is on with no target
            // (the summary counts it as nothing leaving *through it*).
            name: EGRESS_VISUAL.to_string(),
            target: String::new(),
            enabled: config.visual_input && surface_on,
        },
    ];
    for server_id in &config.mcp_servers {
        if !is_computer_surface_server(server_id) {
            continue;
        }
        rows.push(ComputerEgressRow {
            name: EGRESS_SERVER.to_string(),
            target: server_id.clone(),
            enabled: true,
        });
    }
    let decision = config.decision.clone().unwrap_or_default();
    let decision_model = decision.model.trim();
    rows.push(ComputerEgressRow {
        name: EGRESS_DECISION.to_string(),
        target: if decision_model.is_empty() {
            String::new()
        } else {
            decision_model.to_string()
        },
        enabled: decision_ready && !decision_model.is_empty(),
    });
    rows.push(ComputerEgressRow {
        name: EGRESS_ACTION.to_string(),
        target: if surface_on {
            surface_target
        } else {
            String::new()
        },
        enabled: surface_on
            && !matches!(
                flight,
                ComputerFlightMode::Guide | ComputerFlightMode::DryRun
            )
            && config.permission_level == ComputerPermissionLevel::Open,
    });
    rows
}

/// A row's target as the sheet draws it: the stored destination, or the
/// honest "hedef yok" word instead of a blank.
pub(crate) fn egress_target_text(target: &str) -> String {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        EGRESS_NO_TARGET.to_string()
    } else {
        trimmed.to_string()
    }
}

/// A row's on/off word (the colour never carries it alone). Reuses the
/// dictionary's own switch words instead of minting a second pair.
pub(crate) fn egress_state_word(enabled: bool) -> &'static str {
    if enabled {
        DECISION_ON_WORD
    } else {
        DECISION_OFF_WORD
    }
}

/// Whether a proto session state has a picture to show. An off, stopped,
/// disconnected or driverless session has no frame area at all; the card
/// must not draw an empty preview for it. The state type itself is the
/// proto enum (Faz C §2.2): the 11 variants and the labels below stay in
/// lockstep (`proto_session_labels_match_the_dictionary`).
pub(crate) fn session_shows_frame(state: ComputerSessionState) -> bool {
    matches!(
        state,
        ComputerSessionState::Starting
            | ComputerSessionState::Ready
            | ComputerSessionState::BotDriving
            | ComputerSessionState::UserDriving
            | ComputerSessionState::BotWaiting
            | ComputerSessionState::LoginPending
            | ComputerSessionState::ApprovalPending
    )
}

pub(crate) fn session_state_label(state: ComputerSessionState) -> &'static str {
    match state {
        ComputerSessionState::Off => "Kapalı",
        ComputerSessionState::Starting => "Başlatılıyor…",
        ComputerSessionState::Ready => "Hazır",
        ComputerSessionState::BotDriving => "Bot sürüyor",
        ComputerSessionState::UserDriving => "Sen sürüyorsun",
        ComputerSessionState::BotWaiting => "Bot bekliyor",
        ComputerSessionState::LoginPending => "Giriş bekliyor",
        ComputerSessionState::ApprovalPending => "Onay bekliyor",
        ComputerSessionState::Stopped => "Durduruldu",
        ComputerSessionState::Disconnected => "Bağlantı koptu",
        ComputerSessionState::NoDriver => "Sürücü yok",
    }
}

/// Freshness of the last screen frame. `Stale` carries the age in seconds;
/// the backend decides when a frame turns stale (3 s slow, 10 s disconnected).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ComputerFrameState {
    #[default]
    Waiting,
    Live,
    Stale {
        seconds: u64,
    },
    Failed,
}

/// Frame line text. "canlı" stays lowercase: it is a status word inside a
/// row ("Kare   canlı"), not a sentence.
pub(crate) fn frame_label(frame: ComputerFrameState) -> String {
    match frame {
        ComputerFrameState::Waiting => "İlk kare bekleniyor…".to_string(),
        ComputerFrameState::Live => "canlı".to_string(),
        ComputerFrameState::Stale { seconds } => format!("Son kare {seconds} sn önce"),
        ComputerFrameState::Failed => "Kare çözülemedi".to_string(),
    }
}

/// Frame freshness thresholds (Faz C §5.2): a frame up to 3 s old reads
/// "canlı", older than 3 s carries its real age, and past 10 s it is no
/// frame at all (the session side reports Disconnected, the frame area
/// closes). The age itself always comes from the server (`age_ms`); these
/// are the only two numbers the UI interprets.
pub(crate) const FRAME_LIVE_MAX_MS: u64 = 3_000;
pub(crate) const FRAME_STALE_MAX_MS: u64 = 10_000;

/// Classifies a server-reported frame age. `None` (no frame captured yet)
/// and an age past the stale window both read as `Waiting`: past 10 s the
/// honest text is the session's "Bağlantı koptu", never a fake "canlı".
pub(crate) fn frame_state_for_age(age_ms: Option<u64>) -> ComputerFrameState {
    match age_ms {
        Some(age) if age <= FRAME_LIVE_MAX_MS => ComputerFrameState::Live,
        Some(age) if age <= FRAME_STALE_MAX_MS => ComputerFrameState::Stale {
            seconds: age / 1_000,
        },
        _ => ComputerFrameState::Waiting,
    }
}

/// Whether the decoded picture must stay hidden even though one exists:
/// past the 10 s stale window the frame state reads `Waiting` (no frame),
/// so a still-decoded image behind it is a picture the server no longer
/// backs (Faz C §5.2). The card gates the image on this alone — the
/// session-side Disconnected may lag a whole session-poll beat behind.
/// `Failed` (poll stopped after three failures) closes too: its label
/// carries no age, and the meta age is frozen at the last success, so
/// the picture could pass for current. Hiding is not deleting — the
/// RAM picture stays, and a successful retry reopens it with a fresh
/// server age.
pub(crate) fn frame_image_closed(state: ComputerFrameState, age_ms: Option<u64>) -> bool {
    state == ComputerFrameState::Failed
        || (state == ComputerFrameState::Waiting
            && age_ms.is_some_and(|age| age > FRAME_STALE_MAX_MS))
}

/// Why the driver is missing (proto `ComputerDriverUnavailableReason`).
/// The mode pick stays selectable either way (Faz C §7.1): this line is
/// the reason shown next to it, and the server's one-line `detail` rides
/// after it when present.
pub(crate) fn driver_reason_label(
    reason: kumo_proto::ComputerDriverUnavailableReason,
) -> &'static str {
    use kumo_proto::ComputerDriverUnavailableReason as Reason;
    match reason {
        Reason::MissingBinary => "Sürücü yok: kurulu değil",
        Reason::UnsupportedVersion => "Sürücü sürümü desteklenmiyor",
        Reason::UnsupportedPlatform => "Bu platformda sürücü yok",
        Reason::Incompatible => "Sürücü uyumsuz",
        Reason::SpawnFailed => "Sürücü başlatılamadı",
        Reason::HandshakeFailed => "Sürücüye bağlanılamadı",
        Reason::NotStarted => "Sürücü başlatılmadı",
    }
}

/// Turkish text for one server driver-reason token (`driver.rs`
/// `reason_token`: the snake-case names inside 409 messages). The
/// error line maps the token instead of printing the raw English.
pub(crate) fn driver_token_label(token: &str) -> Option<&'static str> {
    match token.trim().to_ascii_lowercase().as_str() {
        "missing_binary" => Some("Sürücü bulunamadı"),
        "unsupported_version" => Some("Sürücü sürümü desteklenmiyor"),
        "unsupported_platform" => Some("Bu platformda sürücü yok"),
        "incompatible" => Some("Sürücü uyumsuz"),
        "spawn_failed" => Some("Sürücü başlatılamadı"),
        "handshake_failed" => Some("Sürücüye bağlanılamadı"),
        "not_started" => Some("Sürücü başlatılmadı"),
        "disconnected" => Some("Bağlantı koptu"),
        _ => None,
    }
}

/// The action-error line for one computer-session failure: a 409
/// driver-token message becomes its Turkish token line (single,
/// consistent with the NoDriver DTO's reason — never the raw English
/// token beside it); known server phrases map too; anything else
/// (transport/decode text) passes through trimmed.
pub(crate) fn computer_action_error_label(message: &str, status: Option<u16>) -> String {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return "Bilgisayar eylemi başarısız oldu.".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    let driver_family = status == Some(409)
        || lower.contains("driver unavailable")
        || lower.starts_with("incompatible driver");
    if driver_family {
        // Trailing detail after the last ':' rides along only when it
        // is not itself the token (the plain token case has none).
        let detail = trimmed.rsplit_once(':').map(|(_, after)| after.trim());
        let with_detail = |label: &'static str| match detail {
            Some(d)
                if !d.is_empty()
                    && driver_token_label(d).is_none()
                    && !d.eq_ignore_ascii_case(trimmed) =>
            {
                format!("{label} — {d}")
            }
            _ => label.to_string(),
        };
        if lower.starts_with("incompatible driver") {
            return with_detail("Sürücü uyumsuz");
        }
        if lower.contains("unsupported version") {
            let at = lower.find("unsupported version").expect("checked above");
            let version = trimmed[at + "unsupported version".len()..].trim();
            return if version.is_empty() {
                "Sürücü sürümü desteklenmiyor".to_string()
            } else {
                format!("Sürücü sürümü desteklenmiyor — {version}")
            };
        }
        for token in [
            "missing_binary",
            "unsupported_version",
            "unsupported_platform",
            "incompatible",
            "spawn_failed",
            "handshake_failed",
            "not_started",
            "disconnected",
        ] {
            if lower.contains(token) {
                return with_detail(driver_token_label(token).expect("listed token"));
            }
        }
    }
    for (needle, label) in [
        ("computer mode is off", "Bilgisayar modu kapalı"),
        (
            "computer mode is browser",
            "Tarayıcı modunda sürücü kullanılamaz",
        ),
        ("start timed out", "Başlatma zaman aşımı"),
        ("start cancelled", "Başlatma iptal edildi"),
        (
            "could not allowlist",
            "Sürücü sunucusu izin listesine eklenemedi",
        ),
    ] {
        if lower.contains(needle) {
            return label.to_string();
        }
    }
    trimmed.to_string()
}

/// Turkish text for the last 204 frame reason (`X-Kumo-Driver-Reason`
/// tokens from the server frame path). Unknown reasons keep their
/// own text — a new server token stays visible instead of vanishing.
pub(crate) fn frame_reason_label(reason: &str) -> String {
    let token = reason.trim().to_ascii_lowercase();
    match token.as_str() {
        "session not started" | "session_not_started" | "not_started" => {
            "Oturum başlamadı".to_string()
        }
        "no bound window" => "Bağlı pencere yok".to_string(),
        "timeout" => "Zaman aşımı".to_string(),
        "frame too large" => "Kare çok büyük".to_string(),
        _ => driver_token_label(&token)
            .map(str::to_string)
            .unwrap_or_else(|| reason.trim().to_string()),
    }
}

/// Shown in place of the session row while the mode is on but no
/// session snapshot has landed yet (the GET has not answered).
pub(crate) const SESSION_INFO_UNAVAILABLE_LINE: &str = "Oturum bilgisi alınamadı";

/// Passive hint shown on the Bilgisayar card when computer mode is on
/// and the session is idle/stopped (auto-starts on tool use).
pub(crate) const AUTO_START_HINT: &str =
    "Bot bilgisayar aracı kullandığında oturum otomatik başlar";

/// The line for a PATH-resolved driver whose identity was not verified
/// (Faz C §1.4 / O-7): shown, never silently trusted.
pub(crate) const DRIVER_UNVERIFIED_LINE: &str = "Sürücü kimliği doğrulanmadı (PATH)";

/// Shown while the human holds the control (Faz C §7, Devralındı row).
pub(crate) const TAKEOVER_WAITING_LINE: &str = "Devralındı, bot bekliyor";

/// Shown on the same "Kontrol" row when no control lock is wired
/// (`holder: None`, SEC-F4): neither side holds anything, so the row
/// says so instead of naming a fabricated holder.
pub(crate) const CONTROL_UNWIRED_LINE: &str = "Kontrol bağlı değil";

/// Shown after a hand-back until the bot's first fresh read lands
/// (Faz C §4.4): the first mutation after a takeover is refused.
pub(crate) const NEEDS_FRESH_READ_LINE: &str = "İlk okuma bekleniyor";

/// Shown while a takeover request is in flight (Faz C §4.1 mitigation):
/// a click already delivered may still land; the label says so.
pub(crate) const TAKING_OVER_LINE: &str = "Devralınıyor…";

/// Shown while a hand-back request is in flight — the mirror of
/// [`TAKING_OVER_LINE`]: pending direction must never collapse into one
/// word, or a hand-back flight reads as a takeover.
pub(crate) const HANDING_BACK_LINE: &str = "Ajana geri veriliyor…";

/// The pending-flight line for one takeover action.
pub(crate) fn pending_takeover_line(action: ComputerTakeoverAction) -> &'static str {
    match action {
        ComputerTakeoverAction::Take => TAKING_OVER_LINE,
        ComputerTakeoverAction::HandBack => HANDING_BACK_LINE,
    }
}

/// Parked-call line while the human holds the control (Faz C §4.1/§4.3):
/// `parked_calls` rides along so the wait is counted, not guessed.
pub(crate) fn parked_label(count: u32) -> String {
    format!("Son eylem tamamlanıyor ({count} bekliyor)")
}

/// UWP/AppContainer target line (Faz C §7): the class is unmeasured, so
/// mutations there are refused fail-closed and the card says why.
pub(crate) const UWP_LINE: &str = "UWP desteklenmiyor (ölçülmedi)";

/// Foreground-delivery line (Faz C §4.6): the driver delivered in the
/// foreground against our settings; the card shows it, never hides it.
pub(crate) const FOREGROUND_LINE: &str = "Ön plana çıktı (sürücü)";

/// Whether a bound target is the unsupported UWP class.
pub(crate) fn target_is_uwp(kind: ComputerAppKind) -> bool {
    kind == ComputerAppKind::Uwp
}

/// Action button labels (no "Bırak", no "Take over", no "Hand back",
/// no "Kontrol al"). The card draws RETRY while the frame poll is
/// stopped; the takeover pair (TAKE_OVER / HAND_BACK) and STOP are
/// drawn by the system-wide desktop overlay, which reads no Rune
/// label — they stay in the dictionary so the wording of the two
/// systems cannot drift apart silently.
pub(crate) mod button {
    pub(crate) const TAKE_OVER: &str = "Devral";
    pub(crate) const HAND_BACK: &str = "Ajana geri ver";
    pub(crate) const STOP: &str = "Durdur";
    pub(crate) const START: &str = "Başlat";
    pub(crate) const RETRY: &str = "Yeniden dene";
    pub(crate) const RESTART: &str = "Yeniden başlat";
    pub(crate) const OPEN_SCREEN: &str = "Ekranı aç";
    pub(crate) const LOGIN_DONE: &str = "Girişi tamamladım";
    pub(crate) const CANCEL: &str = "Vazgeç";
    pub(crate) const SEND_AND_FILL: &str = "Gönder ve doldur";

    /// Every action label in the dictionary, in the order the sessions
    /// surfaces introduce them. Drawn in-app today: RETRY (the card).
    /// TAKE_OVER / HAND_BACK / STOP belong to the desktop overlay;
    /// START, OPEN_SCREEN, LOGIN_DONE, SEND_AND_FILL and CANCEL are
    /// pre-registered for their Faz C surfaces. They all stay in ALL
    /// so the dictionary guards (uniqueness, banned synonyms, the
    /// card tests' absence asserts) cover them before any surface
    /// renders them.
    pub(crate) const ALL: [&str; 10] = [
        OPEN_SCREEN,
        TAKE_OVER,
        HAND_BACK,
        STOP,
        START,
        LOGIN_DONE,
        SEND_AND_FILL,
        RETRY,
        RESTART,
        CANCEL,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn mode_labels() -> Vec<&'static str> {
        [
            ComputerMode::Off,
            ComputerMode::Browser,
            ComputerMode::Computer,
            ComputerMode::Vm,
        ]
        .into_iter()
        .map(mode_label)
        .collect()
    }

    fn permission_labels() -> Vec<&'static str> {
        PERMISSION_LEVELS.into_iter().map(permission_label).collect()
    }

    fn profile_labels() -> Vec<&'static str> {
        [BrowserProfileKind::Isolated, BrowserProfileKind::Real]
            .into_iter()
            .map(profile_label)
            .collect()
    }

    fn captcha_labels() -> Vec<&'static str> {
        [
            CaptchaPolicy::Try,
            CaptchaPolicy::Handback,
            CaptchaPolicy::Never,
        ]
        .into_iter()
        .map(captcha_label)
        .collect()
    }

    fn placement_labels() -> Vec<&'static str> {
        [VmPlacement::Local, VmPlacement::Vps, VmPlacement::Cloud]
            .into_iter()
            .map(vm_placement_label)
            .collect()
    }

    fn timeout_labels() -> Vec<String> {
        APPROVAL_TIMEOUT_OPTIONS
            .into_iter()
            .map(approval_timeout_label)
            .collect()
    }

    fn flight_labels() -> Vec<&'static str> {
        FLIGHT_MODES.into_iter().map(flight_label).collect()
    }

    fn session_labels() -> Vec<&'static str> {
        [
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
        ]
        .into_iter()
        .map(session_state_label)
        .collect()
    }

    fn frame_labels() -> Vec<String> {
        [
            ComputerFrameState::Waiting,
            ComputerFrameState::Live,
            ComputerFrameState::Stale { seconds: 4 },
            ComputerFrameState::Failed,
        ]
        .into_iter()
        .map(frame_label)
        .collect()
    }

    fn permission_descriptions() -> Vec<&'static str> {
        PERMISSION_LEVELS
            .into_iter()
            .map(permission_description)
            .collect()
    }

    fn assert_unique(group: &str, labels: &[&str]) {
        let mut seen = HashSet::new();
        for label in labels {
            assert!(!label.is_empty(), "{group} has an empty label");
            assert!(seen.insert(*label), "{group} repeats the label {label}");
        }
    }

    #[test]
    fn every_group_is_non_empty_and_unique() {
        assert_unique("mode", &mode_labels());
        assert_unique("permission", &permission_labels());
        assert_unique("profile", &profile_labels());
        assert_unique("captcha", &captcha_labels());
        assert_unique("vm placement", &placement_labels());
        let timeouts = timeout_labels();
        let timeout_refs: Vec<&str> = timeouts.iter().map(String::as_str).collect();
        assert_unique("approval timeout", &timeout_refs);
        assert_eq!(timeouts.len(), 5, "every offered timeout has a label");
        assert_unique("session state", &session_labels());
        let frames = frame_labels();
        let frames_ref: Vec<&str> = frames.iter().map(String::as_str).collect();
        assert_unique("frame", &frames_ref);
        assert_unique("flight", &flight_labels());
        assert_unique("button", &button::ALL);
        assert_eq!(mode_labels().len(), 4, "every mode has a label");
        assert_eq!(
            session_labels().len(),
            11,
            "every session state has a label"
        );
        assert_eq!(button::ALL.len(), 10, "every action has a label");
        assert_eq!(flight_labels().len(), 4, "every flight has a label");
    }

    #[test]
    fn no_banned_synonym_survives_anywhere_in_the_dictionary() {
        // The takeover pair is Devral / Ajana geri ver. The old names are
        // banned outright: two names for one action teach nothing.
        const BANNED: [&str; 4] = ["Bırak", "Take over", "Hand back", "Kontrol al"];
        let mut all: Vec<String> = mode_labels()
            .into_iter()
            .chain(permission_labels())
            .chain(profile_labels())
            .chain(captcha_labels())
            .chain(placement_labels())
            .chain(session_labels())
            .chain(flight_labels())
            .map(str::to_string)
            .collect();
        all.extend(frame_labels());
        all.extend(button::ALL.iter().copied().map(str::to_string));
        all.extend(extra_lines().iter().map(|s| s.to_string()));
        all.extend(permission_descriptions().iter().map(|s| s.to_string()));
        all.push(AUDIT_TITLE.to_string());
        all.push(AUDIT_SCOPE_NOTE.to_string());
        all.push(AUDIT_LOADING_LINE.to_string());
        all.push(AUDIT_EMPTY_LINE.to_string());
        all.push(AUDIT_LIMITED_LINE.replace("{count}", "20"));
        for label in &all {
            let lowered = label.to_lowercase();
            for banned in BANNED {
                assert!(
                    !lowered.contains(&banned.to_lowercase()),
                    "label {label:?} carries the banned synonym {banned:?}"
                );
            }
        }
        assert!(
            all.iter().any(|label| label == "Devral"),
            "the takeover action is named Devral"
        );
        assert!(
            all.iter().any(|label| label == "Ajana geri ver"),
            "handing control back is named Ajana geri ver"
        );
    }

    #[test]
    fn the_three_modes_are_named_and_each_carries_one_honest_line() {
        assert_eq!(
            permission_label(ComputerPermissionLevel::AskAll),
            "Her şeyi sor"
        );
        assert_eq!(
            permission_label(ComputerPermissionLevel::Automatic),
            "Otomatik"
        );
        assert_eq!(permission_label(ComputerPermissionLevel::Open), "Açık");
        assert_eq!(
            PERMISSION_LEVELS,
            [
                ComputerPermissionLevel::AskAll,
                ComputerPermissionLevel::Automatic,
                ComputerPermissionLevel::Open,
            ],
            "safest first: the panel offers the ladder in that order"
        );

        // Every mode states what the bot will do, in one line, never empty.
        for level in PERMISSION_LEVELS {
            let line = permission_description(level);
            assert!(!line.trim().is_empty(), "{level:?} has no description");
            assert!(!line.contains('\n'), "{level:?} is more than one line");
        }
        assert_eq!(
            permission_description(ComputerPermissionLevel::AskAll),
            "Değiştiren her eylemde sorar; okumalar sormaz.",
        );
        assert!(
            permission_description(ComputerPermissionLevel::Automatic)
                .contains("gönder/sil/öde gibi sert sınıflar her hâlükârda sorar"),
            "Otomatik promises the hard-class floor in the user's words"
        );
        assert!(
            permission_description(ComputerPermissionLevel::Open).contains("Hiçbir şey sormaz"),
            "Açık says plainly that nothing asks"
        );
        assert!(
            permission_description(ComputerPermissionLevel::Open).contains("denetim kaydına"),
            "Açık promises the audit trail it actually keeps"
        );
        assert!(
            permission_description(ComputerPermissionLevel::Open).contains("Risk sana aittir"),
            "the one mode where nothing stops the bot names whose risk it is"
        );
        // Only the never-asking mode is drawn as a warning.
        assert!(!permission_carries_risk(ComputerPermissionLevel::AskAll));
        assert!(!permission_carries_risk(ComputerPermissionLevel::Automatic));
        assert!(permission_carries_risk(ComputerPermissionLevel::Open));
    }

    #[test]
    fn the_removed_mode_words_never_return() {
        // The pre-three-mode ladder is gone (Rahat / Sıkı / "Önce sor"):
        // every pick, description and audit line this dictionary owns must
        // be free of it, or the panel teaches two names for one mode.
        let mut all: Vec<String> = permission_labels()
            .into_iter()
            .map(str::to_string)
            .collect();
        all.extend(permission_descriptions().into_iter().map(str::to_string));
        all.extend([AUDIT_TITLE, AUDIT_SCOPE_NOTE, AUDIT_EMPTY_LINE].map(str::to_string));
        for label in &all {
            let lowered = label.to_lowercase();
            for banned in ["rahat", "sıkı", "siki", "önce sor"] {
                assert!(
                    !lowered.contains(banned),
                    "label {label:?} carries the removed mode word {banned:?}"
                );
            }
        }
    }

    #[test]
    fn audit_tokens_map_to_the_words_of_the_decision_list() {
        assert_eq!(audit_mode_label("ask_all"), "Her şeyi sor");
        assert_eq!(audit_mode_label("automatic"), "Otomatik");
        assert_eq!(audit_mode_label("open"), "Açık");
        assert_eq!(audit_decision_label("auto_allow"), "Sorulmadan geçti");
        assert_eq!(audit_decision_label("asked_approved"), "Onaylandı");
        assert_eq!(audit_decision_label("asked_denied"), "Reddedildi");
        assert_eq!(audit_decision_label("ask_interrupted"), "Onay yarıda kesildi");
        assert_eq!(audit_reason_label("open_mode"), "Açık mod");
        assert_eq!(audit_reason_label("read_exempt"), "Okuma, sormaz");
        assert_eq!(
            audit_reason_label("automatic_low_risk"),
            "Otomatik · düşük risk"
        );
        assert_eq!(audit_reason_label("ask_all_action"), "Değiştiren eylem");
        assert_eq!(
            audit_reason_label("automatic_high_risk"),
            "Otomatik · yüksek risk"
        );
        assert_eq!(audit_reason_label("hard_class"), "Sert sınıf");
        assert_eq!(audit_reason_label("not_computer_surface"), "Bilgisayar dışı araç");
        assert_eq!(audit_hard_class_label("send"), "gönder");
        assert_eq!(audit_hard_class_label("delete"), "sil");
        assert_eq!(audit_hard_class_label("pay"), "öde");
        assert_eq!(audit_hard_class_label("share"), "paylaş");
        assert_eq!(audit_hard_class_label("publish"), "yayınla");
        assert_eq!(audit_hard_class_label("identity_change"), "kimlik değişikliği");
        assert_eq!(audit_hard_class_label("shell"), "kabuk");
        // A token this build does not know yet stays visible, verbatim.
        assert_eq!(audit_mode_label("future_mode"), "future_mode");
        assert_eq!(audit_decision_label("auto_deny"), "auto_deny");
        assert_eq!(audit_reason_label("new_reason"), "new_reason");
        assert_eq!(audit_hard_class_label("transfer"), "transfer");
        // Surrounding whitespace from a stored token is not a label.
        assert_eq!(audit_decision_label(" asked_approved "), "Onaylandı");
        // The 4 semantic computer tools carry user-friendly Turkish labels;
        // unknown tools stay verbatim.
        assert_eq!(semantic_tool_label("computer_act"), "Ekran eylemi");
        assert_eq!(semantic_tool_label("computer_find"), "Ekranda bul");
        assert_eq!(semantic_tool_label("computer_check"), "Durum kontrolü");
        assert_eq!(semantic_tool_label("computer_say"), "Kullanıcıya anlat");
        assert_eq!(semantic_tool_label(" browser_click "), "browser_click");
    }

    #[test]
    fn the_audit_section_notes_are_honest_and_distinct() {
        assert_eq!(AUDIT_TITLE, "Denetim kaydı");
        assert!(AUDIT_SCOPE_NOTE.contains("en yeni üstte"));
        assert!(
            AUDIT_SCOPE_NOTE.contains("UTC"),
            "the stored stamp is UTC; the list says so instead of implying local time"
        );
        assert!(AUDIT_EMPTY_LINE.contains("kayıtlı bilgisayar kararı yok"));
        assert!(
            AUDIT_EMPTY_LINE.contains("İlk bilgisayar aracı çağrısından sonra"),
            "the empty state points at what fills it"
        );
        assert!(AUDIT_LIMITED_LINE.contains("En yeni {count}"));
        assert_ne!(AUDIT_LOADING_LINE, AUDIT_EMPTY_LINE);
    }

    #[test]
    fn decision_block_wording_names_the_proto_defaults_and_the_missing_key() {
        // The placeholders are the proto's defaults, not this file's
        // opinion: a fresh bot must show the id and key name the runtime
        // actually serves.
        let defaults = kumo_proto::ComputerDecisionConfig::default();
        assert_eq!(DECISION_MODEL_PLACEHOLDER, defaults.model);
        assert_eq!(DECISION_KEY_NAME_PLACEHOLDER, defaults.vault_key);

        // The closed summary carries state, model and threshold — and the
        // one fact that makes "Açık" untrue when it applies.
        assert_eq!(
            decision_summary(false, "gemini-decision-1", 85, false),
            "Kapalı · gemini-decision-1 · eşik %85"
        );
        assert_eq!(
            decision_summary(true, "gemini-decision-1", 85, false),
            "Açık · gemini-decision-1 · eşik %85"
        );
        assert_eq!(
            decision_summary(true, "gemini-decision-1", 85, true),
            "Açık · gemini-decision-1 · eşik %85 · anahtar yok"
        );
        // An empty model is said, not left as a gap.
        assert_eq!(
            decision_summary(true, "   ", 85, false),
            "Açık · model yok · eşik %85"
        );

        // The missing-key warning is the promise the switch cannot keep.
        assert!(
            DECISION_KEY_MISSING_LINE
                .to_lowercase()
                .contains("anahtar yok — karar modeli çalışmaz"),
            "an enabled switch with no key says the layer cannot run"
        );
        assert!(
            DECISION_SCOPE_NOTE.contains("onay kapısından"),
            "the opt-in never claims to bypass the approval gate"
        );
        assert!(
            DECISION_SCOPE_NOTE.contains("sert sınıf filtresinden"),
            "the hard-class floor stays stated on the opt-in itself"
        );
        assert!(DECISION_SWITCH_DESC.contains("ana model"));
        assert_eq!(decision_threshold_value_text(85), "%85");
        assert_eq!(decision_key_saved_line("sk-••••1c3f"), "Kayıtlı: sk-••••1c3f");
        assert_eq!(
            decision_key_failed_line("bağlantı yok"),
            "Anahtar listesi alınamadı: bağlantı yok"
        );
        assert_eq!(DECISION_SAVE, "Kaydet");
        assert_ne!(DECISION_SAVING, DECISION_SAVE);
        assert!(DECISION_KEY_STORAGE_NOTE.contains("şifreli saklanır"));
        assert_eq!(DECISION_TITLE, "Karar modeli");
    }

    #[test]
    fn frame_labels_say_freshness_in_plain_words() {        assert_eq!(
            frame_label(ComputerFrameState::Waiting),
            "İlk kare bekleniyor…",
            "no frame yet is said, not drawn as an empty preview"
        );
        assert_eq!(frame_label(ComputerFrameState::Live), "canlı");
        assert_eq!(
            frame_label(ComputerFrameState::Stale { seconds: 4 }),
            "Son kare 4 sn önce",
            "staleness carries the real age"
        );
        assert_eq!(frame_label(ComputerFrameState::Failed), "Kare çözülemedi");
    }

    #[test]
    fn a_frame_area_exists_only_while_a_session_can_show_one() {
        for ended in [
            ComputerSessionState::Off,
            ComputerSessionState::Stopped,
            ComputerSessionState::Disconnected,
            ComputerSessionState::NoDriver,
        ] {
            assert!(
                !session_shows_frame(ended),
                "{ended:?} must not own a frame area"
            );
        }
        for active in [
            ComputerSessionState::Starting,
            ComputerSessionState::Ready,
            ComputerSessionState::BotDriving,
            ComputerSessionState::UserDriving,
            ComputerSessionState::BotWaiting,
            ComputerSessionState::LoginPending,
            ComputerSessionState::ApprovalPending,
        ] {
            assert!(session_shows_frame(active), "{active:?} has a frame area");
        }
    }

    fn extra_lines() -> Vec<String> {
        use kumo_proto::ComputerDriverUnavailableReason as Reason;
        let mut lines: Vec<String> = [
            driver_reason_label(Reason::MissingBinary),
            driver_reason_label(Reason::UnsupportedVersion),
            driver_reason_label(Reason::UnsupportedPlatform),
            driver_reason_label(Reason::Incompatible),
            driver_reason_label(Reason::SpawnFailed),
            driver_reason_label(Reason::HandshakeFailed),
            driver_reason_label(Reason::NotStarted),
            DRIVER_UNVERIFIED_LINE,
            TAKEOVER_WAITING_LINE,
            CONTROL_UNWIRED_LINE,
            NEEDS_FRESH_READ_LINE,
            TAKING_OVER_LINE,
            HANDING_BACK_LINE,
            UWP_LINE,
            FOREGROUND_LINE,
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        // parked_label formats its count in, so it cannot sit in the
        // &'static list above — it joins as an owned line (count 1 is
        // the smallest honest sample).
        lines.push(approval_timeout_label(None));
        lines.push(approval_timeout_label(Some(300)));
        lines.push(parked_label(1));
        lines.push(SESSION_INFO_UNAVAILABLE_LINE.to_string());
        lines.push(AUTO_START_HINT.to_string());
        lines.push(frame_reason_label("session not started"));
        lines.push(frame_reason_label("no bound window"));
        lines.push(frame_reason_label("timeout"));
        lines.push(frame_reason_label("frame too large"));
        // The "Karar modeli" block's wording joins the same sweep: a
        // repeated label or a banned synonym there is the same bug.
        lines.extend(
            [
                DECISION_TITLE,
                DECISION_ON_WORD,
                DECISION_OFF_WORD,
                DECISION_SCOPE_NOTE,
                DECISION_SWITCH_LABEL,
                DECISION_SWITCH_DESC,
                DECISION_MODEL_FIELD,
                DECISION_THRESHOLD_FIELD,
                DECISION_KEY_NAME_FIELD,
                DECISION_API_KEY_FIELD,
                DECISION_API_KEY_PLACEHOLDER,
                DECISION_MODEL_MISSING,
                DECISION_KEY_MISSING_SHORT,
                DECISION_THRESHOLD_NOTE,
                DECISION_SAVE,
                DECISION_SAVING,
                DECISION_KEY_MISSING_LINE,
                DECISION_KEY_LOADING_LINE,
                DECISION_KEY_STORAGE_NOTE,
                DECISION_MODEL_EMPTY,
                DECISION_KEY_NAME_EMPTY,
                DECISION_KEY_EMPTY,
            ]
            .into_iter()
            .map(str::to_string),
        );
        lines.push(decision_summary(true, "gemini-decision-1", 85, true));
        lines.push(decision_summary(false, "gemini-decision-1", 85, false));
        lines.push(decision_key_saved_line("sk-••••1c3f"));
        lines.push(decision_key_failed_line("transport error"));
        lines.push(decision_threshold_value_text(85));
        // The flight picks and the privacy sheet join the same sweep: a
        // repeated label or a banned synonym there is the same bug.
        lines.extend(flight_labels().into_iter().map(str::to_string));
        lines.extend(
            [
                FLIGHT_FIELD,
                EGRESS_TITLE,
                EGRESS_SCOPE_NOTE,
                EGRESS_SCREEN,
                EGRESS_VISUAL,
                EGRESS_SERVER,
                EGRESS_ACTION,
                EGRESS_NO_TARGET,
                EGRESS_EMPTY_LINE,
                EGRESS_CLOSE,
                SURFACE_LOCAL,
                SURFACE_BROWSER,
            ]
            .into_iter()
            .map(str::to_string),
        );
        lines.push(egress_pill_text(2));
        lines.extend(
            FLIGHT_MODES
                .into_iter()
                .map(flight_description)
                .map(str::to_string),
        );
        lines.push(flight_summary(ComputerFlightMode::Drive));
        lines.extend([
            semantic_tool_label("computer_act"),
            semantic_tool_label("computer_find"),
            semantic_tool_label("computer_check"),
            semantic_tool_label("computer_say"),
        ]);
        lines
    }

    #[test]
    fn driver_reason_and_status_lines_are_unique_and_non_empty() {
        let lines = extra_lines();
        let mut seen = HashSet::new();
        for line in &lines {
            assert!(!line.is_empty(), "a status line must not be empty");
            assert!(seen.insert(line.as_str()), "status line {line:?} repeats");
        }
        assert_eq!(TAKEOVER_WAITING_LINE, "Devralındı, bot bekliyor");
    }

    #[test]
    fn frame_age_thresholds_match_the_contract_table() {
        assert_eq!(frame_state_for_age(None), ComputerFrameState::Waiting);
        assert_eq!(
            frame_state_for_age(Some(0)),
            ComputerFrameState::Live,
            "a just-captured frame is canlı"
        );
        assert_eq!(
            frame_state_for_age(Some(FRAME_LIVE_MAX_MS)),
            ComputerFrameState::Live,
            "exactly 3 sn still reads canlı"
        );
        assert_eq!(
            frame_state_for_age(Some(4_000)),
            ComputerFrameState::Stale { seconds: 4 },
            "4 sn renders its real age (Faz C §10.4)"
        );
        assert_eq!(
            frame_state_for_age(Some(FRAME_STALE_MAX_MS)),
            ComputerFrameState::Stale { seconds: 10 }
        );
        assert_eq!(
            frame_state_for_age(Some(11_000)),
            ComputerFrameState::Waiting,
            "past 10 sn the frame is gone, never fake-live (Faz C §5.2)"
        );
    }

    #[test]
    fn pending_lines_keep_the_takeover_direction() {
        assert_eq!(
            pending_takeover_line(ComputerTakeoverAction::Take),
            "Devralınıyor…"
        );
        assert_eq!(
            pending_takeover_line(ComputerTakeoverAction::HandBack),
            "Ajana geri veriliyor…",
            "a hand-back flight never reads as a takeover"
        );
        assert_ne!(TAKING_OVER_LINE, HANDING_BACK_LINE);
        assert_eq!(parked_label(1), "Son eylem tamamlanıyor (1 bekliyor)");
    }

    #[test]
    fn frame_image_closes_past_the_stale_window_and_on_failure() {
        // Past 10 s the state reads Waiting and the picture must go with
        // it, even before the session side reports Disconnected.
        assert!(frame_image_closed(
            ComputerFrameState::Waiting,
            Some(FRAME_STALE_MAX_MS + 1)
        ));
        assert!(!frame_image_closed(
            ComputerFrameState::Waiting,
            Some(FRAME_STALE_MAX_MS)
        ));
        assert!(!frame_image_closed(
            ComputerFrameState::Stale { seconds: 10 },
            Some(FRAME_STALE_MAX_MS)
        ));
        assert!(!frame_image_closed(ComputerFrameState::Waiting, None));
        assert!(!frame_image_closed(ComputerFrameState::Live, Some(11_000)));
        // A stopped poll (Failed) closes at any age: the label carries
        // no age and the meta age is frozen at the last success, so
        // the picture must not sit beside "Kare çözülemedi" looking
        // current. The RAM picture stays; a retry success reopens it.
        assert!(frame_image_closed(ComputerFrameState::Failed, Some(120)));
        assert!(frame_image_closed(ComputerFrameState::Failed, None));
    }

    #[test]
    fn start_label_is_the_card_start_action() {
        assert_eq!(button::START, "Başlat");
        assert!(button::ALL.contains(&button::START));
    }

    #[test]
    fn driver_tokens_map_to_turkish_error_lines() {
        // The 409 fail-start message becomes ONE Turkish line — the
        // raw "driver unavailable: missing_binary" never sits beside
        // the DTO's Turkish NoDriver reason.
        assert_eq!(
            computer_action_error_label("driver unavailable: missing_binary", Some(409)),
            "Sürücü bulunamadı"
        );
        assert_eq!(
            computer_action_error_label(
                "driver unavailable: handshake_failed: connection refused",
                Some(409)
            ),
            "Sürücüye bağlanılamadı — connection refused"
        );
        assert_eq!(
            computer_action_error_label("incompatible driver: protocol mismatch", Some(409)),
            "Sürücü uyumsuz — protocol mismatch"
        );
        assert_eq!(
            computer_action_error_label("driver unavailable: unsupported version 0.1", Some(409)),
            "Sürücü sürümü desteklenmiyor — 0.1"
        );
        assert_eq!(
            computer_action_error_label("start timed out", Some(409)),
            "Başlatma zaman aşımı"
        );
        // Non-409 transport text passes through untouched.
        assert_eq!(
            computer_action_error_label("transport error: refused", None),
            "transport error: refused"
        );
        assert_eq!(
            computer_action_error_label("  ", Some(409)),
            "Bilgisayar eylemi başarısız oldu."
        );
    }

    #[test]
    fn frame_204_reasons_map_to_turkish() {
        assert_eq!(
            frame_reason_label("session not started"),
            "Oturum başlamadı"
        );
        assert_eq!(frame_reason_label("no bound window"), "Bağlı pencere yok");
        assert_eq!(frame_reason_label("timeout"), "Zaman aşımı");
        assert_eq!(frame_reason_label("frame too large"), "Kare çok büyük");
        // Unknown server tokens stay visible rather than vanishing.
        assert_eq!(frame_reason_label("some new reason"), "some new reason");
    }

    #[test]
    fn approval_timeout_labels_name_the_wait_in_plain_words() {
        assert_eq!(approval_timeout_label(None), "Süresiz");
        assert_eq!(approval_timeout_label(Some(30)), "30 sn");
        assert_eq!(approval_timeout_label(Some(60)), "60 sn");
        assert_eq!(approval_timeout_label(Some(120)), "120 sn");
        assert_eq!(approval_timeout_label(Some(300)), "300 sn");
        // A stored value outside the offered picks still reads true.
        assert_eq!(approval_timeout_label(Some(45)), "45 sn");
        assert_eq!(
            APPROVAL_TIMEOUT_OPTIONS,
            [None, Some(30), Some(60), Some(120), Some(300)],
            "the offered picks stay the contracted five, indefinite first"
        );
    }

    #[test]
    fn takeover_pair_stays_in_the_shared_dictionary() {
        // The pair is drawn by the desktop overlay, but the wording is
        // owned here so the two surfaces cannot drift apart silently.
        assert_eq!(button::TAKE_OVER, "Devral");
        assert_eq!(button::HAND_BACK, "Ajana geri ver");
        assert!(button::ALL.contains(&button::TAKE_OVER));
        assert!(button::ALL.contains(&button::HAND_BACK));
        assert_eq!(CONTROL_UNWIRED_LINE, "Kontrol bağlı değil");
    }

    #[test]
    fn flight_picks_are_named_in_reading_order_with_one_line_each() {
        assert_eq!(
            FLIGHT_MODES,
            [
                ComputerFlightMode::Drive,
                ComputerFlightMode::Background,
                ComputerFlightMode::Guide,
                ComputerFlightMode::DryRun,
            ],
            "default first, then the three constraining variants"
        );
        assert_eq!(flight_label(ComputerFlightMode::Drive), "Sürüş");
        assert_eq!(flight_label(ComputerFlightMode::Background), "Arka plan");
        assert_eq!(flight_label(ComputerFlightMode::Guide), "Rehber");
        assert_eq!(flight_label(ComputerFlightMode::DryRun), "Deneme");
        assert_eq!(flight_summary(ComputerFlightMode::Drive), "Uçuş: Sürüş");
        // Every pick says what it refuses, in one line, never empty.
        for mode in FLIGHT_MODES {
            let line = flight_description(mode);
            assert!(!line.trim().is_empty(), "{mode:?} has no description");
            assert!(!line.contains('\n'), "{mode:?} is more than one line");
        }
        assert!(
            flight_description(ComputerFlightMode::Background).contains("İmleci ve odağı hiç ele almaz"),
            "Arka plan promises what it will not touch"
        );
        assert!(
            flight_description(ComputerFlightMode::Guide).contains("eylemi sen yaparsın"),
            "Rehber names who acts when the tool is withheld"
        );
        assert!(
            flight_description(ComputerFlightMode::DryRun).contains("hiçbir şey çalışmaz"),
            "Deneme says plainly that nothing runs"
        );
        // The proto defaults read as Sürüş, so a fresh bot's header is
        // never blank.
        assert_eq!(
            kumo_proto::ComputerFlightConfig::default().effective_mode(),
            ComputerFlightMode::Drive
        );
    }

    #[test]
    fn egress_rows_come_only_from_the_stored_config_in_a_fixed_order() {
        use kumo_proto::{ComputerConfig, ComputerDecisionConfig, ComputerMode};

        // A fresh config: computer mode on (proto default), permission
        // Open (proto default), visual input off, no servers, decision
        // not configured. Exactly these rows, in this order.
        let cfg = ComputerConfig::default();
        let rows = egress_rows(&cfg, false);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            vec![EGRESS_SCREEN, EGRESS_VISUAL, EGRESS_DECISION, EGRESS_ACTION],
            "no invented rows: only the config's own axes"
        );
        assert!(rows[0].enabled, "the default surface is on");
        assert_eq!(rows[0].target, SURFACE_LOCAL);
        assert!(
            !rows[1].enabled,
            "visual input is off by default and says so"
        );
        assert!(rows[1].target.is_empty(), "no target is invented for it");
        assert_eq!(
            rows[2].target, "gemini-decision-1",
            "the decision row names the stored model"
        );
        assert!(
            !rows[2].enabled,
            "an unconfigured layer is never a live channel"
        );
        assert_eq!(rows[3].target, SURFACE_LOCAL, "the action channel lands on the same machine");
        assert!(
            rows[3].enabled,
            "Open + Sürüş runs an action unattended (the demo default)"
        );

        // Same config twice: byte-identical rows (deterministic order).
        assert_eq!(egress_rows(&cfg, false), rows);

        // Mode off: the surface is disabled and names no destination — both
        // channels of that surface close with it.
        let off = ComputerConfig {
            mode: ComputerMode::Off,
            ..ComputerConfig::default()
        };
        let off_rows = egress_rows(&off, false);
        assert!(
            !off_rows[0].enabled,
            "a disabled surface yields enabled: false"
        );
        assert!(off_rows[0].target.is_empty(), "nothing leaves through it");
        assert!(!off_rows[1].enabled, "no picture leaves an off surface");
        assert!(!off_rows[3].enabled, "no action lands on an off surface");
        assert!(off_rows[3].target.is_empty());

        // Browser surface, VM surface: the target is the real sink.
        let browser = ComputerConfig {
            mode: ComputerMode::Browser,
            ..ComputerConfig::default()
        };
        assert_eq!(egress_rows(&browser, false)[0].target, SURFACE_BROWSER);
        let vm = ComputerConfig {
            mode: ComputerMode::Vm,
            vm_placement: kumo_proto::VmPlacement::Vps,
            ..ComputerConfig::default()
        };
        assert_eq!(
            egress_rows(&vm, false)[0].target,
            "Kendi VPS'im",
            "the VM row names the placement the config stores"
        );

        // Visual input on: the row turns on but still names no host
        // (that endpoint lives on the bot profile, not this config).
        let visual = ComputerConfig {
            visual_input: true,
            ..ComputerConfig::default()
        };
        assert!(egress_rows(&visual, false)[1].enabled);
        assert!(egress_rows(&visual, false)[1].target.is_empty());

        // Surface servers: one row per granted server, allowlist order
        // preserved; a general id never gets a row.
        let servers = ComputerConfig {
            mcp_servers: vec![
                "browser-a".to_string(),
                "github".to_string(),
                "computer-b".to_string(),
            ],
            ..ComputerConfig::default()
        };
        let server_rows = egress_rows(&servers, false);
        let server_targets: Vec<&str> = server_rows
            .iter()
            .filter(|r| r.name == EGRESS_SERVER)
            .map(|r| r.target.as_str())
            .collect();
        assert_eq!(
            server_targets,
            vec!["browser-a", "computer-b"],
            "only surface servers, in the stored order"
        );
        assert!(
            !server_rows.iter().any(|r| r.target == "github"),
            "a general MCP id is Settings -> MCP's, not this sheet's"
        );
        assert_eq!(
            server_rows.len(),
            4 + 2,
            "two surface rows join the four axis rows"
        );

        // The decision row: on only when the caller proved it can run,
        // and its target is the stored model id.
        let decision = ComputerConfig {
            decision: Some(ComputerDecisionConfig {
                enabled: true,
                model: "gemini-decision-1".to_string(),
                threshold_pct: 85,
                vault_key: "gemini_decision".to_string(),
            }),
            ..ComputerConfig::default()
        };
        let not_ready = egress_rows(&decision, false);
        let ready = egress_rows(&decision, true);
        assert_eq!(not_ready[2].target, "gemini-decision-1");
        assert!(
            !not_ready[2].enabled,
            "switch on but no proven key: the row stays off"
        );
        assert!(ready[2].enabled, "a ready layer is on");
        // No model stored: the row exists but claims nothing.
        let no_model = ComputerConfig {
            decision: Some(ComputerDecisionConfig {
                model: "   ".to_string(),
                ..ComputerDecisionConfig::default()
            }),
            ..ComputerConfig::default()
        };
        let no_model_rows = egress_rows(&no_model, true);
        assert!(no_model_rows[2].target.is_empty());
        assert!(
            !no_model_rows[2].enabled,
            "an empty model cannot be a live decision destination"
        );
    }

    #[test]
    fn the_unattended_action_channel_is_gated_by_flight_and_the_approval_gate() {
        use kumo_proto::{ComputerConfig, ComputerFlightConfig, ComputerFlightMode};

        // Only the flights that may mutate, on the level that never asks,
        // leave the action channel open.
        for (mode, flight_on) in [
            (ComputerFlightMode::Drive, true),
            (ComputerFlightMode::Background, true),
            (ComputerFlightMode::Guide, false),
            (ComputerFlightMode::DryRun, false),
        ] {
            for (level, asks) in [
                (ComputerPermissionLevel::AskAll, true),
                (ComputerPermissionLevel::Automatic, true),
                (ComputerPermissionLevel::Open, false),
            ] {
                let cfg = ComputerConfig {
                    permission_level: level,
                    flight: Some(ComputerFlightConfig {
                        dry_run: false,
                        mode,
                    }),
                    ..ComputerConfig::default()
                };
                let rows = egress_rows(&cfg, false);
                let action = rows.iter().find(|r| r.name == EGRESS_ACTION).unwrap();
                assert_eq!(
                    action.enabled,
                    flight_on && !asks,
                    "{mode:?} + {level:?}: only an unattended mutating flight is open"
                );
                assert_eq!(
                    action.target, SURFACE_LOCAL,
                    "the action channel names where it lands"
                );
            }
        }

        // A legacy dry_run row (no written mode) reads Deneme: the sheet
        // must not show an open action channel for a plan-only bot.
        let legacy = ComputerConfig {
            flight: Some(ComputerFlightConfig {
                dry_run: true,
                ..Default::default()
            }),
            ..ComputerConfig::default()
        };
        let legacy_rows = egress_rows(&legacy, false);
        assert!(
            !legacy_rows[3].enabled,
            "a plan-only row cannot act, so the channel is off"
        );
    }
}
