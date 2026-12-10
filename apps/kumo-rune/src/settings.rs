//! Settings screen (Phase 3 slice, plan 11 D16; web parity:
//! SettingsView + botsSettings sections, rune-docs/08 lines 108-113):
//! appearance rows (theme, mobile preview switch, compaction visibility),
//! Daemon connection profile (base URL, health, event cursor), MCP server
//! list (status badges, expandable rows), and the Vault key section
//! (name input, masked secret with show/hide, save state, saved list).
//! Data flows through state UiCommand/ClientEvent against kumo-client
//! (get_health, list_mcp_servers, list_vault_keys, set_vault_key,
//! delete_vault_key, set_base_url); appearance prefs are session-local.

use kumo_proto::{McpServerStatus, McpServerSummary, VaultKeyEntry};
use rune::tok::type_;
use rune::{col, el, row, text, El, MotionIntent, ScrollSpec};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextInput};

use crate::mot;
use crate::state::{AppState, ThemePref, UiCommand};
use crate::theme::{mono_style, with_alpha, UiTheme};

/// Reading measure shared with the chat column (760px, chat.rs).
const CONTENT_WIDTH: f32 = crate::chat::READING_MEASURE;

fn card(key: &str, theme: &UiTheme) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(14.0)
        .padding(16.0)
        .radius(10.0)
        .fill(theme.card)
        .border(1.0, theme.border)
}

fn section_header(title: &str, desc: &str, theme: &UiTheme) -> El {
    col()
        .gap(2.0)
        .child(
            text(title.to_string())
                .font(type_::TITLE)
                .color(theme.text),
        )
        .child(
            text(desc.to_string())
                .font(type_::LABEL)
                .color(theme.text_secondary)
                .wrap(),
        )
}

fn field_label(label: &str, theme: &UiTheme) -> El {
    text(label.to_string())
        .font(type_::LABEL)
        .color(theme.text_secondary)
}

fn field_shell(key: &str, theme: &UiTheme, input: El) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .h(36.0)
        .px(10.0)
        .radius(6.0)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .center_y()
        .child(input)
}

fn switch_row(
    key: &str,
    label: &str,
    desc: &str,
    checked: bool,
    kit: &Kit,
    theme: &UiTheme,
    on_toggle: fn(&mut AppState),
) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .child(text(label.to_string()).font(type_::LABEL).color(theme.text))
                .child(
                    text(desc.to_string())
                        .font(type_::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        )
        .child(
            Switch::new(checked)
                .label(label.to_string())
                .hide_label()
                .on_toggle(on_toggle)
                .build(kit),
        )
}

fn theme_segment(s: &AppState, theme: &UiTheme) -> El {
    let seg = |pref: ThemePref| {
        let active = s.theme_pref == pref;
        let fill = if active { theme.accent } else { with_alpha(theme.text, 0.0) };
        let ink = if active { theme.accent_fg } else { theme.text_secondary };
        el()
            .key(format!("theme-{}", pref.label()))
            .role("button")
            .label(format!("Tema: {}", pref.label()))
            .focusable(true)
            .h(28.0)
            .px(10.0)
            .radius(14.0)
            .fill(fill)
            .center()
            .on_press(move |st: &mut AppState| st.theme_pref = pref)
            .child(text(pref.label()).font(type_::LABEL).color(ink))
    };
    row()
        .key("theme-segment")
        .role("group")
        .label(format!("Tema: {}", s.theme_pref.label()))
        .gap(2.0)
        .padding(4.0)
        .radius(18.0)
        .fill(theme.inset)
        .child(seg(ThemePref::System))
        .child(seg(ThemePref::Light))
        .child(seg(ThemePref::Dark))
}

