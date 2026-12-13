use super::*;

pub(super) fn overall_quota(q: &QuotaSummary, kit: &Kit, theme: &UiTheme) -> El {
    let label = if q.source.is_empty() {
        "Genel kota".to_string()
    } else {
        format!("Genel kota ({})", q.source)
    };
    col()
        .key("usage-overall-quota")
        .w_full()
        .gap(8.0)
        .padding(16.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .child(
            text("Kota durumu")
                .font(ts::MICRO)
                .color(theme.text_secondary),
        )
        .child(quota_bar(
            &label,
            q.remaining_percentage,
            q.is_unlimited,
            &quota_details(q.used, q.size, q.reset_at.as_deref()),
            kit,
            theme,
        ))
}

/// One quota window as a bar. remaining is a percentage of entitlement
/// left, shown as text next to the bar; None never becomes 0%.
pub(super) fn quota_bar(
    label: &str,
    remaining: Option<f64>,
    unlimited: bool,
    details: &[String],
    kit: &Kit,
    theme: &UiTheme,
) -> El {
    let mut out = col()
        .key(format!("usage-quota-{}", label))
        .w_full()
        .gap(6.0);
    match remaining.filter(|p| p.is_finite()) {
        Some(p) => {
            let pct = p.clamp(0.0, 100.0);
            out = out.child(
                Progress::new(Some((pct / 100.0) as f32))
                    .label(label.to_string())
                    .show_value()
                    .value_text(format!("{} kaldı", fmt_pct(pct)))
                    .build(kit),
            );
        }
        None => {
            let status = if unlimited {
                "Sınırsız"
            } else {
                "Bilinmiyor"
            };
            let track_fill = if unlimited {
                with_alpha(theme.accent, 0.16)
            } else {
                theme.inset
            };
            let track_border = if unlimited {
                with_alpha(theme.accent, 0.35)
            } else {
                theme.border
            };
            let mut status_pill = row()
                .h(20.0)
                .px(8.0)
                .gap(6.0)
                .radius(radius::SHEET)
                .fill(theme.inset)
                .border(1.0, theme.border)
                .center_y();
            if unlimited {
                status_pill =
                    status_pill.child(el().size(6.0, 6.0).radius(radius::ROW).fill(theme.accent));
            }
            status_pill =
                status_pill.child(text(status).font(ts::CAPTION).color(theme.text_secondary));
            out = out
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(text(label.to_string()).font(ts::LABEL).color(theme.text))
                        .child(el().grow(1.0))
                        .child(status_pill),
                )
                .child(
                    el().key(format!("usage-quota-track-{}", label))
                        .w_full()
                        .h(8.0)
                        .radius(radius::ROW)
                        .fill(track_fill)
                        .border(1.0, track_border),
                );
        }
    }
    if !details.is_empty() {
        out = out.child(
            text(details.join(" · "))
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .wrap(),
        );
    }
    out
}

pub(super) fn quota_details(
    used: Option<u64>,
    size: Option<u64>,
    reset_at: Option<&str>,
) -> Vec<String> {
    let mut parts = Vec::new();
    match (used, size) {
        (Some(u), Some(s)) => parts.push(format!("{} / {} kullanıldı", fmt_int(u), fmt_int(s))),
        (Some(u), None) => parts.push(format!("Kullanılan: {}", fmt_int(u))),
        (None, Some(s)) => parts.push(format!("Toplam: {}", fmt_int(s))),
        (None, None) => {}
    }
    if let Some(r) = reset_at.filter(|r| !r.is_empty()) {
        parts.push(format!("Sıfırlama: {}", r));
    }
    parts
}
