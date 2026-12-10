//! Bot tab (right panel, tab 0): the selected bot's autosave form --
//! Profil, Sağlayıcı+Model, Gelişmiş (provider-kind provider_config),
//! Sistem promptu, Eklentiler, Delegasyon derinliği, Görünüm (embedded
//! gorunum_editoru section) and the Tehlikeli bölge delete flow.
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
use rune_kit::{Button, ButtonVariant, Divider, Kit, Switch, TextArea, TextInput};

use crate::gorunum_editoru;
use crate::icons;
use crate::state::AppState;
use crate::theme::{hit, radius, ts, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH, UiTheme};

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

fn section_header(title: &str, desc: &str, theme: &UiTheme) -> El {
    col()
        .gap(2.0)
        .child(text(title.to_string()).font(ts::TITLE).color(theme.text))
        .child(
            text(desc.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        )
}

fn field_label(label: &str, theme: &UiTheme) -> El {
    text(label.to_string())
        .font(ts::LABEL)
        .color(theme.text_secondary)
}

fn field_shell(key: &str, theme: &UiTheme, input: El) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .h(hit::SM)
        .px(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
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
    row()
        .key(key.to_string())
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(label.to_string()).font(ts::LABEL).color(theme.text))
                .child(
                    text(desc.to_string())
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        )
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
fn chip(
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
        theme.accent
    } else {
        theme.text_secondary
    };
    let border = if selected { theme.accent } else { theme.border };
    el()
        .key(key)
        .role("button")
        .label(label.to_string())
        .focusable(true)
        .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
        .h(30.0)
        .px(10.0)
        .radius(radius::ROW)
        .fill(fill)
        .border(1.0, border)
        .center()
        .on_press(on_press)
        .child(text(label.to_string()).font(ts::LABEL).color(ink).truncate())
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
        .gap(12.0)
        .child(section_header(
            "Profil",
            "Ad, rol ve birincil bot anahtarı. Değişiklikler anında kaydedilir.",
            theme,
        ))
        .child(text_field(s, kit, theme, bot_id, "name", "Ad", "Bot adı"));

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
    // routes through bot_edit_commit("primary") -> SetPrimaryBot.
    let is_primary = profile.is_primary;
    out = out.child(switch_row(
        "bot-primary",
        "Birincil bot",
        if is_primary {
            "Bu bot birincil; anahtar kilitli."
        } else {
            "Bu botu birincil yapar."
        },
        SwitchRowState { checked: is_primary, disabled: is_primary },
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

fn provider_section(s: &AppState, kit: &Kit, theme: &UiTheme, bot_id: &str) -> El {
    let mut out = col()
        .key("bot-provider")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Sağlayıcı",
            "Sağlayıcı ve model seçimi. Model listesi yüklenemezse serbest metin kullanın.",
            theme,
        ));

    // Provider picker: catalog rows when loaded (kind + ACP preset come
    // from the entry), ProviderKind chips as the honest fallback.
    let mut picker = col().key("bot-provider-picker").w_full().gap(6.0);
    if s.providers.is_empty() {
        let kinds = [
            ProviderKind::OpenAiCompat,
            ProviderKind::Anthropic,
            ProviderKind::TokenHarbor,
            ProviderKind::AcpExternal,
            ProviderKind::CopilotSdk,
        ];
        for (ri, chunk) in kinds.chunks(2).enumerate() {
            let mut r = row()
                .key(format!("bot-provider-kind-row-{ri}"))
                .w_full()
                .gap(6.0);
            for kind in chunk {
                let kind = *kind;
                let selected = s.bot_edit.provider == kind;
                let preset = if kind == ProviderKind::AcpExternal {
                    s.bot_edit.acp_preset
                } else {
                    None
                };
                r = r.child(chip(
                    format!("bot-provider-kind-{kind:?}"),
                    provider_kind_label(kind),
                    selected,
                    theme,
                    move |st: &mut AppState| select_provider(st, kind, preset),
                ));
            }
            picker = picker.child(r);
        }
    } else {
        for entry in &s.providers {
            let selected =
                s.bot_edit.provider == entry.provider && s.bot_edit.acp_preset == entry.acp_preset;
            let (kind, preset, label) = (entry.provider, entry.acp_preset, entry.label.clone());
            let available = entry.available;
            let fill = if selected {
                theme.selected_fill
            } else {
                theme.inset
            };
            let ink = if selected {
                theme.accent
            } else if available {
                theme.text_secondary
            } else {
                theme.text_faint
            };
            let border = if selected { theme.accent } else { theme.border };
            // Unavailable providers stay visible with the reason but take
            // no press (header-menu parity: badge + detail, no action).
            let visible_label = if available {
                label.clone()
            } else {
                match &entry.status_detail {
                    Some(detail) if !detail.is_empty() => {
                        format!("{label} · kullanılamıyor: {detail}")
                    }
                    _ => format!("{label} · kullanılamıyor"),
                }
            };
            let a11y_label = if selected {
                format!("{label}, seçili")
            } else if available {
                label.clone()
            } else {
                format!("{label}, kullanılamıyor")
            };
            let mut row_el = el()
                .key(format!("bot-provider-{}", entry.id))
                .role("button")
                .label(a11y_label)
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .w_full()
                .h(hit::SM)
                .px(10.0)
                .radius(radius::ROW)
                .fill(fill)
                .border(1.0, border)
                .center_y();
            if available {
                row_el = row_el.on_press(move |st: &mut AppState| {
                    select_provider(st, kind, preset)
                });
            }
            picker = picker.child(
                row_el.child(text(visible_label).font(ts::LABEL).color(ink).truncate()),
            );
        }
    }
    out = out.child(picker);
    if let Some(err) = error_line(s, "provider", theme) {
        out = out.child(err);
    }

    out = out.child(text_field(
        s,
        kit,
        theme,
        bot_id,
        "base_url",
        "Base URL (isteğe bağlı)",
        "https://…",
    ));
    out = out.child(text_field(
        s,
        kit,
        theme,
        bot_id,
        "model",
        "Model",
        "örn. gpt-4o-mini",
    ));

    // Model list picker (cache key bot:{bot_id}): loading busy state,
    // load failure and the free-text fallback stay visible together.
    let rail_id = format!("bot:{bot_id}");
    let busy = s.provider_busy_label(&rail_id).is_some();
    let open = s.provider_models_open.contains(&rail_id);
    let load_label = if busy {
        "Modeller yükleniyor…"
    } else if open {
        "Model listesini gizle"
    } else {
        "Modelleri yükle"
    };
    let rail_press = rail_id.clone();
    out = out.child(
        Button::new(load_label)
            .variant(ButtonVariant::Ghost)
            .disabled(busy)
            .on_press(move |st: &mut AppState| {
                if st.provider_models_open.contains(&rail_press) {
                    st.provider_models_open.remove(&rail_press);
                } else {
                    st.request_bot_models(&rail_press);
                }
            })
            .build(kit),
    );
    if let Some(err) = s.provider_errors.get(&rail_id) {
        out = out.child(
            text(err.clone())
                .key("bot-models-error")
                .font(ts::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if open {
        match s.provider_models.get(&rail_id) {
            Some(models) if !models.is_empty() => {
                let mut list = col().key("bot-models-list").w_full().gap(4.0);
                for model in models.iter() {
                    let selected = s.bot_edit.model == model.id;
                    let ink = if selected { theme.accent } else { theme.text };
                    let fill = if selected {
                        theme.selected_fill
                    } else {
                        theme.inset
                    };
                    let id_owned = model.id.clone();
                    let mut line = model.id.clone();
                    if let Some(name) = &model.display_name {
                        line.push_str(&format!(" · {name}"));
                    }
                    if model.is_free {
                        line.push_str(" · ücretsiz");
                    }
                    line.push_str(&crate::state::model_price_suffix(model));
                    line.push_str(&crate::state::model_capability_suffix(model));
                    list = list.child(
                        el()
                            .key(format!("bot-model-{}", model.id))
                            .role("button")
                            .label(if selected {
                                format!("{}, seçili", model.id)
                            } else {
                                model.id.clone()
                            })
                            .focusable(true)
                            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                            .w_full()
                            .h(hit::SM)
                            .px(10.0)
                            .radius(radius::ROW)
                            .fill(fill)
                            .center_y()
                            .on_press(move |st: &mut AppState| {
                                st.bot_edit.model = id_owned.clone();
                                // Keep the bridge edit in step (the model
                                // field may still be the focused one, and
                                // ensure_bot_edits never overwrites it).
                                if let Some(bot) = st.selected_bot.clone() {
                                    let k = edit_key(&bot, "model");
                                    if let Some(edit) = st.form_edits.get_mut(&k) {
                                        edit.text = id_owned.clone();
                                        let end = edit.text.len();
                                        edit.anchor = end;
                                        edit.focus = end;
                                    }
                                }
                                st.bot_edit_commit("model");
                            })
                            .child(text(line).font(ts::MONO).color(ink).truncate()),
                    );
                }
                out = out.child(
                    text(format!("Modeller ({})", models.len()))
                        .font(ts::LABEL)
                        .color(theme.text_secondary),
                );
                out = out.child(list);
            }
            Some(_) => {
                out = out.child(
                    text("Model bulunamadı; yukarıda serbest metin kullanın.")
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                );
            }
            None if !busy => {
                out = out.child(
                    text("Model listesi yüklenemedi; yukarıda serbest metin kullanın.")
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                );
            }
            None => {}
        }
    }
    // Dynamic effort chips for the drafted model (all providers, not
    // only ACP): cached supported levels, pick saves immediately. The
    // ACP free-text field in Gelişmiş stays for agent-specific values.
    if let Some(choices) = s.draft_effort_choices() {
        let mut seg = col()
            .key("bot-effort")
            .w_full()
            .gap(6.0)
            .child(field_label("Efor", theme));
        for (row_idx, chunk) in choices.supported.chunks(3).enumerate() {
            let mut chip_row = row()
                .key(format!("bot-effort-row-{row_idx}"))
                .w_full()
                .gap(6.0);
            for level in chunk {
                let selected = choices.selected.as_deref() == Some(level.as_str());
                let level_pick = level.clone();
                chip_row = chip_row.child(chip(
                    format!("bot-effort-{level}"),
                    level.as_str(),
                    selected,
                    theme,
                    move |st: &mut AppState| {
                        st.select_draft_effort(&level_pick);
                    },
                ));
            }
            seg = seg.child(chip_row);
        }
        out = out.child(seg);
    }
    out
}

fn advanced_section(s: &AppState, kit: &Kit, theme: &UiTheme, bot_id: &str) -> El {
    let open = s.bot_edit.advanced_open;
    let mut out = col()
        .key("bot-advanced")
        .w_full()
        .gap(12.0)
        .child(
            el()
                .key("bot-advanced-toggle")
                .role("button")
                .label("Gelişmiş")
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .w_full()
                .h(36.0)
                .radius(radius::ROW)
                .center_y()
                .on_press(|st: &mut AppState| {
                    st.bot_edit.advanced_open = !st.bot_edit.advanced_open;
                })
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .gap(2.0)
                                .child(text("Gelişmiş").font(ts::TITLE).color(theme.text))
                                .child(
                                    text("Sağlayıcıya özel bağlantı ve ACP alanları.")
                                        .font(ts::LABEL)
                                        .color(theme.text_secondary),
                                ),
                        )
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
                ),
        );

    if let Some(err) = error_line(s, "provider_config", theme) {
        out = out.child(err);
    }
    if !open {
        return out;
    }

    let provider = s.bot_edit.provider;
    let mut any = false;

    if provider == ProviderKind::TokenHarbor {
        any = true;
        let mut seg = row().key("bot-wire-row").w_full().gap(6.0);
        let options: [(Option<WireProtocol>, &str, &str); 3] = [
            (None, "wire-none", "Otomatik"),
            (Some(WireProtocol::OpenAi), "wire-openai", "OpenAI"),
            (Some(WireProtocol::Anthropic), "wire-anthropic", "Anthropic"),
        ];
        for (value, key, label) in options {
            let selected = s.bot_edit.wire_protocol == value;
            seg = seg.child(chip(
                format!("bot-{key}"),
                label,
                selected,
                theme,
                move |st: &mut AppState| {
                    st.bot_edit.wire_protocol = value;
                    st.commit_provider_config();
                },
            ));
        }
        out = out.child(
            col()
                .key("bot-wire-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Wire protokolü", theme))
                .child(seg),
        );
    }

    if provider == ProviderKind::AcpExternal {
        any = true;
        let mut seg = row().key("bot-acp-preset-row").w_full().gap(6.0);
        let options: [(Option<AcpPreset>, &str, &str); 4] = [
            (None, "preset-none", "Otomatik"),
            (Some(AcpPreset::OpenCode), "preset-opencode", "OpenCode"),
            (Some(AcpPreset::Antigravity), "preset-antigravity", "Antigravity"),
            (Some(AcpPreset::Custom), "preset-custom", "Özel"),
        ];
        for (value, key, label) in options {
            let selected = s.bot_edit.acp_preset == value;
            seg = seg.child(chip(
                format!("bot-{key}"),
                label,
                selected,
                theme,
                move |st: &mut AppState| {
                    st.bot_edit.acp_preset = value;
                    st.commit_provider_config();
                },
            ));
        }
        out = out.child(
            col()
                .key("bot-acp-preset-field")
                .w_full()
                .gap(6.0)
                .child(field_label("ACP ön ayarı", theme))
                .child(seg),
        );
        out = out.child(text_field(s, kit, theme, bot_id, "acp_command", "Komut", "örn. opencode"));
        out = out.child(text_field(
            s,
            kit,
            theme,
            bot_id,
            "acp_args_text",
            "Argümanlar",
            "virgülle ayırın, örn. --foo, bar",
        ));
        out = out.child(text_field(s, kit, theme, bot_id, "acp_agent", "Ajan", "örn. build"));
        out = out.child(text_field(s, kit, theme, bot_id, "acp_effort", "Efor", "örn. high"));
        out = out.child(switch_row(
            "bot-acp-sandbox",
            "Kum havuzu (sandbox)",
            "ACP ajanı kum havuzunda çalışır.",
            SwitchRowState { checked: s.bot_edit.acp_sandbox, disabled: false },
            kit,
            theme,
            |st: &mut AppState| {
                st.bot_edit.acp_sandbox = !st.bot_edit.acp_sandbox;
                st.commit_provider_config();
            },
        ));
        out = out.child(text_field(
            s,
            kit,
            theme,
            bot_id,
            "working_dir",
            "Çalışma dizini",
            "örn. C:\\projeler\\demo",
        ));
    }

    if !any {
        out = out.child(
            text("Bu sağlayıcı için gelişmiş alan yok.")
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
    }
    out
}

fn system_prompt_section(s: &AppState, kit: &Kit, theme: &UiTheme, bot_id: &str) -> El {
    let field = "system_prompt";
    let key = edit_key(bot_id, field);
    let mut area = match s.form_edits.get(&key) {
        Some(edit) => {
            let k = key.clone();
            TextArea::new(edit).on_edit_opt(move |st: &mut AppState| st.form_edits.get_mut(&k))
        }
        None => TextArea::new(&TextEdit::new(s.bot_edit.system_prompt.clone())),
    };
    let change_key = key.clone();
    area = area
        .width(None)
        .rows(4)
        .auto_grow(4, 10)
        .label("Sistem promptu")
        .placeholder("Bu bot için sistem promptu…")
        .return_inserts_newline(true)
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
    let mut out = col()
        .key("bot-system-prompt")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Sistem promptu",
            "Botun kalıcı talimatı. Yazma durunca veya alandan çıkınca kaydedilir.",
            theme,
        ))
        .child(area.build(kit).key("bot-input-system_prompt"));
    if let Some(err) = error_line(s, field, theme) {
        out = out.child(err);
    }
    out
}

