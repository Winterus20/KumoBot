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
use rune_kit::{Button, ButtonVariant, Divider, Kit, Progress, Spinner};

use crate::mot;
use crate::state::{AppState, ConnectionStatus, UiCommand};
use crate::theme::{radius, ts, with_alpha, UiTheme};

mod providers;
mod quota;

use providers::providers_section;
use quota::overall_quota;

pub fn render(s: &AppState, kit: &Arc<Kit>, theme: &UiTheme) -> El {
    let mut root = col()
        .key("usage")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(theme.surface)
        .child(header(s, kit, theme))
        .child(Divider::horizontal().build(kit));
    if s.connection == ConnectionStatus::Offline && s.usage.is_some() {
        root = root.child(
            row()
                .key("usage-offline-banner")
                .role("status")
                .label("Çevrimdışı")
                .w_full()
                .px(24.0)
                .py(10.0)
                .gap(8.0)
                .fill(with_alpha(theme.danger, 0.12))
                .border_sides([0.0, 0.0, 1.0, 0.0], with_alpha(theme.danger, 0.28))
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
        .px(24.0)
        .py(16.0)
        .gap(12.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_h(0.0)
                .gap(4.0)
                .child(text("Kullanım").font(ts::DOC).color(theme.text))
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
    let mut content = col()
        .key("usage-content")
        .w_full()
        .max_w(960.0)
        .px(24.0)
        .py(20.0)
        .gap(16.0);
    if let Some(err) = s.usage_error.as_deref() {
        content = content.child(stale_banner(err, theme));
    }
    content = content.child(summary_section(summary, theme));
    if let Some(q) = &summary.quota {
        content = content.child(overall_quota(q, kit, theme));
    }
    content = content.child(providers_section(summary, kit, theme));
    col()
        .key("usage-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // The body moves down when a banner opens above it: that is a layout step
        // the app means, so declare it (travel = no bounce) instead of letting the
        // inherited row spring overshoot it by 43 pt.
        .motion(mot::travel())
        .motion_intent(MotionIntent::CUT | MotionIntent::STEP)
        .scroll(ScrollSpec::default())
        .child(col().key("usage-center").w_full().center().child(content))
}

fn centered(key: &str, theme: &UiTheme, inner: El) -> El {
    row()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(24.0)
        .py(20.0)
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
        .fill(theme.surface)
}

fn panel_texts(theme: &UiTheme, title: &str, title_color: rune::Color, body: &str) -> El {
    col()
        .w_full()
        .gap(10.0)
        .center()
        .child(text(title.to_string()).font(ts::TITLE).color(title_color))
        .child(
            text(body.to_string())
                .font(ts::BODY)
                .color(theme.text_secondary)
                .wrap(),
        )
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
        .transition(
            Transition::reveal(Edge::Top)
                .combined(Transition::opacity())
                .springs(mot::pair(mot::settle())),
        )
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
        .gap(10.0)
        .child(
            text("Telemetri özeti")
                .font(ts::MICRO)
                .color(theme.text_secondary),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(kpi_tile(
                    theme,
                    "Girdi tokenları",
                    &fmt_int(t.total_prompt_tokens),
                ))
                .child(kpi_tile(
                    theme,
                    "Çıktı tokenları",
                    &fmt_int(t.total_completion_tokens),
                ))
                .child(kpi_tile(
                    theme,
                    "Önbellek tokenları",
                    &fmt_int(t.total_cached_tokens),
                )),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .child(kpi_tile(
                    theme,
                    "Tahmini maliyet",
                    &fmt_usd(t.estimated_cost_usd),
                ))
                .child(kpi_tile(
                    theme,
                    "Aktif bot",
                    &fmt_int(u64::from(t.active_bots)),
                ))
                .child(kpi_tile(
                    theme,
                    "Aktif eklenti",
                    &fmt_int(u64::from(t.active_plugins)),
                )),
        );
    if t.cost_unknown_records > 0 || t.estimated_usage_records > 0 {
        let mut notes = col()
            .w_full()
            .gap(4.0)
            .padding(10.0)
            .radius(radius::ROW)
            .fill(theme.inset)
            .border(1.0, theme.border);
        if t.cost_unknown_records > 0 {
            notes = notes.child(note(
                theme,
                &format!(
                    "{} kayıtta doğrulanmış fiyat yok; toplam maliyet alt sınırdır.",
                    fmt_int(t.cost_unknown_records)
                ),
            ));
        }
        if t.estimated_usage_records > 0 {
            notes = notes.child(note(
                theme,
                &format!(
                    "{} kayıt yerel tahmindir; sağlayıcı bildirimi değildir.",
                    fmt_int(t.estimated_usage_records)
                ),
            ));
        }
        panel = panel.child(notes);
    }
    panel
}

fn kpi_tile(theme: &UiTheme, label: &str, value: &str) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(4.0)
        .padding(14.0)
        .radius(radius::CARD)
        .fill(theme.card)
        .border(1.0, theme.border)
        .hover_border(theme.border_strong)
        .token_hover_motion(mot::hover(), mot::hover())
        .child(
            text(label.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .truncate(),
        )
        .child(
            text(value.to_string())
                .font(ts::DOC)
                .color(theme.text)
                .truncate(),
        )
}

fn stat(theme: &UiTheme, label: &str, value: &str) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(4.0)
        .padding(10.0)
        .radius(radius::ROW)
        .fill(theme.inset)
        .border(1.0, theme.separator)
        .child(
            text(label.to_string())
                .font(ts::LABEL)
                .color(theme.text_secondary)
                .truncate(),
        )
        .child(
            text(value.to_string())
                .font(ts::DOC)
                .color(theme.text)
                .truncate(),
        )
}

fn note(theme: &UiTheme, text: &str) -> El {
    rune::text(text.to_string())
        .font(ts::CAPTION)
        .color(theme.text_faint)
        .wrap()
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
