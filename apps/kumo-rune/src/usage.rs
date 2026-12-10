//! Usage screen (Phase 3, plan 11 D16): subscription quota windows as
//! progress bars, per-provider token/cost totals, and the aggregated
//! telemetry summary served by kumod (GET /api/telemetry, refreshed via
//! POST /api/telemetry/refresh through kumo-client).
//!
//! Honesty rules (kumo-proto telemetry.rs):
//! - A quota percentage is remaining entitlement, never money: bars show
//!   a "%X kaldı" text (never color alone) and are never summed with costs.
//! - remaining_percentage None renders "Sınırsız"/"Bilinmiyor", not 0%.
//! - A provider without a verified price (estimated_cost_usd None)
//!   shows "Fiyat yok", never $0.
//! - Loading / not-yet-loaded / empty / error / offline are distinct
//!   states; a failed refresh keeps the last good summary behind an
//!   error banner instead of dropping it.

use std::sync::Arc;

use kumo_proto::{ProviderUsageSummary, QuotaSummary, TelemetrySummary};
use rune::{col, el, row, text, Edge, El, MotionIntent, ScrollSpec, Transition};
use rune_kit::{Button, ButtonVariant, Kit, Progress, Spinner};

use crate::mot;
use crate::state::{AppState, ConnectionStatus, UiCommand};
use crate::theme::{radius, ts, with_alpha, UiTheme};

pub fn render(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme) -> El {
    let mut root = col()
        .key("usage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(theme.canvas)
        .px(24.0)
        .py(20.0)
        .gap(16.0)
        .child(header(s, kit, theme));
    if s.connection == ConnectionStatus::Offline && s.usage.is_some() {
        root = root.child(
            row()
                .key("usage-offline-banner")
                .role("status")
                .label("Çevrimdışı")
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(radius::ROW)
                .gap(8.0)
                .fill(with_alpha(theme.danger, 0.12))
                .center_y()
                .child(
                    text("Çevrimdışı: gösterilen veriler son başarılı yenilemeden kalma.")
                        .font(ts::LABEL)
                        .color(theme.text)
                        .wrap(),
                )
                // The banner mounts when the connection drops (data, not input): open
                // it from its top edge on the settle pair instead of dropping 30 pt of
                // layout into the screen in one frame (motion gate: excursion on
                // usage-body + ink-overlap under it, 2026-12-10).
                .transition(
                    Transition::reveal(Edge::Top)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::settle())),
                ),
        );
    }
    root.child(body(s, kit, theme))
}

fn header(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let label = if s.usage_loading {
        "Yenileniyor…"
    } else {
        "Yenile"
    };
    row()
        .key("usage-header")
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_h(0.0)
                .gap(4.0)
                .child(text("Kullanım").font(ts::TITLE).color(theme.text))
                .child(
                    text("Kota pencereleri ve telemetri özeti. Kota yüzdeleri paraya çevrilmez; bilinmeyen yüzde 0 gibi gösterilmez.")
                        .font(ts::LABEL)
                        .color(theme.text_secondary)
                        .wrap(),
                ),
        )
        .child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .disabled(s.usage_loading)
                .on_press(|st: &mut AppState| st.request_usage_refresh())
                .build(kit),
        )
}

