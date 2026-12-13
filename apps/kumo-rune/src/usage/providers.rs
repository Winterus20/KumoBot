use super::quota::{quota_bar, quota_details};
use super::*;

pub(super) fn providers_section(t: &TelemetrySummary, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col().key("usage-providers").w_full().gap(10.0).child(
        text("Sağlayıcılar")
            .font(ts::MICRO)
            .color(theme.text_secondary),
    );
    if t.providers.is_empty() {
        return out.child(
            text("Sağlayıcı kırılımı yok; toplamlar yukarıdadır.")
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
    }
    for p in &t.providers {
        out = out.child(provider_section(p, kit, theme));
    }
    out
}

fn provider_section(p: &ProviderUsageSummary, kit: &Kit, theme: &UiTheme) -> El {
    let mut head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(p.rail_id.clone())
                .font(ts::TITLE)
                .color(theme.text)
                .truncate(),
        )
        .child(el().grow(1.0));
    if p.estimated {
        head = head.child(
            row()
                .h(22.0)
                .px(8.0)
                .gap(6.0)
                .radius(radius::SHEET)
                .fill(theme.inset)
                .border(1.0, with_alpha(theme.warning, 0.35))
                .center_y()
                .child(el().size(8.0, 8.0).radius(radius::ROW).fill(theme.warning))
                .child(text("tahminî").font(ts::CAPTION).color(theme.text)),
        );
    }
    if let Some(w) = p.wallet_usd {
        head = head.child(
            el().h(22.0)
                .px(8.0)
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.separator)
                .center()
                .child(
                    text(format!("Cüzdan: {}", fmt_usd(w)))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    }
    if let Some(n) = p.today_requests {
        head = head.child(
            el().h(22.0)
                .px(8.0)
                .radius(radius::ROW)
                .fill(theme.inset)
                .border(1.0, theme.separator)
                .center()
                .child(
                    text(format!("Bugün: {} istek", fmt_int(n)))
                        .font(ts::CAPTION)
                        .color(theme.text_secondary),
                ),
        );
    }

    let mut card = col()
        .key(format!("usage-provider-{}", p.rail_id))
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .hover_border(theme.border_strong)
        .token_hover_motion(mot::hover(), mot::hover())
        .child(head);
    if p.windows.is_empty() {
        card = card.child(
            text("Kota penceresi gözlemi yok.")
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
    } else {
        for w in &p.windows {
            card = card.child(quota_bar(
                &window_label(&w.label),
                w.remaining_percentage,
                w.is_unlimited,
                &quota_details(w.used, w.size, w.reset_at.as_deref()),
                kit,
                theme,
            ));
        }
    }
    card = card.child(Divider::horizontal().build(kit)).child(
        row()
            .w_full()
            .gap(10.0)
            .child(stat(theme, "Girdi", &fmt_int(p.total_prompt_tokens)))
            .child(stat(theme, "Çıktı", &fmt_int(p.total_completion_tokens)))
            .child(stat(theme, "Önbellek", &fmt_int(p.total_cached_tokens)))
            .child(stat(
                theme,
                "Maliyet",
                &p.estimated_cost_usd
                    .map(fmt_usd)
                    .unwrap_or_else(|| "Fiyat yok".to_string()),
            )),
    );
    if p.estimated_cost_usd.is_none() {
        card = card.child(note(
            theme,
            "Doğrulanmış fiyat yok; maliyet 0 $ demek değildir.",
        ));
    }
    if let Some(obs) = p.observed_at.as_deref().filter(|o| !o.is_empty()) {
        card = card.child(note(theme, &format!("Son kota gözlemi: {}", obs)));
    }
    card
}
