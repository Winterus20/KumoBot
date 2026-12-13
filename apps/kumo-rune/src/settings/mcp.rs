use super::*;

use rune::{Edge, Transition};

fn status_badge(status: McpServerStatus, theme: &UiTheme) -> El {
    let (label, dot_color, bg, edge, fg) = match status {
        McpServerStatus::Connected => (
            "Bağlı",
            theme.success,
            with_alpha(theme.success, 0.14),
            with_alpha(theme.success, 0.30),
            theme.text,
        ),
        McpServerStatus::Starting => (
            "Başlıyor",
            theme.warning,
            with_alpha(theme.warning, 0.14),
            with_alpha(theme.warning, 0.30),
            theme.text,
        ),
        McpServerStatus::Disconnected => (
            "Bağlı değil",
            theme.text_faint,
            with_alpha(theme.text, 0.08),
            theme.border,
            theme.text_secondary,
        ),
        McpServerStatus::Error => (
            "Hata",
            theme.danger,
            with_alpha(theme.danger, 0.14),
            with_alpha(theme.danger, 0.30),
            theme.text,
        ),
    };
    row()
        .key(format!("mcp-badge-{label}"))
        .h(22.0)
        .px(8.0)
        .gap(6.0)
        .radius(radius::SHEET)
        .fill(bg)
        .border(1.0, edge)
        .center_y()
        .shrink_by(0.0)
        .child(el().size(6.0, 6.0).radius(radius::ROW).fill(dot_color))
        .child(text(label).font(ts::CAPTION).color(fg))
}

fn mcp_row(server: &McpServerSummary, s: &AppState, theme: &UiTheme) -> El {
    let expanded = s.mcp_expanded.contains(&server.id);
    let id = server.id.clone();
    let mut out = col()
        .key(format!("mcp-{}", server.id))
        .w_full()
        .gap(8.0)
        .padding(12.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .animate_layout()
        .motion(mot::expand())
        .child(
            row()
                .key(format!("mcp-head-{}", server.id))
                .w_full()
                .px(6.0)
                .py(4.0)
                .gap(8.0)
                .radius(radius::ROW)
                .center_y()
                .role("button")
                .label(server.name.clone())
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .press_scale(0.985)
                .token_press_motion(mot::press(), mot::press())
                .on_press(move |st: &mut AppState| st.toggle_mcp_expanded(&id))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(server.name.clone())
                                .font(ts::TITLE)
                                .color(theme.text)
                                .truncate(),
                        )
                        .child(
                            text(server.id.clone())
                                .font(ts::MONO)
                                .color(theme.text_faint)
                                .truncate(),
                        ),
                )
                .child(status_badge(server.status, theme))
                .child(
                    text(if expanded { "⌄" } else { "›" })
                        .font(ts::LABEL)
                        .color(theme.text_secondary),
                ),
        );
    if expanded {
        let mut detail = col()
            .key(format!("mcp-detail-{}", server.id))
            .w_full()
            .pt(2.0)
            .gap(6.0)
            .transition(
                Transition::reveal(Edge::Top)
                    .combined(Transition::opacity())
                    .springs(mot::pair(mot::expand())),
            );
        if let Some(err) = &server.error_message {
            detail = detail.child(
                text(format!("Hata: {err}"))
                    .font(ts::LABEL)
                    .color(theme.danger)
                    .wrap(),
            );
        }
        if server.tools.is_empty() {
            detail = detail.child(
                text("Araç yok (tools/list boş).")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            );
        }
        for (idx, tool) in server.tools.iter().enumerate() {
            if idx > 0 {
                detail = detail.child(row_divider(
                    &format!("mcp-tool-divider-{}-{idx}", server.id),
                    theme,
                ));
            }
            let desc = tool
                .description
                .clone()
                .unwrap_or_else(|| "Açıklama yok.".to_string());
            detail = detail.child(
                row()
                    .key(format!("mcp-tool-{}-{}", server.id, tool.name))
                    .w_full()
                    .px(4.0)
                    .gap(8.0)
                    .center_y()
                    .child(
                        text(tool.name.clone())
                            .font(ts::MONO)
                            .color(theme.text)
                            .shrink_by(0.0),
                    )
                    .child(
                        col().grow(1.0).min_w(0.0).child(
                            text(desc)
                                .font(ts::LABEL)
                                .color(theme.text_secondary)
                                .wrap(),
                        ),
                    ),
            );
        }
        out = out
            .child(row_divider(
                &format!("mcp-detail-divider-{}", server.id),
                theme,
            ))
            .child(detail);
    }
    out
}

pub(super) fn mcp_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = card("settings-mcp", theme)
        .child(
            row()
                .key("mcp-header-row")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(col().grow(1.0).min_w(0.0).child(section_header_with_icon(
                    &icons::PLUGINS,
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
                        .build(kit)
                        .shrink_by(0.0),
                ),
        )
        .child(card_divider("settings-mcp-divider", theme));
    if s.mcp_loading && s.mcp_servers.is_empty() {
        out = out.child(empty_note(
            "mcp-loading-note",
            "MCP sunucuları yükleniyor…",
            theme,
        ));
    }
    if let Some(e) = &s.mcp_error {
        out = out.child(text(e.clone()).font(ts::LABEL).color(theme.danger).wrap());
    }
    if !s.mcp_loading && s.mcp_error.is_none() && s.mcp_servers.is_empty() {
        out = out.child(empty_note(
            "mcp-empty-note",
            "Kayıtlı MCP sunucusu yok.",
            theme,
        ));
    }
    for server in &s.mcp_servers {
        out = out.child(mcp_row(server, s, theme));
    }
    out
}
