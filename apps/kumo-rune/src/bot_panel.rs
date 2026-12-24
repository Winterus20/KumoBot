//! Bot tab (right panel, tab 0): the selected bot's slim autosave form --
//! Profil (Ad, Rol, Birincil bot), Sistem promptu, Eklentiler (expander)
//! and the compact danger row's delete flow. The per-bot Sağlayıcı,
//! Gelişmiş and Bilgisayar sections moved to Settings (Ayarlar > Bot and
//! Ayarlar > Bilgisayar); they stay defined here and are re-exported
//! crate-wide so Settings mounts the exact same autosave sections instead
//! of duplicating them. Görünüm is not part of this form:
//! gorunum_editoru::render_section is the avatar popover body the
//! right-panel chrome mounts instead.
//! There is no Kaydet button anywhere: text fields debounce-commit
//! (~700 ms, state.rs tick_bot_edit driven by poll_app) and commit on
//! blur/Enter; selectors, toggles and the stepper commit immediately
//! through the state.rs bot_edit helpers. Field errors render under
//! their fields from bot_edit.field_errors.
//!
//! TextEdit bridge: BotEditState holds plain Strings, while rune-kit
//! TextInput/TextArea bind a TextEdit model. The per-field TextEdits
//! live in AppState::form_edits under bot:{bot_id}:{field} keys (the
//! SDUI form-field pattern; ensure_panel_form_edits only ever inserts),
//! seeded/synced by ensure_bot_edits, which poll_app calls every poll:
//! a missing edit is created from the draft string, and a non-focused
//! edit is overwritten from the draft (server echo / bot switch), while
//! the focused edit is never clobbered (on_change mirrors it into the
//! draft via bot_edit_text). Keys carry the bot id, so a bot switch
//! seeds fresh edits for the new bot.

use kumo_proto::{AcpPreset, BotDeleteMode, BotProfile, BotRole, ProviderKind, WireProtocol};
use rune::{col, el, icon, row, text, El, ScrollSpec, TextEdit};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextArea, TextInput};

