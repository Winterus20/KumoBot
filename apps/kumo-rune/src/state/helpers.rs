//! Pure free helpers shared across the state impl modules: avatar
//! pose edges, form keys, DTO conversion, Turkish date/time labels,
//! model search/price/capability suffixes, wall-clock stamps, demo data.

use super::*;

/// Done pulse edge: a busy look (Thinking/Working) settling into Idle
/// stamps the 4 s Done window in tick_live_avatars.
pub fn avatar_done_pulse(prev: Option<AvatarState>, computed: AvatarState) -> bool {
    computed == AvatarState::Idle
        && matches!(
            prev,
            Some(AvatarState::Thinking) | Some(AvatarState::Working)
        )
}

/// Pose equality at epsilon: every rendered field within 1e-3 counts as
/// unchanged (idle-stop for the poll tick).
pub fn pose_changed(a: &crate::avatar::motion::Pose, b: &crate::avatar::motion::Pose) -> bool {
    const EPS: f32 = 1e-3;
    (a.gaze_x - b.gaze_x).abs() > EPS
        || (a.gaze_y - b.gaze_y).abs() > EPS
        || (a.blink - b.blink).abs() > EPS
        || (a.squint_l - b.squint_l).abs() > EPS
        || (a.squint_r - b.squint_r).abs() > EPS
        || (a.eyes.arc - b.eyes.arc).abs() > EPS
        || (a.eyes.slit - b.eyes.slit).abs() > EPS
        || (a.dots - b.dots).abs() > EPS
        || (a.bang - b.bang).abs() > EPS
        || (a.mouth - b.mouth).abs() > EPS
        || (a.lift - b.lift).abs() > EPS
        || (a.ribbon_working - b.ribbon_working).abs() > EPS
        || (a.ribbon_done - b.ribbon_done).abs() > EPS
        || (a.squash - b.squash).abs() > EPS
        || (a.hop_dy - b.hop_dy).abs() > EPS
        || (a.sparkle - b.sparkle).abs() > EPS
}

/// State key for one SDUI form field edit: `{panel_id}:{field_name}`.
pub fn panel_form_key(panel_id: &str, field_name: &str) -> String {
    format!("{panel_id}:{field_name}")
}

pub(super) fn collect_form_defaults(
    panel_id: &str,
    blocks: &[UiBlock],
    out: &mut Vec<(String, String)>,
) {
    for block in blocks {
        match block {
            UiBlock::Card { children, .. } => collect_form_defaults(panel_id, children, out),
            UiBlock::Form { fields, .. } => {
                for field in fields {
                    out.push((
                        panel_form_key(panel_id, &field.name),
                        field.default_value.clone().unwrap_or_default(),
                    ));
                }
            }
            _ => {}
        }
    }
}