fn plugins_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col()
        .key("bot-plugins")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Eklentiler",
            "Kurulu eklentiler bot başına açılıp kapatılır; değişiklik anında kaydedilir.",
            theme,
        ));
    if let Some(err) = error_line(s, "plugins", theme) {
        out = out.child(err);
    }
    if s.plugins.is_empty() {
        out = out.child(
            text(if s.plugins_loading {
                "Eklenti listesi yükleniyor…"
            } else {
                "Kurulu eklenti yok."
            })
            .font(ts::LABEL)
            .color(theme.text_secondary),
        );
    }
    for plugin in &s.plugins {
        let enabled = s.bot_edit.enabled_plugins.contains(&plugin.id);
        let pid = plugin.id.clone();
        out = out.child(switch_row(
            &format!("bot-plugin-{}", plugin.id),
            &plugin.name,
            &plugin.id,
            SwitchRowState { checked: enabled, disabled: false },
            kit,
            theme,
            move |st: &mut AppState| {
                if enabled {
                    st.bot_edit.enabled_plugins.retain(|p| p != &pid);
                } else if !st.bot_edit.enabled_plugins.contains(&pid) {
                    st.bot_edit.enabled_plugins.push(pid.clone());
                }
                st.bot_edit_commit("plugins");
            },
        ));
    }
    if s.plugins.is_empty() {
        out = out.child(
            Button::new("Yenile")
                .variant(ButtonVariant::Ghost)
                .on_press(|st: &mut AppState| st.refresh_plugins())
                .build(kit),
        );
    }
    out
}

