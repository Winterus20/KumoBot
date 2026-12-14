use super::*;

/// Header summary of the closed Sağlayıcı expander: the selected
/// provider's catalogue label (the kind label when the catalogue has
/// no matching entry) plus the drafted model, read from the same draft
/// the fields below edit.
fn provider_summary(s: &AppState) -> String {
    let label = s
        .providers
        .iter()
        .find(|e| e.provider == s.bot_edit.provider && e.acp_preset == s.bot_edit.acp_preset)
        .map(|e| e.label.clone())
        .unwrap_or_else(|| provider_kind_label(s.bot_edit.provider).to_string());
    let model = s.bot_edit.model.trim();
    if model.is_empty() {
        label
    } else {
        format!("{label} · {model}")
    }
}

pub(super) fn provider_section(s: &AppState, kit: &Kit, theme: &UiTheme, bot_id: &str) -> El {
    let open = s.bot_edit.provider_open;
    let mut out = col()
        .key("bot-provider")
        .w_full()
        .gap(12.0)
        .child(expander_header(
            "bot-provider-toggle",
            "Sağlayıcı",
            Some(provider_summary(s)),
            open,
            theme,
            |st: &mut AppState| {
                st.bot_edit.provider_open = !st.bot_edit.provider_open;
            },
        ));
    if let Some(err) = error_line(s, "provider", theme) {
        out = out.child(err);
    }
    if !open {
        return out;
    }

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
            // The words come from the providers screen's single status
            // vocabulary (brief 3.7): next step first, reason second.
            let info = crate::providers::entry_status(s, entry);
            let hint = crate::providers::provider_step_hint(info.group);
            let visible_label = if info.group == crate::providers::ProviderGroup::Ready {
                label.clone()
            } else {
                format!("{label} — {hint}")
            };
            let a11y_label = if selected {
                format!("{label}, seçili")
            } else if available {
                label.clone()
            } else {
                format!("{label}, {hint}")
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
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .center_y();
            if available {
                row_el =
                    row_el.on_press(move |st: &mut AppState| select_provider(st, kind, preset));
            }
            let mut cell = col()
                .key(format!("bot-provider-cell-{}", entry.id))
                .w_full()
                .gap(2.0)
                .child(row_el.child(text(visible_label).font(ts::LABEL).color(ink).truncate()));
            // The row itself stays one line (name + short status tag).
            // A second descriptive line belongs only to the row whose
            // step is actually running or that failed: the busy words
            // for an installing provider, the server detail for an
            // unusable one. Every other row just wears its tag.
            let detail = match info.group {
                crate::providers::ProviderGroup::Installing => Some(info.row2.clone()),
                crate::providers::ProviderGroup::Unavailable => entry
                    .status_detail
                    .as_ref()
                    .filter(|d| !d.is_empty())
                    .cloned(),
                _ => None,
            };
            if let Some(detail) = detail.filter(|d| !d.is_empty()) {
                cell = cell.child(
                    text(detail)
                        .px(10.0)
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                );
            }
            picker = picker.child(cell);
        }
    }
    out = out.child(picker);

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
                    line.push_str(&crate::state::model_context_suffix(model));
                    line.push_str(&crate::state::model_price_suffix(model));
                    line.push_str(&crate::state::model_capability_suffix(model));
                    list = list.child(
                        el().key(format!("bot-model-{}", model.id))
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
        let mut items: Vec<(String, bool)> = Vec::new();
        if choices.selected.is_none() {
            items.push(("Varsayılan".to_string(), true));
        }
        for level in &choices.supported {
            items.push((level.clone(), false));
        }
        for (row_idx, chunk) in items.chunks(3).enumerate() {
            let mut chip_row = row()
                .key(format!("bot-effort-row-{row_idx}"))
                .w_full()
                .gap(6.0);
            for (label_text, is_default_chip) in chunk {
                let selected = if *is_default_chip {
                    choices.uses_default
                } else {
                    choices.selected.as_deref() == Some(label_text.as_str())
                };
                let level_pick = label_text.clone();
                let default_pick = *is_default_chip;
                let key = if default_pick {
                    "bot-effort-default".to_string()
                } else {
                    format!("bot-effort-{label_text}")
                };
                chip_row = chip_row.child(chip(
                    key,
                    label_text.as_str(),
                    selected,
                    theme,
                    move |st: &mut AppState| {
                        if default_pick {
                            st.select_draft_effort_default();
                        } else {
                            st.select_draft_effort(&level_pick);
                        }
                    },
                ));
            }
            seg = seg.child(chip_row);
        }
        out = out.child(seg);
    }
    out
}