/// Extracts the plain reasoning text from a thought tool call's JSON
/// arguments (`{"summary": "..."}`); falls back to the raw target.
pub(super) fn thought_summary(target: &str) -> String {
    serde_json::from_str::<serde_json::Value>(target)
        .ok()
        .and_then(|v| {
            v.get("summary")
                .and_then(|s| s.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| target.to_string())
}

pub(super) fn dto_to_msg(d: MessageDto) -> ChatMsg {
    // Segment order for a stored message: the tool calls in their recorded
    // order (consecutive thoughts fold into one Thinking segment), then the
    // message text as the final Text segment. Stored rows carry no finer
    // interleaving between text and tool calls, so the historical order is
    // approximate by construction: thinking and tools first, text last.
    let join_fragment = |cur: &mut String, frag: &str| {
        if !cur.is_empty() && !cur.ends_with(' ') && !frag.starts_with(' ') {
            cur.push(' ');
        }
        cur.push_str(frag);
    };
    let mut segments: Vec<MsgSegment> = Vec::new();
    let mut tools: Vec<ToolLine> = Vec::new();
    for t in &d.tool_calls {
        if t.name == "thought" {
            let frag = thought_summary(&t.arguments.to_string());
            match segments.last_mut() {
                Some(MsgSegment::Thinking(cur)) => {
                    join_fragment(cur, &frag);
                    match tools.last_mut() {
                        Some(last) if last.name == "thought" => {
                            join_fragment(&mut last.output, &frag)
                        }
                        _ => tools.push(ToolLine {
                            name: "thought".to_string(),
                            target: String::new(),
                            output: frag,
                            is_error: false,
                            done: true,
                        }),
                    }
                }
                _ => {
                    segments.push(MsgSegment::Thinking(frag.clone()));
                    tools.push(ToolLine {
                        name: "thought".to_string(),
                        target: String::new(),
                        output: frag,
                        is_error: false,
                        done: true,
                    });
                }
            }
        } else {
            let line = ToolLine {
                name: t.name.clone(),
                target: t.arguments.to_string(),
                output: String::new(),
                is_error: false,
                done: true,
            };
            segments.push(MsgSegment::Tool(line.clone()));
            tools.push(line);
        }
    }
    if !d.content_text.is_empty() {
        segments.push(MsgSegment::Text(d.content_text.clone()));
    }
    ChatMsg {
        id: d.id.clone(),
        bot_id: d.bot_id.clone(),
        role: d.role,
        text: d.content_text.clone(),
        streaming: false,
        turn_id: None,
        tools,
        worked_secs: None,
        summary: None,
        attachments: d.attachments.clone(),
        segments,
        created_at: d.created_at.clone(),
        send_error: None,
    }
}

/// Day separator label in Turkish locale (design/spec.md:166: date formats
/// are produced with the Turkish locale, never a fixed ISO pattern).
/// "2026-12-10T16:19:00" -> "10 Aralık 2026"; unparsable input falls back
/// to the raw first 10 characters.
pub fn day_label(ts: &str) -> String {
    const AY_ADLARI: [&str; 12] = [
        "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim",
        "Kasım", "Aralık",
    ];
    let raw = ts.get(..10).unwrap_or("");
    let mut parts = raw.split('-');
    let (y, m, d) = (parts.next(), parts.next(), parts.next());
    match (y, m, d) {
        (Some(y), Some(m), Some(d)) if m.len() == 2 && d.len() == 2 => {
            // Turkish style drops the leading zero on the day: "9 Aralık 2026".
            match (m.parse::<usize>(), d.parse::<u32>()) {
                (Ok(mi), Ok(dn)) if (1..=12).contains(&mi) => {
                    format!("{dn} {} {y}", AY_ADLARI[mi - 1])
                }
                _ => raw.to_string(),
            }
        }
        _ => raw.to_string(),
    }
}

pub fn time_label(ts: &str) -> String {
    if ts.len() >= 16 {
        ts.get(11..16).unwrap_or("").to_string()
    } else {
        String::new()
    }
}

fn format_micro_price(micro: u64) -> String {
    // Four decimals (1/10000 USD) with trailing zeros trimmed to at
    // least two: sub-cent prices stay honest ($0.005) instead of
    // rounding down to $0.00.
    let hund = (micro + 50) / 100;
    let whole = hund / 10_000;
    let mut frac = format!("{:04}", hund % 10_000);
    while frac.len() > 2 && frac.ends_with('0') {
        frac.pop();
    }
    format!("${whole}.{frac}")
}

/// Price suffix for a model row (" · $1.50/$6.00"), empty when the
/// endpoint reported no pricing — prices are never estimated.
/// Shared model-search matcher for the header menu and the provider
/// card: id + display_name case-insensitive substring, plus an alias
/// pass where separators are ignored ("gpt5" finds "gpt-5"). An empty
/// query matches everything.
/// Turkish-aware case fold for search: locale-insensitive lowercasing maps
/// dotted capital I to i+combining-dot and ASCII I to i, neither of which
/// meets its Turkish counterpart ("I" never finds a model starting with a
/// dotless i, a dotted-capital query never finds a plain i). Fold first.
pub fn fold_tr(s: &str) -> String {
    // The whole i-family (I, dotted capital, dotless small, plain i) folds
    // to plain i: model ids and provider brands mix ASCII and Turkish
    // casing, and strict Turkish folding would make "openai" miss "OpenAI"
    // while "I" misses a dotless-i model. Search correctness here means
    // never missing, occasionally over-matching.
    s.chars()
        .flat_map(|c| match c {
            'İ' | 'I' | 'ı' => vec!['i'],
            _ => c.to_lowercase().collect::<Vec<_>>(),
        })
        .collect()
}

pub fn model_search_matches(model_id: &str, display_name: Option<&str>, query: &str) -> bool {
    let query = fold_tr(query.trim());
    if query.is_empty() {
        return true;
    }
    if fold_tr(model_id).contains(&query) {
        return true;
    }
    if display_name.is_some_and(|n| fold_tr(n).contains(&query)) {
        return true;
    }
    let norm = |s: &str| {
        fold_tr(s)
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let q = norm(&query);
    !q.is_empty() && norm(model_id).contains(&q)
}

/// Alphanumeric-only folded text: the alias pass of the search matcher
/// ("gpt5" finds "gpt-5"), computed once per model instead of per query.
pub fn normalized_search_text(s: &str) -> String {
    fold_tr(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Allocation-free search over texts folded once at projection build:
/// `folded_id`, `folded_display` and `folded_norm_id` are the model's
/// folded id, folded display name and normalized (alias) id;
/// `folded_query` / `folded_norm_query` are the query folded the same
/// way. Mirrors `model_search_matches` exactly — the alias pass still
/// only re-checks the id, never the display name.
pub fn model_search_matches_folded(
    folded_id: &str,
    folded_display: Option<&str>,
    folded_norm_id: &str,
    folded_query: &str,
    folded_norm_query: &str,
) -> bool {
    if folded_query.is_empty() {
        return true;
    }
    if folded_id.contains(folded_query) {
        return true;
    }
    if folded_display.is_some_and(|name| name.contains(folded_query)) {
        return true;
    }
    !folded_norm_query.is_empty() && folded_norm_id.contains(folded_norm_query)
}

fn pretty_model_words(raw: &str) -> String {
    raw.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let lower = w.to_lowercase();
            match lower.as_str() {
                "opencode" => "OpenCode".to_string(),
                "openai" => "OpenAI".to_string(),
                "xai" => "xAI".to_string(),
                "gpt" => "GPT".to_string(),
                "api" => "API".to_string(),
                _ => {
                    let mut chars = lower.chars();
                    match chars.next() {
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                        None => String::new(),
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Human label for a raw provider/model id ("opencode/muse-ember-1.1-free"
/// -> "OpenCode · Muse Ember 1.1 Free"), the way rival apps name the
/// choice while the raw id stays the row identity.
pub fn human_model_label(model: &str) -> String {
    match model.split_once('/') {
        Some((provider, rest)) if !provider.is_empty() && !rest.is_empty() => {
            format!(
                "{} · {}",
                pretty_model_words(provider),
                pretty_model_words(rest)
            )
        }
        _ => pretty_model_words(model),
    }
}

/// Name fallback for a row with no catalog record (a pinned or recent id
/// the endpoint no longer lists, or a hand-added model): the prettified
/// model part alone, because the metadata line carries the provider.
pub fn human_model_name(model: &str) -> String {
    let rest = model
        .rsplit_once('/')
        .map(|(_, rest)| rest)
        .filter(|rest| !rest.is_empty())
        .unwrap_or(model);
    pretty_model_words(rest)
}

/// Primary line of a picker row: the catalog display name when it says
/// more than the raw id, the humanized id otherwise. Pure over the
/// already-resolved record (projection build), no state scans.
pub fn model_row_primary(info: Option<&ProviderModelInfo>, model_id: &str) -> String {
    match info {
        Some(m) => m
            .display_name
            .clone()
            .filter(|name| name != &m.id)
            .unwrap_or_else(|| human_model_name(&m.id)),
        None => human_model_name(model_id),
    }
}

/// Quiet second line of a picker row: what the choice carries. The
/// provider leads it only outside its own group (pinned/recents rows),
/// where the group head does not already say it. Empty when nothing is
/// known — the row is one line then.
pub fn model_row_meta(info: Option<&ProviderModelInfo>, provider: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(label) = provider.map(str::trim).filter(|label| !label.is_empty()) {
        parts.push(label.to_string());
    }
    if let Some(info) = info {
        if info.is_free {
            parts.push("ücretsiz".to_string());
        }
        for segment in [
            model_context_label(info),
            model_price_label(info),
            model_capability_label(info),
        ] {
            if !segment.is_empty() {
                parts.push(segment);
            }
        }
    }
    parts.join(" · ")
}

pub fn model_price_label(info: &ProviderModelInfo) -> String {
    let cell = |value: Option<u64>| match value {
        Some(v) => format_micro_price(v),
        // An unreported side stays an ellipsis: prices are never estimated.
        None => "…".to_string(),
    };
    match (
        info.price_input_micro_per_mtok,
        info.price_output_micro_per_mtok,
    ) {
        (None, None) => String::new(),
        (input, output) => format!("{}/{}/MTok", cell(input), cell(output)),
    }
}

/// Price suffix for the single-line pickers, empty when the endpoint
/// reported no pricing.
pub fn model_price_suffix(info: &ProviderModelInfo) -> String {
    let label = model_price_label(info);
    if label.is_empty() {
        String::new()
    } else {
        format!(" · {label}")
    }
}

/// Context-window label for a picker's metadata line ("400k bağlam"),
/// empty when the endpoint reported none.
pub fn model_context_label(info: &ProviderModelInfo) -> String {
    match info.context_window {
        Some(w) if w >= 1000 => format!("{}k bağlam", w / 1000),
        Some(w) if w > 0 => format!("{w} bağlam"),
        _ => String::new(),
    }
}

/// Context-window suffix for a model row (" · 400k"), empty when the
/// endpoint reported none. Shared by the header menu, provider card
/// and bot panel so context is visible in every picker.
pub fn model_context_suffix(info: &ProviderModelInfo) -> String {
    match info.context_window {
        Some(w) if w >= 1000 => format!(" · {}k", w / 1000),
        Some(w) if w > 0 => format!(" · {w}"),
        _ => String::new(),
    }
}

/// Capability label for a row ("görüntü · araç"), empty when the
/// endpoint reported nothing.
pub fn model_capability_label(info: &ProviderModelInfo) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if info.supports_vision == Some(true) {
        parts.push("görüntü");
    }
    if info.supports_tools == Some(true) {
        parts.push("araç");
    }
    if info.supports_reasoning || !info.supported_efforts.is_empty() {
        parts.push("düşünme");
    }
    parts.join(" · ")
}

/// Capability suffix for a model row, empty when nothing is reported.
pub fn model_capability_suffix(info: &ProviderModelInfo) -> String {
    let label = model_capability_label(info);
    if label.is_empty() {
        String::new()
    } else {
        format!(" · {label}")
    }
}

/// Wall clock in epoch milliseconds: the model-cache staleness stamp. Same
/// clock on both targets (native chrono, wasm Date.now) so a cache written on
/// one build is read the same way by the other.
pub(super) fn epoch_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Utc::now().timestamp_millis().max(0) as u64
    }
}

pub(super) fn now_hhmm() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let iso = js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default();
        iso.get(11..16).unwrap_or_default().to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Local::now().format("%H:%M").to_string()
    }
}

pub(super) fn now_stamp() -> String {
    // Optimistic local rows must carry a real stamp: the timeline groups
    // and sorts by `created_at`, and server history uses UTC RFC3339, so
    // mint the same shape here. The old fixed demo stamp grouped every
    // live message under the demo day.
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        chrono::Utc::now().to_rfc3339()
    }
}

pub(super) fn demo_bot(id: &str, name: &str, primary: bool) -> BotProfile {
    BotProfile {
        id: id.to_string(),
        name: name.to_string(),
        role: BotRole::Primary,
        provider: ProviderKind::OpenAiCompat,
        model: "demo-model".to_string(),
        base_url: None,
        provider_config: None,
        system_prompt: String::new(),
        is_primary: primary,
        enabled_plugins: Vec::new(),
        max_delegation_depth: 1,
        appearance: BotAppearance {
            body_id: "cloud".to_string(),
            hue: None,
            custom_color: None,
            mood: None,
            image_data_url: None,
        },
        computer: Default::default(),
        created_at: "2026-12-09T09:00:00".to_string(),
        updated_at: "2026-12-09T09:12:00".to_string(),
    }
}

/// Demo SDUI panel covering all eight UiBlock variants (task-28), for
/// headless snapshots of the Panels tab. Not product data.
pub(super) fn demo_panel() -> UiPanel {
    UiPanel {
        id: "demo-panel".to_string(),
        plugin_id: "demo".to_string(),
        title: "Örnek Panel".to_string(),
        updated_at: "2026-12-10T00:20:00".to_string(),
        blocks: vec![
            UiBlock::Card {
                title: "Genel Bakış".to_string(),
                subtitle: Some("SDUI demo içeriği".to_string()),
                children: vec![
                    UiBlock::Stat {
                        label: "Aktif görev".to_string(),
                        value: "12".to_string(),
                        hint: Some("bugün".to_string()),
                        tone: Some(UiBadgeTone::Success),
                    },
                    UiBlock::Badge {
                        label: "Hazır".to_string(),
                        tone: UiBadgeTone::Success,
                    },
                    UiBlock::Markdown {
                        content: "**Kalın** metin ve liste:\n\n- elma\n- armut".to_string(),
                    },
                ],
            },
            UiBlock::List {
                items: vec!["Birinci madde".to_string(), "İkinci madde".to_string()],
                ordered: true,
            },
            UiBlock::Table {
                headers: vec!["Konu".to_string(), "Durum".to_string()],
                rows: vec![
                    vec!["Rapor".to_string(), "Tamam".to_string()],
                    vec!["Yedek".to_string(), "Bekliyor".to_string()],
                ],
            },
            UiBlock::Form {
                action_id: "demo_save".to_string(),
                submit_label: "Kaydet".to_string(),
                fields: vec![
                    UiFormField {
                        name: "title".to_string(),
                        label: "Başlık".to_string(),
                        field_type: "text".to_string(),
                        placeholder: Some("Başlık yazın".to_string()),
                        default_value: Some("Demo başlık".to_string()),
                        required: true,
                        options: Vec::new(),
                    },
                    UiFormField {
                        name: "kind".to_string(),
                        label: "Tür".to_string(),
                        field_type: "select".to_string(),
                        placeholder: None,
                        default_value: None,
                        required: false,
                        options: vec!["Günlük".to_string(), "Önemli".to_string()],
                    },
                ],
            },
            UiBlock::Button {
                action_id: "demo_refresh".to_string(),
                label: "Yenile".to_string(),
                tone: Some(UiBadgeTone::Info),
                payload: Some(serde_json::json!({"src": "demo"})),
            },
        ],
    }
}