fn body(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    if s.usage.is_none() {
        if s.usage_loading {
            return loading_panel(kit, theme);
        }
        if let Some(err) = s.usage_error.as_deref() {
            return error_panel(err, kit, theme);
        }
        if s.connection == ConnectionStatus::Offline {
            return offline_panel(kit, theme);
        }
        return not_loaded_panel(kit, theme);
    }
    let summary = s.usage.as_ref().expect("usage checked above");
    if is_empty(summary) {
        return empty_panel(kit, theme);
    }
    let mut out = col()
        .key("usage-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(16.0)
        // The body moves down when a banner opens above it: that is a layout step
        // the app means, so declare it (travel = no bounce) instead of letting the
        // inherited row spring overshoot it by 43 pt.
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
        .scroll(ScrollSpec::default());
    if let Some(err) = s.usage_error.as_deref() {
        out = out.child(stale_banner(err, theme));
    }
    out = out.child(summary_section(summary, theme));
    if let Some(q) = &summary.quota {
        out = out.child(overall_quota(q, kit, theme));
    }
    out.child(providers_section(summary, kit, theme))
}

fn centered(key: &str, theme: &UiTheme, inner: El) -> El {
    row()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .child(
            col()
                .key(format!("{}-inner", key))
                // min(440, available): w_full+max_w clamps the fixed column
                // to the real main width on narrow windows.
                .w_full()
                .max_w(440.0)
                .gap(10.0)
                .center()
                .child(inner),
        )
        .fill(theme.canvas)
}

fn panel_texts(theme: &UiTheme, title: &str, title_color: rune::Color, body: &str) -> El {
    col()
        .w_full()
        .gap(10.0)
        .center()
        .child(text(title.to_string()).font(ts::TITLE).color(title_color))
        .child(text(body.to_string()).font(ts::BODY).color(theme.text_secondary).wrap())
}

fn loading_panel(kit: &Kit, theme: &UiTheme) -> El {
    centered(
        "usage-loading",
        theme,
        col()
            .gap(12.0)
            .center()
            .child(Spinner::new().color(theme.accent).build(kit))
            .child(
                text("Kullanım verisi yükleniyor…")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            )
            .child(
                text("Kota pencereleri ve telemetri özeti getiriliyor.")
                    .font(ts::CAPTION)
                    .color(theme.text_faint),
            ),
    )
}

fn error_panel(err: &str, kit: &Kit, theme: &UiTheme) -> El {
    centered(
        "usage-error",
        theme,
        col()
            .gap(10.0)
            .center()
            .child(panel_texts(
                theme,
                "Kullanım verisi yüklenemedi",
                theme.danger,
                err,
            ))
            .child(
                Button::new("Tekrar dene")
                    .variant(ButtonVariant::Submit)
                    .on_press(|st: &mut AppState| st.request_usage_refresh())
                    .build(kit),
            ),
    )
}

fn offline_panel(kit: &Kit, theme: &UiTheme) -> El {
    centered(
        "usage-offline",
        theme,
        col()
            .gap(10.0)
            .center()
            .child(panel_texts(
                theme,
                "Çevrimdışı",
                theme.danger,
                "Bağlantı kapalıyken kullanım verisi çekilemez. Bağlantı dönünce Yenile düğmesini kullanın.",
            ))
            .child(
                row()
                    .gap(8.0)
                    .center()
                    .child(
                        Button::new("Yeniden bağlan")
                            .variant(ButtonVariant::Submit)
                            .on_press(|st: &mut AppState| {
                                st.connection = ConnectionStatus::Connecting;
                                st.send_command(UiCommand::Reconnect);
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new("Yenile")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|st: &mut AppState| st.request_usage_refresh())
                            .build(kit),
                    ),
            ),
    )
}

fn not_loaded_panel(kit: &Kit, theme: &UiTheme) -> El {
    centered(
        "usage-not-loaded",
        theme,
        col()
            .gap(10.0)
            .center()
            .child(panel_texts(
                theme,
                "Henüz yüklenmedi",
                theme.text,
                "Kullanım verisi açılışta otomatik çekilir. Hâlâ boşsa Yenile düğmesini kullanın.",
            ))
            .child(
                Button::new("Yenile")
                    .variant(ButtonVariant::Submit)
                    .on_press(|st: &mut AppState| st.request_usage_refresh())
                    .build(kit),
            ),
    )
}

fn empty_panel(kit: &Kit, theme: &UiTheme) -> El {
    centered(
        "usage-empty",
        theme,
        col()
            .gap(10.0)
            .center()
            .child(panel_texts(
                theme,
                "Henüz telemetri kaydı yok",
                theme.text,
                "Botlar kullanıldıkça token, maliyet ve kota gözlemleri burada belirir. Yenile düğmesi kumod'dan güncel özeti çeker.",
            ))
            .child(
                Button::new("Yenile")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.request_usage_refresh())
                    .build(kit),
            ),
    )
}

fn stale_banner(err: &str, theme: &UiTheme) -> El {
    row()
        .key("usage-stale-error")
        .role("status")
        .label("Yenileme hatası")
        .w_full()
        .px(12.0)
        .py(8.0)
        .radius(radius::ROW)
        .gap(8.0)
        .fill(with_alpha(theme.warning, 0.14))
        .center_y()
        .child(
            text(format!("Son yenileme başarısız oldu: {}", err))
                .font(ts::LABEL)
                .color(theme.text)
                .wrap(),
        )
}

fn summary_section(t: &TelemetrySummary, theme: &UiTheme) -> El {
    let mut panel = col()
        .key("usage-summary")
        .w_full()
        .gap(12.0)
        .padding(14.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .shadow(4.0, 16.0, theme.shadow_color())
        .child(text("Telemetri özeti").font(ts::MICRO).color(theme.text_secondary))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(stat(theme, "Girdi tokenları", &fmt_int(t.total_prompt_tokens)))
                .child(stat(theme, "Çıktı tokenları", &fmt_int(t.total_completion_tokens)))
                .child(stat(theme, "Önbellek tokenları", &fmt_int(t.total_cached_tokens))),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(stat(theme, "Tahmini maliyet", &fmt_usd(t.estimated_cost_usd)))
                .child(stat(theme, "Aktif bot", &fmt_int(u64::from(t.active_bots))))
                .child(stat(theme, "Aktif eklenti", &fmt_int(u64::from(t.active_plugins)))),
        );
    if t.cost_unknown_records > 0 {
        panel = panel.child(note(
            theme,
            &format!(
                "{} kayıtta doğrulanmış fiyat yok; toplam maliyet alt sınırdır.",
                fmt_int(t.cost_unknown_records)
            ),
        ));
    }
    if t.estimated_usage_records > 0 {
        panel = panel.child(note(
            theme,
            &format!(
                "{} kayıt yerel tahmindir; sağlayıcı bildirimi değildir.",
                fmt_int(t.estimated_usage_records)
            ),
        ));
    }
    panel
}

fn stat(theme: &UiTheme, label: &str, value: &str) -> El {
    col()
        .grow(1.0)
        .min_h(0.0)
        .gap(2.0)
        .child(text(label.to_string()).font(ts::LABEL).color(theme.text_secondary))
        .child(text(value.to_string()).font(ts::TITLE).color(theme.text))
}

fn note(theme: &UiTheme, text: &str) -> El {
    rune::text(text.to_string())
        .font(ts::CAPTION)
        .color(theme.text_faint)
        .wrap()
}

fn overall_quota(q: &QuotaSummary, kit: &Kit, theme: &UiTheme) -> El {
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
fn quota_bar(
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

fn quota_details(used: Option<u64>, size: Option<u64>, reset_at: Option<&str>) -> Vec<String> {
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

fn providers_section(t: &TelemetrySummary, kit: &Kit, theme: &UiTheme) -> El {
    let mut out = col()
        .key("usage-providers")
        .w_full()
        .gap(10.0)
        .child(text("Sağlayıcılar").font(ts::MICRO).color(theme.text_secondary));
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
        .child(text(p.rail_id.clone()).font(ts::TITLE).color(theme.text).truncate())
        .child(el().grow(1.0));
    if p.estimated {
        head = head.child(text("tahminî").font(ts::LABEL).color(theme.warning));
    }
    if let Some(w) = p.wallet_usd {
        head = head.child(
            text(format!("Cüzdan: {}", fmt_usd(w)))
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
    }
    if let Some(n) = p.today_requests {
        head = head.child(
            text(format!("Bugün: {} istek", fmt_int(n)))
                .font(ts::LABEL)
                .color(theme.text_secondary),
        );
    }

    let mut card = col()
        .key(format!("usage-provider-{}", p.rail_id))
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .shadow(4.0, 16.0, theme.shadow_color())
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
    card = card.child(
        row()
            .w_full()
            .gap(12.0)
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
        card = card.child(note(theme, "Doğrulanmış fiyat yok; maliyet 0 $ demek değildir."));
    }
    if let Some(obs) = p.observed_at.as_deref().filter(|o| !o.is_empty()) {
        card = card.child(note(theme, &format!("Son kota gözlemi: {}", obs)));
    }
    card
}

fn window_label(raw: &str) -> String {
    match raw {
        "5h" => "5 saat".to_string(),
        "weekly" => "Haftalık".to_string(),
        "monthly" => "Aylık".to_string(),
        "wallet" => "Cüzdan".to_string(),
        "plan" => "Plan".to_string(),
        "free" => "Ücretsiz".to_string(),
        "credits" => "Kredi".to_string(),
        "session_credits" => "Oturum kredisi".to_string(),
        "requests" => "İstek".to_string(),
        "quota" => "Kota".to_string(),
        other => other.to_string(),
    }
}

fn is_empty(t: &TelemetrySummary) -> bool {
    t.total_prompt_tokens == 0
        && t.total_completion_tokens == 0
        && t.total_cached_tokens == 0
        && t.estimated_cost_usd == 0.0
        && t.providers.is_empty()
        && t.quota.is_none()
}

/// Turkish grouping: 128400 -> 128.400.
fn fmt_int(n: u64) -> String {
    let digits = n.to_string();
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(*b as char);
    }
    out
}

/// Turkish money: 1.84 -> $1,84 and 1234.5 -> $1.234,50.
fn fmt_usd(v: f64) -> String {
    if !v.is_finite() {
        return "—".to_string();
    }
    let sign = if v < 0.0 { "-" } else { "" };
    let cents = (v.abs() * 100.0).round() as u64;
    format!("{}${},{:02}", sign, fmt_int(cents / 100), cents % 100)
}

fn fmt_pct(p: f64) -> String {
    let p = p.clamp(0.0, 100.0);
    if (p - p.round()).abs() < 0.001 {
        format!("%{}", p.round() as i64)
    } else {
        format!("%{}", format!("{:.1}", p).replace('.', ","))
    }
}