fn appearance_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    card("settings-appearance", theme)
        .child(section_header(
            "Görünüm",
            "Tema ve görünürlük tercihleri bu oturumda uygulanır.",
            theme,
        ))
        .child(
            row()
                .key("settings-theme-row")
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text("Tema").font(type_::LABEL).color(theme.text))
                        .child(
                            text("Sistem tercihi açık/koyu görünümü izler.")
                                .font(type_::LABEL)
                                .color(theme.text_secondary)
                                .wrap(),
                        ),
                )
                .child(theme_segment(s, theme)),
        )
        .child(switch_row(
            "settings-mobile-preview",
            "Mobil öngörünüm",
            "Mobil önizleme çerçevesini açar (geliştirme aracı).",
            s.mobile_preview,
            kit,
            theme,
            |st: &mut AppState| st.mobile_preview = !st.mobile_preview,
        ))
        .child(switch_row(
            "settings-compaction",
            "Compaction görünürlüğü",
            "Sohbette compaction özet satırlarını gösterir.",
            s.show_compaction,
            kit,
            theme,
            |st: &mut AppState| st.show_compaction = !st.show_compaction,
        ))
}

fn kv_row(key: &str, value: String, value_color: rune::Color, theme: &UiTheme) -> El {
    row()
        .key(format!("daemon-kv-{key}"))
        .w_full()
        .gap(12.0)
        .child(
            el()
                .w(150.0)
                .child(text(key.to_string()).font(type_::LABEL).color(theme.text_secondary)),
        )
        // The value box takes the new words' width on `mot::travel()` (zeta 1.0, no
        // bounce) instead of the inherited root spring: "Bağlantı koptu, yeniden
        // deneniyor…" → "Bağlanıyor…" is 210.6 → 72.3 pt, and on the bouncy root it
        // passed its rest by 1.5 pt (gate: `overshoot settings-daemon/daemon-kv-Bağlantı`).
        // No interpolation is possible for a value the worker reports, so the swap
        // itself is a declared cut rather than a crossfade the gate would flag
        // (`text-swap`).
        .child(
            text(value)
                .font(mono_style())
                .color(value_color)
                .wrap()
                .motion(mot::travel())
                .motion_intent(MotionIntent::CUT),
        )
}

fn daemon_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let health_text = if s.daemon_loading && s.daemon_health.is_none() {
        "Sorgulanıyor…".to_string()
    } else if let Some(h) = &s.daemon_health {
        format!(
            "{} · v{} · uptime {} sn · {} bot · {} eklenti",
            h.status, h.version, h.uptime_secs, h.active_bots, h.active_plugins
        )
    } else if let Some(e) = &s.daemon_health_error {
        e.clone()
    } else {
        "Henüz sorgulanmadı.".to_string()
    };
    let health_color = if s.daemon_health.is_none() && s.daemon_health_error.is_some() {
        theme.danger
    } else {
        theme.text
    };
    let mut out = card("settings-daemon", theme)
        .child(section_header(
            "Daemon bağlantısı",
            "Base URL, sağlık durumu ve event cursor konumu.",
            theme,
        ))
        .child(
            col()
                .key("daemon-url-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Base URL", theme))
                .child(field_shell(
                    "daemon-url-shell",
                    theme,
                    TextInput::new(&s.daemon_base_url_edit)
                        .width(None)
                        .placeholder("http://127.0.0.1:8787")
                        .label("Base URL")
                        // The model accessor is what makes this field focusable at all:
                        // Rune focuses a text field only when its owner model is known
                        // (locally_focusable, crates/rune/src/runtime/input/focus/query.rs:191
                        // checks input.access.is_some()). Without it the field reports
                        // focusable: false and no tap or programmatic focus can reach it.
                        .on_edit(|st: &mut AppState| &mut st.daemon_base_url_edit)
                        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.apply_daemon_base_url()
                        })
                        .build(kit)
                        .key("daemon-url-input"),
                )),
        );
    if let Some(e) = &s.daemon_error {
        out = out.child(
            text(e.clone())
                .font(type_::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    out = out
        .child(row()
            .key("daemon-apply-row")
            .gap(8.0)
            .child(
                Button::new("Uygula ve yeniden bağlan")
                    .variant(ButtonVariant::Submit)
                    .on_press(|st: &mut AppState| st.apply_daemon_base_url())
                    .build(kit),
            )
            .child(
                Button::new("Yenile")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.daemon_loading = true;
                        st.send_command(UiCommand::LoadDaemonStatus);
                    })
                    .build(kit),
            )
            .child(
                Button::new("Cursor'ı sıfırla")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.send_command(UiCommand::ResetDaemonCursor);
                    })
                    .build(kit),
            ))
        .child(kv_row(
            "Aktif base URL",
            s.daemon_base_url.clone(),
            theme.text,
            theme,
        ))
        .child(kv_row(
            "Bağlantı",
            s.connection.label().to_string(),
            theme.text,
            theme,
        ))
        .child(kv_row("Sağlık", health_text, health_color, theme))
        .child(kv_row(
            "Event cursor",
            format!("{} · {}", s.daemon_cursor, crate::cursor_dir().display()),
            theme.text,
            theme,
        ));
    out
}

