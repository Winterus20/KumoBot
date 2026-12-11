use super::*;

pub(super) fn overall_quota(q: &QuotaSummary, kit: &Kit, theme: &UiTheme) -> El {
    let label = if q.source.is_empty() {
        "Genel kota".to_string()
    } else {
        format!("Genel kota ({})", q.source)
    };
    quota_bar(
        &label,
        q.remaining_percentage,
        q.is_unlimited,
        &quota_details(q.used, q.size, q.reset_at.as_deref()),
        kit,
        theme,
    )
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
        .gap(4.0);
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
            let status = if unlimited { "Sınırsız" } else { "Bilinmiyor" };
            out = out
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(text(label.to_string()).font(ts::LABEL).color(theme.text))
                        .child(el().grow(1.0))
                        .child(
                            text(status)
                                .font(ts::LABEL)
                                .color(theme.text_secondary),
                        ),
                )
                .child(
                    el()
                        .key(format!("usage-quota-track-{}", label))
                        .w_full()
                        .h(8.0)
                        .radius(radius::ROW)
                        .fill(theme.inset),
                );
        }
    }
    for d in details {
        out = out.child(
            text(d.clone())
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .wrap(),
        );
    }
    out
}

pub(super) fn quota_details(used: Option<u64>, size: Option<u64>, reset_at: Option<&str>) -> Vec<String> {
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