use crate::icons;
use crate::mot;
use crate::state::AppState;
use crate::theme::{hit, radius, ts, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

mod computer;
mod provider;
mod sections;

// Mounted by Settings (Ayarlar > Bot / Ayarlar > Bilgisayar) on the same
// draft and commit helpers the right panel used before the slim-down.
pub(crate) use computer::computer_section;
pub(crate) use provider::{advanced_section, provider_section};
use sections::{danger_section, plugins_section, system_prompt_section};

/// Text fields mirrored between BotEditState strings and form_edits.
const TEXT_FIELDS: [&str; 9] = [
    "name",
    "model",
    "base_url",
    "system_prompt",
    "acp_command",
    "acp_args_text",
    "acp_agent",
    "acp_effort",
    "working_dir",
];

fn edit_key(bot_id: &str, field: &str) -> String {
    format!("bot:{bot_id}:{field}")
}

fn field_value(s: &AppState, field: &str) -> String {
    match field {
        "name" => s.bot_edit.name.clone(),
        "model" => s.bot_edit.model.clone(),
        "base_url" => s.bot_edit.base_url.clone(),
        "system_prompt" => s.bot_edit.system_prompt.clone(),
        "acp_command" => s.bot_edit.acp_command.clone(),
        "acp_args_text" => s.bot_edit.acp_args_text.clone(),
        "acp_agent" => s.bot_edit.acp_agent.clone(),
        "acp_effort" => s.bot_edit.acp_effort.clone(),
        "working_dir" => s.bot_edit.working_dir.clone(),
        _ => String::new(),
    }
}

/// Seed/sync the bridge TextEdits for the selected bot from the draft
/// strings. Called from poll_app (lib.rs) before the view rebuilds;
/// returns true when it changed an edit so the poll reports a change.
pub(crate) fn ensure_bot_edits(s: &mut AppState) -> bool {
    let Some(bot_id) = s.selected_bot.clone() else {
        return false;
    };
    let mut changed = false;
    for field in TEXT_FIELDS {
        let key = edit_key(&bot_id, field);
        let value = field_value(s, field);
        match s.form_edits.get_mut(&key) {
            None => {
                s.form_edits.insert(key, TextEdit::new(value));
                changed = true;
            }
            Some(edit) => {
                // The focused field's edit is the source of truth while
                // typing (on_change mirrors it into the draft); every
                // other edit follows the draft (BotUpdated echoes, bot
                // switches via the per-bot key, programmatic selects).
                if s.bot_edit.focused_field.as_deref() != Some(field) && edit.text != value {
                    edit.text = value;
                    let end = edit.text.len();
                    edit.anchor = end;
                    edit.focus = end;
                    changed = true;
                }
            }
        }
    }
    changed
}

fn section_header(title: &str, desc: Option<&str>, theme: &UiTheme) -> El {
    let mut out = col()
        .gap(3.0)
        .child(text(title.to_string()).font(ts::TITLE).color(theme.text));
    if let Some(desc) = desc.filter(|d| !d.is_empty()) {
        out = out.child(
            text(desc.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        );
    }
    out
}

/// One-level expander header (the Gelişmiş toggle pattern, generalised):
/// the title plus, when given, the current-value summary on the second
/// line — the summary stays visible while the section is closed, which
/// is what makes a closed section glanceable instead of a black box.
pub(crate) fn expander_header(
    key: &str,
    title: &str,
    summary: Option<String>,
    open: bool,
    theme: &UiTheme,
    on_toggle: impl Fn(&mut AppState) + 'static,
) -> El {
    let summary = summary.filter(|s| !s.is_empty());
    let a11y_label = match &summary {
        Some(s) => format!("{title}, {s}"),
        None => title.to_string(),
    };
    let mut texts = col()
        .grow(1.0)
        .gap(2.0)
        .child(text(title.to_string()).key(format!("{key}-title")).font(ts::TITLE).color(theme.text));
    if let Some(s) = &summary {
        texts = texts.child(
            text(s.clone())
                .key(format!("{key}-summary"))
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .truncate(),
        );
    }
    el().key(key.to_string())
        .role("button")
        .label(a11y_label)
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .w_full()
        .h(36.0)
        .radius(radius::ROW)
        .center_y()
        .on_press(on_toggle)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(texts)
                .child(
                    icon(
                        if open {
                            &icons::CHEVRON_DOWN
                        } else {
                            &icons::PLUS
                        },
                        16.0,
                    )
                    .color(theme.text_secondary),
                ),
        )
}

fn section_divider(theme: &UiTheme) -> El {
    el().w_full().h(1.0).fill(theme.separator)
}

pub(crate) fn field_label(label: &str, theme: &UiTheme) -> El {
    text(label.to_string())
        .font(ts::LABEL)
        .color(theme.text_secondary)
}

pub(crate) fn field_shell(key: &str, theme: &UiTheme, input: El) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .h(hit::SM)
        .px(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
        .center_y()
        .child(input)
}

/// The field error recorded under key, if any (danger ink, wrapped).
fn error_line(s: &AppState, key: &str, theme: &UiTheme) -> Option<El> {
    s.bot_edit.field_errors.get(key).map(|e| {
        text(e.clone())
            .key(format!("bot-error-{key}"))
            .font(ts::LABEL)
            .color(theme.danger)
            .wrap()
    })
}

struct SwitchRowState {
    checked: bool,
    disabled: bool,
}

fn switch_row(
    key: &str,
    label: &str,
    desc: &str,
    state: SwitchRowState,
    kit: &Kit,
    theme: &UiTheme,
    on_toggle: impl Fn(&mut AppState) + 'static,
) -> El {
    let SwitchRowState { checked, disabled } = state;
    // An empty description draws no second line: a control that needs no
    // sentence carries none (COPY R1).
    let mut label_col = col()
        .grow(1.0)
        .gap(2.0)
        .child(text(label.to_string()).font(ts::LABEL).color(theme.text));
    if !desc.is_empty() {
        label_col = label_col.child(
            text(desc.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        );
    }
    row()
        .key(key.to_string())
        .w_full()
        .gap(12.0)
        .center_y()
        .child(label_col)
        .child(
            Switch::new(checked)
                .label(label.to_string())
                .hide_label()
                .disabled(disabled)
                .on_toggle(on_toggle)
                .build(kit),
        )
}

/// One selectable chip (role / wire protocol / ACP preset segments).
pub(crate) fn chip(
    key: String,
    label: &str,
    selected: bool,
    theme: &UiTheme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    let fill = if selected {
        theme.selected_fill
    } else {
        theme.inset
    };
    let ink = if selected {
        theme.text
    } else {
        theme.text_secondary
    };
    let border = if selected { theme.accent } else { theme.border };
    el().key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .h(hit::SM)
        .px(12.0)
        .radius(radius::ROW)
        .fill(fill)
        .border(1.0, border)
        .hover(theme.hover_fill)
        .hover_border(if selected {
            theme.accent
        } else {
            theme.border_strong
        })
        .press_scale(0.96)
        .token_hover_motion(mot::hover(), mot::hover())
        .token_press_motion(mot::press(), mot::press())
        .center()
        .on_press(on_press)
        .child(
            text(label.to_string())
                .font(ts::LABEL)
                .color(ink)
                .truncate(),
        )
}

/// A labelled single-line text field bound to one BotEditState string:
/// typing debounces (bot_edit_text), blur/Enter commit immediately
/// (bot_edit_commit). The bridge TextEdit may be absent on the very
/// first frame before poll_app seeds it; then the field renders the
/// draft text without an accessor until the next poll.
fn text_field(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    bot_id: &str,
    field: &'static str,
    label: &str,
    placeholder: &str,
) -> El {
    let key = edit_key(bot_id, field);
    let mut input = match s.form_edits.get(&key) {
        Some(edit) => {
            let k = key.clone();
            TextInput::new(edit).on_edit_opt(move |st: &mut AppState| st.form_edits.get_mut(&k))
        }
        None => TextInput::new(&TextEdit::new(field_value(s, field))),
    };
    let change_key = key.clone();
    input = input
        .width(None)
        .plain()
        .placeholder(placeholder.to_string())
        .label(label.to_string())
        .invalid(s.bot_edit.field_errors.contains_key(field))
        .on_change(move |st: &mut AppState, _tx: &mut rune::Tx| {
            let v = st
                .form_edits
                .get(&change_key)
                .map(|e| e.text.clone())
                .unwrap_or_default();
            st.bot_edit_text(field, v);
        })
        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| st.bot_edit_commit(field))
        .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| st.bot_edit_commit(field));
    let built = input.build(kit).key(format!("bot-input-{field}"));
    let mut out = col()
        .key(format!("bot-field-{field}"))
        .w_full()
        .gap(6.0)
        .child(field_label(label, theme))
        .child(field_shell(&format!("bot-shell-{field}"), theme, built));
    if let Some(err) = error_line(s, field, theme) {
        out = out.child(err);
    }
    out
}