/// How far a preset carries the isolated CLI profile: full separate
/// directory, a partial separation the CLI may only partly honor, or
/// no support at all (the panel then speaks the honest note instead
/// of silently staying on the shared profile).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcpIsolatedProfileSupport {
    Supported,
    Partial,
    Unsupported,
}

fn acp_isolated_profile_support(
    provider: ProviderKind,
    preset: Option<AcpPreset>,
) -> AcpIsolatedProfileSupport {
    // Non-ACP rails have no profile redirect wired into their spawn yet;
    // offering the toggle there would silently share the machine profile.
    if provider != ProviderKind::AcpExternal {
        return AcpIsolatedProfileSupport::Unsupported;
    }
    match preset {
        Some(AcpPreset::Antigravity) | Some(AcpPreset::Custom) => {
            AcpIsolatedProfileSupport::Unsupported
        }
        Some(AcpPreset::CommandCode) | Some(AcpPreset::Cursor) => {
            AcpIsolatedProfileSupport::Partial
        }
        _ => AcpIsolatedProfileSupport::Supported,
    }
}

/// Sandbox only bites on Antigravity inside the ACP block (the Codex
/// rail has no sandbox switch in this panel; its posture comes from
/// the unset default — see BotEditState::acp_sandbox). Every other
/// preset renders the switch disabled with the reason beside it: the
/// picker rows already use visible-with-reason for unavailable
/// providers, and a switch that silently hid would leave a stored
/// `Some(true)` unexplained.
fn acp_sandbox_effective(preset: Option<AcpPreset>) -> bool {
    preset == Some(AcpPreset::Antigravity)
}

/// "CLI profili" segmented field (Paylaşılan / İzole), sitting beside
/// "Çalışma dizini": shared is this machine's sign-in and settings,
/// isolated is a per-bot directory that starts with no sign-in. The
/// unsupported presets get the honest note in place of the chips;
/// picking isolated always carries its one consequence line.
fn cli_profile_field(s: &AppState, theme: &UiTheme) -> El {
    let support = acp_isolated_profile_support(s.bot_edit.provider, s.bot_edit.acp_preset);
    let mut out = col()
        .key("bot-acp-profile-field")
        .w_full()
        .gap(6.0)
        .child(field_label("CLI profili", theme));
    match support {
        AcpIsolatedProfileSupport::Unsupported => {
            out = out.child(
                text("Bu sağlayıcıda izole profil desteklenmiyor")
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            );
        }
        _ => {
            let isolated = s.bot_edit.acp_isolated_profile == Some(true);
            let mut seg = row().key("bot-acp-profile-row").w_full().gap(6.0);
            seg = seg
                .child(chip(
                    "bot-acp-profile-shared".to_string(),
                    "Paylaşılan",
                    !isolated,
                    theme,
                    |st: &mut AppState| {
                        st.bot_edit.acp_isolated_profile = Some(false);
                        st.commit_provider_config();
                    },
                ))
                .child(chip(
                    "bot-acp-profile-isolated".to_string(),
                    "İzole",
                    isolated,
                    theme,
                    |st: &mut AppState| {
                        st.bot_edit.acp_isolated_profile = Some(true);
                        st.commit_provider_config();
                    },
                ));
            out = out.child(seg);
            if isolated {
                let note = match support {
                    AcpIsolatedProfileSupport::Partial => {
                        "Bu sağlayıcıda izole profil kısmen destekleniyor olabilir; ayrım tam olmayabilir."
                    }
                    _ => {
                        "Bu bot, CLI'ın küresel ayarlarını ve geçmişini görmez; ilk kullanımda ayrı giriş gerekir."
                    }
                };
                out = out.child(
                    text(note)
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                );
            }
        }
    }
    out
}