fn delegation_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let depth = s.bot_edit.max_delegation_depth;
    let mut out = col()
        .key("bot-delegation")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Delegasyon derinliği",
            "Bu bot alt botlara kaç seviye delege edebilir (0–8).",
            theme,
        ))
        .child(
            row()
                .key("bot-delegation-stepper")
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    Button::new("−")
                        .variant(ButtonVariant::Ghost)
                        .disabled(depth == 0)
                        .on_press(|st: &mut AppState| {
                            let next = st.bot_edit.max_delegation_depth.saturating_sub(1).min(8);
                            st.bot_edit.max_delegation_depth = next;
                            st.bot_edit_commit("delegation");
                        })
                        .build(kit),
                )
                .child(
                    el()
                        .key("bot-delegation-value")
                        .grow(1.0)
                        .center()
                        .child(text(format!("{depth}")).font(ts::TITLE).color(theme.text)),
                )
                .child(
                    Button::new("+")
                        .variant(ButtonVariant::Ghost)
                        .disabled(depth >= 8)
                        .on_press(|st: &mut AppState| {
                            let next = (st.bot_edit.max_delegation_depth + 1).min(8);
                            st.bot_edit.max_delegation_depth = next;
                            st.bot_edit_commit("delegation");
                        })
                        .build(kit),
                ),
        );
    if let Some(err) = error_line(s, "delegation", theme) {
        out = out.child(err);
    }
    out
}