pub(crate) fn provider_kind_label(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::OpenAiCompat => "OpenAI uyumlu",
        ProviderKind::Anthropic => "Anthropic",
        ProviderKind::TokenHarbor => "TokenHarbor",
        ProviderKind::AcpExternal => "ACP harici",
        ProviderKind::CopilotSdk => "Copilot SDK",
        ProviderKind::CodexAppServer => "Codex uygulama sunucusu",
    }
}

fn role_label_key(role: BotRole) -> &'static str {
    match role {
        BotRole::Primary => "primary",
        BotRole::Worker => "worker",
    }
}

fn profile_section(
    s: &AppState,
    kit: &Kit,
    theme: &UiTheme,
    bot_id: &str,
    profile: &BotProfile,
) -> El {
    let mut out = col()
        .key("bot-profile")
        .w_full()
        .gap(14.0)
        .child(section_header("Profil", None, theme))
        .child(text_field(s, kit, theme, bot_id, "name", "Ad", ""));

    // Role segment (BotRole is the roster role, distinct from is_primary).
    let mut role_row = row().key("bot-role-row").w_full().gap(6.0);
    for (role, label) in [(BotRole::Primary, "Birincil"), (BotRole::Worker, "Çalışan")] {
        let selected = s.bot_edit.role == role;
        role_row = role_row.child(chip(
            format!("bot-role-{}", role_label_key(role)),
            label,
            selected,
            theme,
            move |st: &mut AppState| {
                st.bot_edit.role = role;
                st.bot_edit_commit("role");
            },
        ));
    }
    out = out.child(
        col()
            .key("bot-role-field")
            .w_full()
            .gap(6.0)
            .child(field_label("Rol", theme))
            .child(role_row),
    );
    if let Some(err) = error_line(s, "role", theme) {
        out = out.child(err);
    }

    // Primary switch: locked on the primary bot itself; turning it on
    // routes through bot_edit_commit("primary") -> SetPrimaryBot. The
    // switch's own name is enough: the locked state says why by itself.
    let is_primary = profile.is_primary;
    out = out.child(switch_row(
        "bot-primary",
        "Birincil bot",
        "",
        SwitchRowState {
            checked: is_primary,
            disabled: is_primary,
        },
        kit,
        theme,
        |st: &mut AppState| st.bot_edit_commit("primary"),
    ));
    if let Some(err) = error_line(s, "primary", theme) {
        out = out.child(err);
    }
    out
}

fn select_provider(st: &mut AppState, kind: ProviderKind, preset: Option<AcpPreset>) {
    st.bot_edit.provider = kind;
    st.bot_edit.acp_preset = preset;
    st.commit_provider_config();
    st.bot_edit_commit("provider");
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut content = col().key("bot-panel-content").w_full().gap(16.0).py(6.0);
    match s.selected_bot_profile().cloned() {
        None => {
            content = content.child(
                text("Önce bir bot seç.")
                    .key("bot-panel-empty")
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
        Some(profile) => {
            let bot_id = profile.id.clone();
            // Only the everyday identity fields and plugin switches stay
            // in the panel; provider, advanced and computer-use settings
            // live in Settings so nothing became unreachable.
            content = content
                .child(profile_section(s, kit, theme, &bot_id, &profile))
                .child(section_divider(theme))
                .child(system_prompt_section(s, kit, theme, &bot_id))
                .child(section_divider(theme))
                .child(plugins_section(s, kit, theme))
                .child(section_divider(theme))
                .child(danger_section(s, kit, theme, &profile));
        }
    }
    col()
        .key("bot-panel")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(content)
}
