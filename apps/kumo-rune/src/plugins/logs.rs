use super::*;

pub(super) fn log_panel(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let q = s.plugin_log_filter_query.trim().to_lowercase();
    let filtered: Vec<&kumo_proto::PluginLogEntry> = s
        .plugin_logs
        .iter()
        .filter(|e| {
            s.plugin_log_level.matches(&e.level)
                && (s.plugin_log_plugin.is_none()
                    || s.plugin_log_plugin.as_deref() == Some(e.plugin_id.as_str()))
                && (q.is_empty()
                    || e.plugin_id.to_lowercase().contains(&q)
                    || e.level.to_lowercase().contains(&q)
                    || e.message.to_lowercase().contains(&q))
        })
        .collect();

    // The log filter is typed too: its count and rows change inside a settle
    // commit, so the panel declares the cut for its subtree (gate without it:
    // `plugin-log-panel/#0/#1` jump, w 56.2 → 53.8 pt as the count narrowed).
    let mut head = col()
        .key("plugin-log-panel")
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .child(
            row()
                .key("plugin-log-head")
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("Günlük").font(ts::TITLE).color(theme.text))
                .child(
                    text(format!(
                        "{} / {} kayıt",
                        filtered.len(),
                        s.plugin_logs.len()
                    ))
                    .font(ts::CAPTION)
                    .color(theme.text_faint)
                    .key("plugin-log-count"),
                )
                .child(el().grow(1.0)),
        );

    // Level filter segment (docs/15 Faz 3): glyph leads, word stays —
    // the labels are security-relevant, so they are not tooltip-only.
    fn level_icon(level: PluginLogLevelFilter) -> &'static rune::Icon {
        match level {
            PluginLogLevelFilter::All => &icons::BULLET_LIST,
            PluginLogLevelFilter::Info => &icons::INFO,
            PluginLogLevelFilter::Warn => &icons::WARNING,
            PluginLogLevelFilter::Error => &icons::CIRCLE_X,
        }
    }
    let mut seg = row()
        .key("plugin-log-levels")
        .role("group")
        .label("Günlük düzeyi filtresi")
        .gap(4.0)
        .padding(4.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.border);
    for level in PluginLogLevelFilter::ALL {
        let is_active = s.plugin_log_level == level;
        let fill = if is_active {
            theme.raised
        } else {
            with_alpha(theme.text, 0.0)
        };
        let border = if is_active {
            theme.border_strong
        } else {
            with_alpha(theme.text, 0.0)
        };
        let ink = if is_active {
            theme.text
        } else {
            theme.text_secondary
        };
        let glyph_ink = if is_active {
            theme.accent
        } else {
            theme.text_secondary
        };
        seg = seg.child(
            el().key(format!("log-level-{}", level.label()))
                .role("button")
                .label(format!("Düzey filtresi: {}", level.label()))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .h(hit::XS)
                .px(10.0)
                .radius(radius::ROW)
                .fill(fill)
                .border(1.0, border)
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .press_scale(0.96)
                .token_press_motion(mot::press(), mot::press())
                .center()
                .on_press(move |st: &mut AppState| st.plugin_log_level = level)
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(icon(level_icon(level), 14.0).color(glyph_ink))
                        .child(text(level.label()).font(ts::LABEL).color(ink)),
                ),
        );
    }

    let mut filter_row = row()
        .key("plugin-log-filters")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(seg);
    if let Some(pid) = &s.plugin_log_plugin {
        filter_row = filter_row
            .child(
                row()
                    .h(hit::XS)
                    .px(10.0)
                    .gap(6.0)
                    .radius(radius::ROW)
                    .fill(theme.raised)
                    .border(1.0, theme.border)
                    .center_y()
                    .child(el().size(6.0, 6.0).radius(radius::ROW).fill(theme.accent))
                    .child(
                        text(format!("Eklenti: {pid}"))
                            .font(ts::LABEL)
                            .color(theme.text)
                            .truncate(),
                    ),
            )
            .child(
                Button::new("Filtreyi kaldır")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.plugin_log_plugin = None)
                    .build(kit),
            );
    }
    filter_row = filter_row.child(
        row()
            .key("plugin-log-search-row")
            .w(240.0)
            .h(hit::SM)
            .px(10.0)
            .radius(radius::ROW)
            .fill(theme.inset)
            .border(1.0, theme.border)
            .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
            .center_y()
            .child(
                TextInput::new(&s.plugin_log_filter_edit)
                    .width(None)
                    .plain()
                    .placeholder("Günlükte ara…")
                    .label("Günlükte ara")
                    // Task-11: same accessor + key treatment as the list search.
                    .on_edit(|st: &mut AppState| &mut st.plugin_log_filter_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.plugin_log_filter_query = st.plugin_log_filter_edit.text.clone();
                    })
                    .build(kit)
                    .key("plugin-log-filter-input"),
            ),
    );
    head = head.child(filter_row);

    let mut console = col()
        .key("plugin-log-console")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(10.0)
        .radius(radius::CARD)
        .fill(theme.inset)
        .border(1.0, theme.border);

    if s.plugin_logs.is_empty() {
        console = console.child(
            col().w_full().grow(1.0).center().child(
                text("Günlük kaydı yok. Eklenti günlükleri oturum süresince canlı akar.")
                    .font(ts::LABEL)
                    .color(theme.text_secondary)
                    .wrap(),
            ),
        );
    } else if filtered.is_empty() {
        console = console.child(
            col()
                .w_full()
                .grow(1.0)
                .gap(8.0)
                .center()
                .child(
                    text("Filtreyle eşleşen kayıt yok.")
                        .font(ts::BODY)
                        .color(theme.text),
                )
                .child(
                    Button::new("Filtreleri temizle")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| st.clear_plugin_log_filters())
                        .build(kit),
                ),
        );
    } else {
        // Show the newest 200 of the filtered set; the note keeps the
        // truncation honest instead of silently dropping rows.
        let total = filtered.len();
        let shown: &[&kumo_proto::PluginLogEntry] = if total > 200 {
            &filtered[total - 200..]
        } else {
            &filtered[..]
        };
        // Same reasoning as `plugin-list`: the log filter is typed, so rows that
        // stop matching cut out on the frame the query changed and the rest take
        // the height at once. Declared once for the subtree.
        let mut list = col()
            .key("plugin-log-list")
            .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
            .w_full()
            .gap(4.0);
        if total > 200 {
            list = list.child(
                text(format!(
                    "…{} eski kayıt gizli (en yeni 200 kayıt).",
                    total - 200
                ))
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .key("plugin-log-hidden-note"),
            );
        }
        for e in shown.iter() {
            let color = log_level_color(theme, &e.level);
            list = list.child(
                row()
                    // Keyed by the entry, not its index: with `log-{i}` a filter
                    // change re-uses row 0 for a different record, so the row keeps
                    // its node and swaps its words in one frame (gate `text-swap`).
                    .key(format!(
                        "log-{}-{}-{}-{}",
                        e.created_at,
                        e.plugin_id,
                        e.level,
                        e.message.len()
                    ))
                    .w_full()
                    .px(8.0)
                    .py(4.0)
                    .gap(8.0)
                    .radius(radius::ROW)
                    .hover(theme.hover_fill)
                    .center_y()
                    .child(
                        text(crate::state::time_label(&e.created_at))
                            .font(ts::MONO)
                            .color(theme.text_faint),
                    )
                    .child(badge(theme, &e.level, color))
                    .child(
                        text(e.plugin_id.clone())
                            .font(ts::CAPTION)
                            .color(theme.text_secondary)
                            .truncate(),
                    )
                    .child(
                        col().grow(1.0).min_w(0.0).child(
                            text(e.message.clone())
                                .font(ts::LABEL)
                                .color(theme.text)
                                .wrap(),
                        ),
                    ),
            );
        }
        console = console.child(
            col()
                .key("plugin-log-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: true })
                .child(list),
        );
    }
    head.child(console)
}