pub(super) fn advanced_section(s: &AppState, kit: &Kit, theme: &UiTheme, bot_id: &str) -> El {
    let open = s.bot_edit.advanced_open;
    let mut out = col().key("bot-advanced").w_full().gap(12.0).child(expander_header(
        "bot-advanced-toggle",
        "Gelişmiş",
        Some("Sağlayıcıya özel bağlantı ve ACP alanları.".to_string()),
        open,
        theme,
        |st: &mut AppState| {
            st.bot_edit.advanced_open = !st.bot_edit.advanced_open;
        },
    ));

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
            (
                Some(AcpPreset::Antigravity),
                "preset-antigravity",
                "Antigravity",
            ),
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
        out = out.child(text_field(
            s,
            kit,
            theme,
            bot_id,
            "acp_command",
            "Komut",
            "örn. opencode",
        ));
        out = out.child(text_field(
            s,
            kit,
            theme,
            bot_id,
            "acp_args_text",
            "Argümanlar",
            "virgülle ayırın, örn. --foo, bar",
        ));
        out = out.child(text_field(
            s,
            kit,
            theme,
            bot_id,
            "acp_agent",
            "Ajan",
            "örn. build",
        ));
        out = out.child(text_field(
            s,
            kit,
            theme,
            bot_id,
            "acp_effort",
            "Efor",
            "örn. high",
        ));
        let sandbox_effective = acp_sandbox_effective(s.bot_edit.acp_preset);
        let sandbox_desc = if sandbox_effective {
            "ACP ajanı kum havuzunda çalışır."
        } else {
            "Bu sağlayıcıda kum havuzu etkili değil; yalnızca Antigravity ve Codex'te çalışır."
        };
        out = out.child(switch_row(
            "bot-acp-sandbox",
            "Kum havuzu (sandbox)",
            sandbox_desc,
            SwitchRowState {
                checked: s.bot_edit.acp_sandbox.unwrap_or(false),
                disabled: !sandbox_effective,
            },
            kit,
            theme,
            |st: &mut AppState| {
                st.bot_edit.acp_sandbox = Some(!st.bot_edit.acp_sandbox.unwrap_or(false));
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
        out = out.child(cli_profile_field(s, theme));
    }

    if !any {
        out = out.child(
            text("Bu sağlayıcı için gelişmiş alan yok.")
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
    }
    // Delegasyon derinliği lives inside Gelişmiş now (its own stepper,
    // unchanged); the divider keeps it readable as its own block.
    out = out
        .child(section_divider(theme))
        .child(super::sections::delegation_section(s, kit, theme));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_summary_reads_catalogue_label_and_drafted_model() {
        // No catalogue loaded: the kind label stands in for the provider.
        let mut s = AppState::new();
        s.bot_edit.provider = ProviderKind::OpenAiCompat;
        s.bot_edit.model = "gpt-x".to_string();
        assert_eq!(provider_summary(&s), "OpenAI uyumlu · gpt-x");
        s.bot_edit.model.clear();
        assert_eq!(provider_summary(&s), "OpenAI uyumlu");

        // With the catalogue loaded, the matching entry's label wins.
        let mut s = AppState::new();
        s.load_demo();
        assert_eq!(provider_summary(&s), "OpenAI · demo-model");
    }

    #[test]
    fn isolated_profile_support_matrix() {
        use AcpIsolatedProfileSupport::{Partial, Supported, Unsupported};
        // Full separation.
        for preset in [
            Some(AcpPreset::OpenCode),
            Some(AcpPreset::Cline),
            Some(AcpPreset::ClaudeCode),
            Some(AcpPreset::KiloCode),
            Some(AcpPreset::Grok),
            None,
        ] {
            assert_eq!(
                acp_isolated_profile_support(ProviderKind::AcpExternal, preset),
                Supported,
                "{preset:?} carries the isolated profile"
            );
        }
        // Partial: the CLI may only partly honor the separation.
        for preset in [Some(AcpPreset::CommandCode), Some(AcpPreset::Cursor)] {
            assert_eq!(
                acp_isolated_profile_support(ProviderKind::AcpExternal, preset),
                Partial,
                "{preset:?} carries the isolated profile only in part"
            );
        }
        // No support: the panel shows the honest note, never a silent
        // shared profile.
        for preset in [Some(AcpPreset::Antigravity), Some(AcpPreset::Custom)] {
            assert_eq!(
                acp_isolated_profile_support(ProviderKind::AcpExternal, preset),
                Unsupported,
                "{preset:?} has no isolated profile"
            );
        }
        // Rails whose spawn has no profile redirect wired yet.
        for provider in [
            ProviderKind::CodexAppServer,
            ProviderKind::CopilotSdk,
            ProviderKind::OpenAiCompat,
        ] {
            assert_eq!(
                acp_isolated_profile_support(provider, None),
                Unsupported,
                "{provider:?} has no profile redirect"
            );
        }
    }

    #[test]
    fn sandbox_is_effective_only_on_antigravity() {
        assert!(acp_sandbox_effective(Some(AcpPreset::Antigravity)));
        for preset in [
            Some(AcpPreset::OpenCode),
            Some(AcpPreset::CommandCode),
            Some(AcpPreset::Cline),
            Some(AcpPreset::ClaudeCode),
            Some(AcpPreset::KiloCode),
            Some(AcpPreset::Grok),
            Some(AcpPreset::Cursor),
            Some(AcpPreset::Custom),
            None,
        ] {
            assert!(
                !acp_sandbox_effective(preset),
                "{preset:?} renders the sandbox switch disabled with its reason"
            );
        }
    }
}