fn appearance_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    col()
        .key("bot-appearance")
        .w_full()
        .gap(12.0)
        .child(section_header(
            "Görünüm",
            "Avatar, renk ve fotoğraf; seçimler anında kaydedilir.",
            theme,
        ))
        .child(gorunum_editoru::render_section(s, kit, theme))
}

fn danger_section(s: &AppState, kit: &Kit, theme: &UiTheme, profile: &BotProfile) -> El {
    let mut out = col()
        .key("bot-danger")
        .w_full()
        .gap(10.0)
        .child(text("Tehlikeli bölge").font(ts::TITLE).color(theme.danger));
    if let Some(err) = error_line(s, "delete", theme) {
        out = out.child(err);
    }
    let inflight = s.bot_delete_inflight;
    if profile.is_primary {
        // The server refuses primary deletion (409); keep the affordance
        // visible but disabled with its reason, instead of hiding it.
        out = out
            .child(
                text("Birincil bot silinemez.")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            )
            .child(
                Button::new(if inflight { "Siliniyor…" } else { "Sil botu" })
                    .variant(ButtonVariant::Danger)
                    .disabled(true)
                    .build(kit),
            );
        return out;
    }
    if !s.bot_edit.delete_confirm {
        out = out.child(
            Button::new(if inflight { "Siliniyor…" } else { "Sil botu" })
                .variant(ButtonVariant::Danger)
                .disabled(inflight)
                .on_press(|st: &mut AppState| {
                    st.bot_edit.delete_confirm = true;
                    st.bot_edit.delete_complete = false;
                })
                .build(kit),
        );
        return out;
    }
    // Two-step confirm. The explanation follows the armed mode:
    // arşiv (default) keeps history archived; Tamamen sil arms the
    // complete mode first (delete_complete), a second press fires it.
    let complete_armed = s.bot_edit.delete_complete;
    out = out.child(
        text(if complete_armed {
            "Bu bot ve geçmişi kalıcı silinecek."
        } else {
            "Bu botun geçmişi arşivlenecek."
        })
        .font(ts::LABEL)
        .color(theme.danger)
        .wrap(),
    );
    let complete_btn = if complete_armed {
        Button::new("Tamamen sil")
            .variant(ButtonVariant::Danger)
            .disabled(inflight)
            .on_press(|st: &mut AppState| {
                st.bot_edit.delete_confirm = false;
                st.bot_edit.delete_complete = false;
                st.request_bot_delete(BotDeleteMode::Complete);
            })
            .build(kit)
    } else {
        Button::new("Tamamen sil")
            .variant(ButtonVariant::Danger)
            .disabled(inflight)
            .on_press(|st: &mut AppState| {
                st.bot_edit.delete_complete = true;
            })
            .build(kit)
    };
    out.child(
        row()
            .key("bot-delete-confirm")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                Button::new("Arşivleyerek sil")
                    .variant(ButtonVariant::Submit)
                    .disabled(inflight)
                    .on_press(|st: &mut AppState| {
                        st.bot_edit.delete_confirm = false;
                        st.bot_edit.delete_complete = false;
                        st.request_bot_delete(BotDeleteMode::Archive);
                    })
                    .build(kit),
            )
            .child(complete_btn)
            .child(
                Button::new("Vazgeç")
                    .variant(ButtonVariant::Ghost)
                    .disabled(inflight)
                    .on_press(|st: &mut AppState| {
                        st.bot_edit.delete_confirm = false;
                        st.bot_edit.delete_complete = false;
                    })
                    .build(kit),
            ),
    )
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut content = col()
        .key("bot-panel-content")
        .w_full()
        .gap(18.0)
        .py(4.0);
    match s.selected_bot_profile().cloned() {
        None => {
            content = content.child(
                text("Önce botlar listesinden bir bot seçin; bot ayarları seçili bot için düzenlenir.")
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
        Some(profile) => {
            let bot_id = profile.id.clone();
            content = content
                .child(profile_section(s, kit, theme, &bot_id, &profile))
                .child(provider_section(s, kit, theme, &bot_id))
                .child(advanced_section(s, kit, theme, &bot_id))
                .child(system_prompt_section(s, kit, theme, &bot_id))
                .child(plugins_section(s, kit, theme))
                .child(delegation_section(s, kit, theme))
                .child(appearance_section(s, kit, theme))
                .child(Divider::horizontal().build(kit))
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