fn status_badge(status: McpServerStatus, theme: &UiTheme) -> El {
    let (label, bg, fg) = match status {
        McpServerStatus::Connected => ("Bağlı", theme.success, theme.card),
        McpServerStatus::Starting => ("Başlıyor", theme.warning, theme.card),
        McpServerStatus::Disconnected => {
            ("Bağlı değil", with_alpha(theme.text, 0.10), theme.text_secondary)
        }
        McpServerStatus::Error => ("Hata", theme.danger, theme.card),
    };
    el()
        .key(format!("mcp-badge-{label}"))
        .h(22.0)
        .px(8.0)
        .radius(11.0)
        .fill(bg)
        .center()
        .child(text(label).font(type_::MONO_CAPTION).color(fg))
}

fn mcp_row(server: &McpServerSummary, s: &AppState, theme: &UiTheme) -> El {
    let expanded = s.mcp_expanded.contains(&server.id);
    let id = server.id.clone();
    let mut out = col()
        .key(format!("mcp-{}", server.id))
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(8.0)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("mcp-head-{}", server.id))
                .w_full()
                .gap(8.0)
                .center_y()
                .role("button")
                .label(server.name.clone())
                .focusable(true)
                .on_press(move |st: &mut AppState| st.toggle_mcp_expanded(&id))
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text(server.name.clone())
                                .font(type_::TITLE)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(
                            text(server.id.clone())
                                .font(mono_style())
                                .color(theme.text_faint)
                                .truncate(),
                        ),
                )
                .child(status_badge(server.status, theme))
                .child(
                    text(if expanded { "⌄" } else { "›" })
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    if expanded {
        let mut detail = col()
            .key(format!("mcp-detail-{}", server.id))
            .w_full()
            .gap(4.0);
        if let Some(err) = &server.error_message {
            detail = detail.child(
                text(format!("Hata: {err}"))
                    .font(type_::LABEL)
                    .color(theme.danger)
                    .wrap(),
            );
        }
        if server.tools.is_empty() {
            detail = detail.child(
                text("Araç yok (tools/list boş).")
                    .font(type_::LABEL)
                    .color(theme.text_secondary),
            );
        }
        for tool in &server.tools {
            let desc = tool
                .description
                .clone()
                .unwrap_or_else(|| "Açıklama yok.".to_string());
            detail = detail.child(
                row()
                    .key(format!("mcp-tool-{}-{}", server.id, tool.name))
                    .w_full()
                    .gap(8.0)
                    .child(text(tool.name.clone()).font(mono_style()).color(theme.text))
                    .child(
                        text(desc)
                            .font(type_::LABEL)
                            .color(theme.text_secondary)
                            .wrap(),
                    ),
            );
        }
        out = out.child(detail);
    }
    out
}

fn mcp_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = card("settings-mcp", theme).child(
        row()
            .key("mcp-header-row")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(col().grow(1.0).child(section_header(
                "MCP sunucuları",
                "Stdio JSON-RPC 2.0 · tools/list ile keşfedilen araçlar.",
                theme,
            )))
            .child(
                Button::new("Yenile")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.mcp_loading = true;
                        st.send_command(UiCommand::LoadMcpServers);
                    })
                    .build(kit),
            ),
    );
    if s.mcp_loading && s.mcp_servers.is_empty() {
        out = out.child(
            text("MCP sunucuları yükleniyor…")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    if let Some(e) = &s.mcp_error {
        out = out.child(
            text(e.clone())
                .font(type_::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if !s.mcp_loading && s.mcp_error.is_none() && s.mcp_servers.is_empty() {
        out = out.child(
            text("Kayıtlı MCP sunucusu yok.")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    for server in &s.mcp_servers {
        out = out.child(mcp_row(server, s, theme));
    }
    out
}

/// Vault delete-confirm dispatch. Kept outside the on_press closure so the
/// closure only borrows its capture and stays Fn (Button::on_press
/// requires Fn; moving the owned capture made it FnOnce, E0525). Cloning
/// happens here, per press (same pattern as sdui.rs dispatch_button_action).
fn confirm_vault_delete(st: &mut AppState, key_name: &str) {
    st.vault_delete_confirm = Some(key_name.to_string());
}

fn vault_delete_controls(entry: &VaultKeyEntry, s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    if s.vault_delete_confirm.as_deref() == Some(entry.key_name.as_str()) {
        let name = entry.key_name.clone();
        row()
            .key(format!("vault-delete-confirm-{}", entry.key_name))
            .gap(6.0)
            .center_y()
            .child(
                text("Silinsin mi?")
                    .font(type_::LABEL)
                    .color(theme.danger),
            )
            .child(
                Button::new("Sil")
                    .variant(ButtonVariant::Danger)
                    .on_press(move |st: &mut AppState| {
                        st.send_command(UiCommand::DeleteVaultKey {
                            key_name: name.clone(),
                        });
                    })
                    .build(kit),
            )
            .child(
                Button::new("Vazgeç")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.vault_delete_confirm = None)
                    .build(kit),
            )
    } else {
        let name = entry.key_name.clone();
        Button::new("Sil")
            .variant(ButtonVariant::Ghost)
            .on_press(move |st: &mut AppState| confirm_vault_delete(st, &name))
            .build(kit)
    }
}

fn vault_row(entry: &VaultKeyEntry, s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut meta_parts: Vec<String> = Vec::new();
    if let Some(hint) = &entry.provider_hint {
        if !hint.is_empty() {
            meta_parts.push(hint.clone());
        }
    }
    if !entry.updated_at.is_empty() {
        meta_parts.push(entry.updated_at.clone());
    }
    let mut out = col()
        .key(format!("vault-{}", entry.key_name))
        .w_full()
        .gap(4.0)
        .padding(10.0)
        .radius(8.0)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .child(
            row()
                .key(format!("vault-head-{}", entry.key_name))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(
                            text(entry.key_name.clone())
                                .font(type_::TITLE)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(
                            text(entry.masked_preview.clone())
                                .font(mono_style())
                                .color(theme.text_faint)
                                .truncate(),
                        ),
                )
                .child(vault_delete_controls(entry, s, kit, theme)),
        );
    if !meta_parts.is_empty() {
        out = out.child(
            text(meta_parts.join(" · "))
                .font(mono_style())
                .color(theme.text_faint)
                .wrap(),
        );
    }
    out
}

fn vault_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let save_label = if s.vault_saving { "Kaydediliyor…" } else { "Kaydet" };
    let mut out = card("settings-vault", theme)
        .child(section_header(
            "Vault anahtarları",
            "Şifreli kasada saklanır; değer yalnızca ağ sınırında enjekte edilir.",
            theme,
        ))
        .child(
            col()
                .key("vault-name-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Anahtar adı", theme))
                .child(field_shell(
                    "vault-name-shell",
                    theme,
                    TextInput::new(&s.vault_name_edit)
                        .width(None)
                        .placeholder("örn. openai-api-key")
                        .label("Anahtar adı")
                        .on_edit(|st: &mut AppState| &mut st.vault_name_edit)
                        .build(kit)
                        .key("vault-name-input"),
                )),
        )
        .child(
            col()
                .key("vault-secret-field")
                .w_full()
                .gap(6.0)
                .child(field_label("Gizli değer", theme))
                .child(
                    row()
                        .key("vault-secret-row")
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(col().grow(1.0).child(field_shell(
                            "vault-secret-shell",
                            theme,
                            TextInput::new(&s.vault_secret_edit)
                                .width(None)
                                .placeholder("Gizli değer")
                                .label("Gizli değer")
                                .secure()
                                .revealed(s.vault_secret_visible)
                                // Focus only: the accessor hands Rune the same field the
                                // constructor already borrows, so the masked value is
                                // never read, logged or exposed here.
                                .on_edit(|st: &mut AppState| &mut st.vault_secret_edit)
                                .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                                    st.save_vault_key()
                                })
                                .build(kit)
                                .key("vault-secret-input"),
                        )))
                        .child(
                            Button::new(if s.vault_secret_visible { "Gizle" } else { "Göster" })
                                .variant(ButtonVariant::Ghost)
                                .on_press(|st: &mut AppState| {
                                    st.vault_secret_visible = !st.vault_secret_visible;
                                })
                                .build(kit),
                        ),
                ),
        )
        .child(
            Button::new(save_label)
                .variant(ButtonVariant::Submit)
                .on_press(|st: &mut AppState| st.save_vault_key())
                .build(kit),
        );
    if let Some(e) = &s.vault_error {
        out = out.child(
            text(e.clone())
                .font(type_::LABEL)
                .color(theme.danger)
                .wrap(),
        );
    }
    if let Some(note) = &s.vault_saved_note {
        out = out.child(
            text(note.clone())
                .font(type_::LABEL)
                .color(theme.success)
                .wrap(),
        );
    }
    out = out.child(
        row()
            .key("vault-list-header")
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                col().grow(1.0).child(
                    text("Kayıtlı anahtarlar")
                        .font(type_::LABEL)
                        .color(theme.text_secondary),
                ),
            )
            .child(
                Button::new("Yenile")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.vault_loading = true;
                        st.send_command(UiCommand::LoadVaultKeys);
                    })
                    .build(kit),
            ),
    );
    if s.vault_loading && s.vault_keys.is_empty() {
        out = out.child(
            text("Vault anahtarları yükleniyor…")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    if !s.vault_loading && s.vault_keys.is_empty() {
        out = out.child(
            text("Henüz kayıtlı anahtar yok.")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    }
    for entry in &s.vault_keys {
        out = out.child(vault_row(entry, s, kit, theme));
    }
    out
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let header = col()
        .key("settings-header")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(2.0)
        .fill(theme.card)
        .child(text("Ayarlar").font(type_::TITLE).color(theme.text))
        .child(
            text("Görünüm, daemon bağlantısı, MCP sunucuları ve Vault anahtarları.")
                .font(type_::LABEL)
                .color(theme.text_secondary),
        );
    col()
        .key("settings")
        .grow(1.0)
        .min_h(0.0)
        .h_full()
        .fill(theme.canvas)
        .child(header)
        .child(
            col()
                .key("settings-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .key("settings-center")
                        .w_full()
                        .center()
                        .child(
                            col()
                                .key("settings-content")
                                .w(CONTENT_WIDTH)
                                .px(20.0)
                                .py(16.0)
                                .gap(20.0)
                                .child(appearance_section(s, kit, theme))
                                .child(daemon_section(s, kit, theme))
                                .child(mcp_section(s, kit, theme))
                                .child(vault_section(s, kit, theme)),
                        ),
                ),
        )
}
