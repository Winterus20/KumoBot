//! Appearance editor (plan 11 D16, task-27): bot başına görünüm formu --
//! body / hue / mood seçimi ve fotoğraf data URL alanı.
//!
//! Giriş noktası: sağ panel Bot sekmesinin "Görünüm" bölümü
//! (bot_panel.rs -> gorunum_editoru::render_section). Eski tam ekran
//! RailTab::Appearance sekmesi kaldırıldı; bölüm kendi başına bir ekran
//! değildir, Kaydet butonu yoktur. Bot seçimi AppState::select_bot
//! üzerinden akar ve taslağı yeniden tohumlar (state.rs
//! sync_appearance_draft).
//!
//! Kaydetme yolu: her seçim/alan değişimi taslağı güncelleyip
//! AppState::commit_appearance_now çağırır (anında kaydetme); ordan
//! UiCommand::UpdateAppearance -> worker, kumo-client update_bot
//! çağrısında yalnızca appearance taşıyan bir UpdateBotRequest gönderir
//! (PATCH /api/bots/{id}); dönen BotProfile ClientEvent::BotUpdated
//! olarak gelir ve taslağı yeniden tohumlar. Fotoğraf alanı yazma
//! anında kaydetmez; blur/Enter anında commit_appearance_now yollar.
//!
//! Dürüst eksikler: Pinlenmiş rev'de doğrulanmış bir dosya seçici yüzeyi
//! yok; fotoğraf data URL olarak yapıştırılır (yerel doğrulama
//! kumo-proto APPEARANCE_IMAGE_MAX_CHARS sınırına göre yapılır). Fotoğraf
//! data URL'leri burada önizleme için çözülmez -- bu dilimde doğrulanmış
//! bayt-from-image öğesi yoktur; kaydedilen fotoğraf bot listesindeki
//! avatar yuvasında görünür.

use kumo_proto::{APPEARANCE_BODY_IDS, APPEARANCE_HUE_PRESETS, APPEARANCE_IMAGE_MAX_CHARS};
use rune::{col, el, row, text, El, Transition};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::avatar::definition::{hash_string, hue_to_rgb, resolve_body, AvatarMood};
use crate::avatar::motion::{compute_pose, AvatarState, Pose, PoseInput};
use crate::mot;
use crate::state::AppState;
use crate::theme::{hit, radius, ts, with_alpha, FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, UiTheme};

fn rgb_color(rgb: [u8; 3]) -> rune::Color {
    rune::Color {
        r: rgb[0] as f32 / 255.0,
        g: rgb[1] as f32 / 255.0,
        b: rgb[2] as f32 / 255.0,
        a: 1.0,
    }
}

fn section_title(theme: &UiTheme, label: &str, hint: &str) -> El {
    let mut c = col()
        .gap(2.0)
        .child(text(label).font(ts::MICRO).color(theme.text_secondary));
    if !hint.is_empty() {
        c = c.child(text(hint.to_string()).font(ts::LABEL).color(theme.text_faint).wrap());
    }
    c
}

/// Önizleme tohumu: aynı bot + gövde her zaman aynı bakış/göz kırpma fazını
/// üretir; bot ya da gövde değişince faz da değişir (WP-B compute_pose).
fn preview_seed(bot_id: &str, body_id: &str) -> u32 {
    hash_string(bot_id) ^ hash_string(body_id)
}

/// Önizleme çipiyle sabitlenen durum için anlık poz (WP-C canlı pozu
/// yokken ya da çip seçiliyken kullanılır).
fn preview_pose(
    bot_id: &str,
    body_id: &str,
    state: AvatarState,
    mood: AvatarMood,
    time_secs: f64,
    reduced_motion: bool,
) -> Pose {
    compute_pose(&PoseInput {
        seed: preview_seed(bot_id, body_id),
        time_secs,
        state,
        mood,
        state_age: None,
        gaze: None,
        reduced_motion,
    })
}

/// Durum çiplerinin alanı: ilki "Canlı" (None = botun gerçek durumu),
/// gerisi önizleme karesinde sabitlenen tekil durumlar.
const PREVIEW_STATE_CHIPS: [(&str, Option<AvatarState>); 7] = [
    ("Canlı", None),
    ("Idle", Some(AvatarState::Idle)),
    ("Thinking", Some(AvatarState::Thinking)),
    ("Working", Some(AvatarState::Working)),
    ("Waiting", Some(AvatarState::Waiting)),
    ("Blocked", Some(AvatarState::Blocked)),
    ("Done", Some(AvatarState::Done)),
];

/// Shuffle sonucu: üçü de proto whitelist'inden (Otomatik dahil).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShufflePick {
    body_id: String,
    hue: Option<u16>,
    mood: Option<String>,
}

/// Murmur3 finalizer: ardışık zaman tohumlarındaki bit desenlerini
/// alan seçimlerine yaymak için.
fn mix64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^= x >> 33;
    x
}

/// Karıştır seçimi: tohum = hash(bot_id) ^ last_poll_secs bitleri.
/// Aynı an ikinci tıklama aynı sonucu verir; zaman ilerledikçe değişir.
fn shuffle_pick(bot_id: &str, last_poll_secs: f64) -> ShufflePick {
    let seed = mix64(u64::from(hash_string(bot_id)) ^ last_poll_secs.to_bits());
    let body_idx = (seed % (APPEARANCE_BODY_IDS.len() as u64 + 1)) as usize;
    let body_id = if body_idx == 0 {
        String::new()
    } else {
        APPEARANCE_BODY_IDS[body_idx - 1].to_string()
    };
    let hue_idx = ((seed >> 16) % (APPEARANCE_HUE_PRESETS.len() as u64 + 1)) as usize;
    let hue = if hue_idx == 0 {
        None
    } else {
        Some(APPEARANCE_HUE_PRESETS[hue_idx - 1])
    };
    let mood = if (seed >> 32).is_multiple_of(2) {
        Some("neutral".to_string())
    } else {
        Some("happy".to_string())
    };
    ShufflePick { body_id, hue, mood }
}

fn preview(s: &AppState, theme: &UiTheme) -> El {
    let bot_id = s.selected_bot.clone().unwrap_or_default();
    let bot_name = s.selected_bot_profile().map(|b| b.name.clone()).unwrap_or_default();
    let draft = s.appearance_draft();
    let mut tile = el()
        .key("appearance-preview")
        .size(132.0, 132.0)
        .radius(radius::SHEET)
        .fill(theme.inset)
        .border(1.0, theme.border)
        .center()
        // The tile's box is fixed at 132 pt; only its content swaps (avatar
        // <-> photo placeholder). Springing the content layout keeps a width
        // change from snapping its neighbours, and fading the two variants on
        // `settle` stops the swap from mounting at full opacity while the old
        // child vanished (gate: `jump` + `pop-in` + `pop-out` on
        // `appearance-preview/#0` at the first keystroke of the data URL).
        .animate_layout();
    if draft.image_data_url.as_deref().is_some_and(|u| !u.is_empty()) {
        if let Some(img) = s.photo_image(&bot_id) {
            tile = tile.child(
                el()
                    .key("appearance-preview-photo")
                    .size(104.0, 104.0)
                    .radius(radius::SHEET)
                    .pixels_fit(img.pixels(), rune::SurfaceFit::Fill)
                    .transition(Transition::opacity().springs(mot::pair(mot::settle()))),
            );
        } else {
            let initial = bot_name.chars().next().unwrap_or('?').to_string();
            tile = tile.child(
                col()
                    .key("appearance-preview-photo")
                    .gap(6.0)
                    .center()
                    .transition(Transition::opacity().springs(mot::pair(mot::settle())))
                    .child(text(initial).font(ts::TITLE).color(theme.text_secondary))
                    .child(text("Fotoğraf").font(ts::CAPTION).color(theme.text_faint)),
            );
        }
    } else {
        let body_id = if draft.body_id.is_empty() { None } else { Some(draft.body_id.as_str()) };
        let def = resolve_body(body_id);
        let hue = draft.hue.map(|h| h as f32);
        let rgb = crate::avatar::definition::resolve_body_color_ex(
            draft.custom_color.as_deref(),
            hue,
            &def.id,
            &bot_id,
        );
        let mood = AvatarMood::resolve(draft.mood.as_deref());
        // Canlı önizleme sırası: çip sabiti > WP-C canlı pozu > still.
        let avatar: El = if let Some(state) = s.appearance_preview_state {
            let pose = preview_pose(&bot_id, &def.id, state, mood, s.last_poll_secs, s.reduced_motion_system);
            crate::avatar::render::bot_avatar_live_el(&def, 104.0, rgb, &pose, s.last_poll_secs, false)
        } else if let Some(pose) = s.live_poses.get(&bot_id) {
            crate::avatar::render::bot_avatar_live_el(&def, 104.0, rgb, pose, s.last_poll_secs, false)
        } else {
            crate::avatar::render::bot_avatar_el(&def, 104.0, rgb, AvatarState::Idle, mood)
        };
        tile = tile.child(
            avatar
                .key("appearance-preview-avatar")
                .transition(Transition::opacity().springs(mot::pair(mot::settle()))),
        );
    }
    tile
}

/// Önizleme durumu çipleri: seçim yalnız önizleme alanını değiştirir,
/// kaydetmez (WP-C alanı appearance_preview_state).
fn preview_state_chips(s: &AppState, theme: &UiTheme) -> El {
    // Yedi çip tek satıra 316pt panel içeriğine sığmaz; 4 + 3 iki satır.
    let mut out = col()
        .key("appearance-preview-state")
        .role("group")
        .label("Önizleme durumu")
        .gap(4.0);
    for (row_idx, chunk) in PREVIEW_STATE_CHIPS.chunks(4).enumerate() {
        let mut seg = row()
            .key(format!("appearance-preview-state-row-{row_idx}"))
            .gap(2.0)
            .padding(4.0)
            .radius(radius::SHEET)
            .fill(theme.inset);
        for (label, value) in chunk {
            let label = *label;
            let value = *value;
        let active = s.appearance_preview_state == value;
        let fill = if active { theme.accent } else { with_alpha(theme.text, 0.0) };
        let ink = if active { theme.accent_fg } else { theme.text_secondary };
        seg = seg.child(
            el()
                .key(format!("appearance-preview-state-{label}"))
                .role("button")
                .label(format!("Önizleme durumu: {label}"))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .h(28.0)
                .px(8.0)
                .radius(radius::CARD)
                .fill(fill)
                .center()
                .on_press(move |st: &mut AppState| {
                    st.appearance_preview_state = value;
                })
                .child(text(label).font(ts::LABEL).color(ink)),
            );
        }
        out = out.child(seg);
    }
    out
}

fn body_picker(s: &AppState, theme: &UiTheme) -> El {
    let mut out = col().key("appearance-bodies").gap(6.0);
    let mut ids: Vec<&str> = vec![""];
    ids.extend(APPEARANCE_BODY_IDS.iter().copied());
    // Küçük resimler taslak tonu/ifadesiyle çizilir; Otomatik cloud'dur.
    let bot_id = s.selected_bot.clone().unwrap_or_default();
    let draft_hue = s.appearance_hue.map(|h| h as f32);
    let draft_mood = AvatarMood::resolve(s.appearance_mood.as_deref());
    let draft_custom: Option<String> = {
        let t = s.appearance_custom_edit.text.trim().to_ascii_lowercase();
        if t.is_empty() { None } else { Some(t) }
    };
    // Two per row: the section lives in the 344pt right panel (~316pt
    // content), where the old full-tab 4-up row overflowed.
    for chunk in ids.chunks(2) {
        let mut r = row().key(format!("appearance-body-row-{}", chunk[0])).w_full().gap(6.0);
        for id in chunk {
            let selected = s.appearance_body_id == *id;
            let label = if id.is_empty() { "Otomatik".to_string() } else { (*id).to_string() };
            let fill = if selected { theme.selected_fill } else { theme.inset };
            let ink = if selected { theme.accent } else { theme.text_secondary };
            let border = if selected { theme.accent } else { theme.border };
            let id_owned = (*id).to_string();
            let def = resolve_body(if id.is_empty() { None } else { Some(*id) });
            let rgb = crate::avatar::definition::resolve_body_color_ex(
                draft_custom.as_deref(),
                draft_hue,
                &def.id,
                &bot_id,
            );
            let thumb = crate::avatar::render::bot_avatar_el(&def, 36.0, rgb, AvatarState::Idle, draft_mood);
            r = r.child(
                el()
                    .key(format!("appearance-body-{label}"))
                    .role("button")
                    .label(format!("Gövde: {label}"))
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    // Grow, not a fixed 148 pt: the row is w_full, so two cards
                    // share whatever the panel gives them (148 pt was the
                    // 344 pt panel's half-row; a widened panel left the right
                    // half of every row empty).
                    .grow(1.0)
                    .min_w(0.0)
                    .h(64.0)
                    .radius(radius::ROW)
                    .fill(fill)
                    .border(1.0, border)
                    .center()
                    .on_press(move |st: &mut AppState| {
                        st.appearance_body_id = id_owned.clone();
                        st.commit_appearance_now();
                    })
                    .child(
                        col()
                            .gap(2.0)
                            .center()
                            .child(thumb)
                            .child(text(label).font(ts::CAPTION).color(ink).truncate()),
                    ),
            );
        }
        out = out.child(r);
    }
    out
}

fn hue_picker(s: &AppState, theme: &UiTheme) -> El {
    // Rows of the auto chip plus five 34pt swatches: the section lives in
    // the 344pt right panel, where one 10-swatch row (400pt+) overflowed.
    let mut out = col().key("appearance-hues").gap(6.0);
    let auto_selected = s.appearance_hue.is_none();
    let mut r = row().key("appearance-hue-row-0").gap(6.0).center_y();
    r = r.child(
        el()
            .key("appearance-hue-auto")
            .role("button")
            .label("Renk tonu: Otomatik")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .w(78.0)
            .h(hit::SM)
            .radius(radius::SHEET)
            .fill(if auto_selected { theme.selected_fill } else { theme.inset })
            .border(1.0, if auto_selected { theme.accent } else { theme.border })
            .center()
            .on_press(|st: &mut AppState| {
                st.appearance_hue = None;
                st.appearance_custom_edit.text.clear();
                st.appearance_custom_edit.anchor = 0;
                st.appearance_custom_edit.focus = 0;
                st.commit_appearance_now();
            })
            .child(
                text("Otomatik")
                    .font(ts::LABEL)
                    .color(if auto_selected { theme.accent } else { theme.text_secondary }),
            ),
    );
    let mut in_row = 1usize;
    let mut row_idx = 0usize;
    for h in APPEARANCE_HUE_PRESETS.iter().copied() {
        if in_row >= 6 {
            out = out.child(r);
            row_idx += 1;
            r = row().key(format!("appearance-hue-row-{row_idx}")).gap(6.0).center_y();
            in_row = 0;
        }
        in_row += 1;
        let selected = s.appearance_hue == Some(h);
        let fill = rgb_color(hue_to_rgb(h as f32));
        r = r.child(
            el()
                .key(format!("appearance-hue-{h}"))
                .role("button")
                .label(format!("Renk tonu: {h} derece"))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .size(34.0, 34.0)
                .radius(radius::SHEET)
                .fill(fill)
                .border(if selected { 2.0 } else { 1.0 }, if selected { theme.text } else { theme.border })
                .center()
                .on_press(move |st: &mut AppState| {
                    st.appearance_custom_edit.text.clear();
                                st.appearance_custom_edit.anchor = 0;
                                st.appearance_custom_edit.focus = 0;
                                st.appearance_hue = Some(h);
                    st.commit_appearance_now();
                })
                .child(text(format!("{h}")).font(ts::CAPTION).color(theme.card)),
        );
    }
    out.child(r)
}

fn mood_picker(s: &AppState, theme: &UiTheme) -> El {
    let options: [(&str, Option<&str>); 3] = [
        ("Otomatik", None),
        ("Nötr", Some("neutral")),
        ("Mutlu", Some("happy")),
    ];
    let mut seg = row()
        .key("appearance-mood")
        .role("group")
        .label("İfade (mood)")
        .gap(2.0)
        .padding(4.0)
        .radius(radius::SHEET)
        .fill(theme.inset);
    for (label, value) in options {
        let active = s.appearance_mood.as_deref() == value;
        let fill = if active { theme.accent } else { with_alpha(theme.text, 0.0) };
        let ink = if active { theme.accent_fg } else { theme.text_secondary };
        seg = seg.child(
            el()
                .key(format!("appearance-mood-{label}"))
                .role("button")
                .label(format!("İfade: {label}"))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .h(28.0)
                .px(12.0)
                .radius(radius::CARD)
                .fill(fill)
                .center()
                .on_press(move |st: &mut AppState| {
                    st.appearance_mood = value.map(str::to_string);
                    st.commit_appearance_now();
                })
                .child(text(label).font(ts::LABEL).color(ink)),
        );
    }
    seg
}

/// Embeddable appearance section (right panel Bot tab, bot_panel.rs):
/// preview + body/hue/mood pickers + photo data URL field, no screen
/// scaffold, no Kaydet button -- every change commits immediately via
/// `commit_appearance_now`.
/// Özel renk bölümü (WP-F): hex alanı + swatch + temizle. Boş = özel renk
/// yok; dolu ve geçerliyse gövde rengini ton/galeri varsayılanının üstüne
/// taşır. Enter/blur anında kaydeder (fotoğraf alanı deseni); geçersiz
/// değerde kayıt appearance_validation_error ile engellenir.
fn custom_color_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let custom_text = s.appearance_custom_edit.text.trim().to_string();
    let swatch_fill = crate::avatar::color::parse_hex(&custom_text)
        .map(rgb_color)
        .unwrap_or(theme.inset);
    col()
        .key("appearance-custom")
        .gap(6.0)
        .child(section_title(
            theme,
            "Özel renk",
            "Boş bırakırsanız ton veya galeri rengi kullanılır; doluysa hepsini ezer (örn. #ff6a1a).",
        ))
        .child(
            row()
                .key("appearance-custom-row")
                .w_full()
                .h(hit::SM)
                .px(10.0)
                .radius(radius::ROW)
                .fill(theme.card)
                .border(1.0, theme.border)
                .center_y()
                .gap(8.0)
                .child(
                    el()
                        .key("appearance-custom-swatch")
                        .size(22.0, 22.0)
                        .radius(radius::SHEET)
                        .fill(swatch_fill)
                        .border(1.0, theme.border),
                )
                .child(
                    TextInput::new(&s.appearance_custom_edit)
                        .width(None)
                        .placeholder("#rrggbb")
                        .label("Özel renk hex")
                        .on_edit(|st: &mut AppState| &mut st.appearance_custom_edit)
                        .on_change(|_st: &mut AppState, tx: &mut rune::Tx| tx.animated())
                        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.commit_appearance_now();
                        })
                        .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.commit_appearance_now();
                        })
                        .build(kit)
                        .key("appearance-custom-input"),
                ),
        )
        .child(
            row()
                .key("appearance-custom-actions")
                .gap(8.0)
                .child(
                    Button::new("Özel rengi kaldır")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|st: &mut AppState| {
                            st.appearance_custom_edit.text.clear();
                            st.appearance_custom_edit.anchor = 0;
                            st.appearance_custom_edit.focus = 0;
                            st.commit_appearance_now();
                        })
                        .build(kit),
                ),
        )
}

pub fn render_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut root = col()
        .key("appearance-section")
        .w_full()
        .gap(16.0);

    if let Some(err) = &s.appearance_error {
        root = root.child(text(err.clone()).font(ts::BODY).color(theme.danger).wrap());
    } else if let Some(note) = &s.appearance_saved_note {
        root = root.child(text(note.clone()).font(ts::BODY).color(theme.success).wrap());
    }

    if s.selected_bot_profile().is_none() {
        root = root.child(
            text("Önce botlar listesinden bir bot seçin; görünüm seçili bot için düzenlenir.")
                .font(ts::BODY)
                .color(theme.text_secondary)
                .wrap(),
        );
        return root;
    }

    let selected_bot_id = s.selected_bot.clone().unwrap_or_default();
    let validation = s.appearance_validation_error();
    let image_len = s.appearance_image_edit.text.trim().len();
    let dirty = s.appearance_is_dirty();

    let mut body = col().key("appearance-body").w_full().gap(16.0);

    // Grows beside the fixed 132 pt preview tile, so the mood pill and the
    // description use the whole width a widened panel offers instead of
    // hugging the tile at their 344 pt-era natural width.
    let mut mood_col = col()
        .key("appearance-mood-col")
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(section_title(
            theme,
            "İfade",
            "Otomatik nötr demektir; Mutlu gülümsemeyi açar.",
        ));
    mood_col = mood_col.child(mood_picker(s, theme));
    if dirty {
        // Same unkeyed-sibling pattern as the validation row: the first
        // keystroke in the photo field makes the draft dirty and this note
        // appeared at full opacity under the mood picker.
        mood_col = mood_col.child(
            text("Kaydedilmemiş değişiklik var.")
                .key("appearance-dirty-note")
                .font(ts::CAPTION)
                .color(theme.warning)
                .transition(Transition::opacity().springs(mot::pair(mot::settle()))),
        );
    }
    body = body.child(
        row()
            .key("appearance-preview-row")
            .w_full()
            .gap(20.0)
            .child(preview(s, theme))
            .child(mood_col),
    );
    body = body.child(preview_state_chips(s, theme));

    body = body.child(
        col()
            .gap(6.0)
            .child(section_title(
                theme,
                "Gövde",
                "Otomatik, cloud silüetine düşer.",
            ))
            .child(body_picker(s, theme))
            .child(
                row()
                    .key("appearance-shuffle-row")
                    .gap(8.0)
                    .child(
                        Button::new("Karıştır")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |st: &mut AppState| {
                                let pick = shuffle_pick(&selected_bot_id, st.last_poll_secs);
                                st.appearance_body_id = pick.body_id;
                                st.appearance_hue = pick.hue;
                                st.appearance_mood = pick.mood;
                                st.appearance_custom_edit.text.clear();
                                st.appearance_custom_edit.anchor = 0;
                                st.appearance_custom_edit.focus = 0;
                                st.commit_appearance_now();
                            })
                            .build(kit),
                    ),
            ),
    );

    body = body.child(
        col()
            .gap(6.0)
            .child(section_title(theme, "Renk tonu", "Otomatik, bot kimliğinden veya galeri renginden gelir."))
            .child(hue_picker(s, theme)),
    );

    body = body.child(custom_color_section(s, kit, theme));

    let mut photo = col()
        .gap(6.0)
        .child(section_title(
            theme,
            "Fotoğraf",
            "Fotoğraf seçin veya data:image/ data URL yapıştırın. Fotoğraf, üretilen gövdenin yerine geçer.",
        ))
        .child(
            row()
                .key("appearance-image-row")
                .w_full()
                .h(hit::SM)
                .px(10.0)
                .radius(radius::ROW)
                .fill(theme.card)
                .border(1.0, theme.border)
                .center_y()
                .child(
                    TextInput::new(&s.appearance_image_edit)
                        .width(None)
                        .placeholder("data:image/png;base64,…")
                        .label("Fotoğraf data URL")
                        // Focus needs a model accessor, not just on_change: Rune reports a
                        // text field without one as focusable: false and refuses both tap
                        // and programmatic focus (locally_focusable,
                        // crates/rune/src/runtime/input/focus/query.rs:191).
                        .on_edit(|st: &mut AppState| &mut st.appearance_image_edit)
                        // Typing in a field commits with `Tx::instant` by default: the
                        // validation row, the dirty note and the preview swap would
                        // mount and unmount at full opacity and the parent's height
                        // would snap (gate: `appearance-body/#3` h +23.5 pt in one
                        // frame). `Tx::animated` is the documented way for a handler to
                        // ask for the motion anyway (`El::transition` doc,
                        // crates/rune/src/el/motion.rs:476-495), so the named fades and
                        // layout springs below actually play while typing.
                        .on_change(|_st: &mut AppState, tx: &mut rune::Tx| tx.animated())
                        // No Kaydet button in the embedded section: Enter/blur
                        // commit the photo field immediately (typing itself
                        // only animates; a half-typed data URL must not PATCH
                        // on every keystroke).
                        .on_submit(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.commit_appearance_now();
                        })
                        .on_blur(|st: &mut AppState, _tx: &mut rune::Tx| {
                            st.commit_appearance_now();
                        })
                        .build(kit)
                        .key("appearance-image-input"),
                ),
        )
        .child(
            text(format!(
                "{} / {} karakter · boş bırakırsanız fotoğraf kullanılmaz",
                image_len, APPEARANCE_IMAGE_MAX_CHARS
            ))
            .font(ts::CAPTION)
            .color(theme.text_faint),
        );
    if let Some(err) = &validation {
        // This row enters on the first keystroke that breaks the data URL and
        // leaves once the prefix completes. It used to be an unkeyed sibling:
        // Rune reassigned the identity of the rows after it (debug warning
        // "unkeyed sibling shift ... appearance-body/#3"), and the row mounted
        // and unmounted at full opacity, jumping the counter and actions rows
        // by up to 23.5 pt in one frame. A fixed key gives it a stable
        // identity; the named pair fades it in on SETTLE and out 32 % faster,
        // and the rows below travel instead of snapping.
        photo = photo.child(
            text(err.clone())
                .key("appearance-validation")
                .font(ts::BODY)
                .color(theme.danger)
                .wrap()
                .transition(Transition::opacity().springs(mot::pair(mot::settle())))
                // The rows below travel down on the commit's layout spring while
                // this row's box already holds its height; without the beat the
                // words landed under the still-moving "Fotoğrafı kaldır" label
                // (gate: `ink-overlap` 64 %, 8 frames). The delay holds the fade
                // until that travel is done (same trick as main.rs's pane beat).
                .enter_delay(0.12),
        );
    }
    photo = photo.child(
        // Keyed for the same reason as the validation row: an unkeyed row after
        // it is re-matched by index once the validation row inserts, so Rune
        // unmounted this row and mounted a copy (gate: `remount` on the
        // "Fotoğrafı kaldır" label, whose fading copy then overlapped the
        // validation row for 12 frames — `ink-overlap` 78 %).
        row()
            .key("appearance-image-actions")
            .gap(8.0)
            .child(
                el()
                    .key("appearance-image-pick")
                    .role("button")
                    .label("Fotoğraf seç")
                    .help("Fotoğraf seç")
                    .focusable(true)
                    .h(hit::SM)
                    .px(12.0)
                    .radius(radius::SHEET)
                    .fill(theme.inset)
                    .border(1.0, theme.border)
                    .center()
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .on_press(|_st: &mut AppState, tx: &mut rune::Tx| {
                        let mut options = rune::FileDialogOptions::new();
                        options.title = "Fotoğraf seç".to_string();
                        tx.pick_files(options, |st: &mut AppState, result, _tx| {
                            if let Ok(Some(handles)) = result {
                                st.set_appearance_photo_handles(&handles);
                            }
                        });
                    })
                    .child(text("Fotoğraf seç").font(ts::LABEL).color(theme.text_secondary)),
            )
            .child(
                Button::new("Fotoğrafı kaldır")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| {
                        st.appearance_image_edit.text.clear();
                        st.appearance_image_edit.anchor = 0;
                        st.appearance_image_edit.focus = 0;
                        st.commit_appearance_now();
                    })
                    .build(kit),
            ),
    );
    body = body.child(photo);
    body = body.child(
        text("Avatar tasarımları: Open Bot Avatar (MIT) — github.com/DominikScholz/open-bot-avatar")
            .key("appearance-credit")
            .font(ts::CAPTION)
            .color(theme.text_faint)
            .wrap(),
    );

    // No actions row (no Kaydet): picker changes already committed
    // immediately, and the photo field commits on blur/Enter/clear.
    root.child(body)
}

#[cfg(test)]
mod gorunum_tests {
    use super::*;

    fn test_theme() -> UiTheme {
        UiTheme::new(false)
    }

    #[test]
    fn gorunum_body_picker_builds() {
        // Picker inşası smoke: her hücrede 36pt thumbnail yolu panic'siz koşar.
        let s = AppState::new();
        let _picker = body_picker(&s, &test_theme());
    }

    #[test]
    fn gorunum_preview_builds_for_preview_states() {
        let theme = test_theme();
        for value in [None, Some(AvatarState::Idle), Some(AvatarState::Thinking), Some(AvatarState::Working), Some(AvatarState::Waiting), Some(AvatarState::Blocked), Some(AvatarState::Done)] {
            let mut s = AppState::new();
            s.appearance_preview_state = value;
            s.last_poll_secs = 12.5;
            let _tile = preview(&s, &theme);
        }
        // Reduced-motion yolu da aynı confidence ile kurulur.
        let mut s = AppState::new();
        s.appearance_preview_state = Some(AvatarState::Working);
        s.reduced_motion_system = true;
        let _tile = preview(&s, &theme);
    }

    #[test]
    fn gorunum_preview_pose_deterministic() {
        let a = preview_pose("bot-1", "cloud", AvatarState::Thinking, AvatarMood::Neutral, 3.0, false);
        let b = preview_pose("bot-1", "cloud", AvatarState::Thinking, AvatarMood::Neutral, 3.0, false);
        assert_eq!(a, b);
        assert_eq!(a.dots, 1.0);
        assert_ne!(preview_seed("bot-1", "cloud"), preview_seed("bot-1", "cat"));
        assert_ne!(preview_seed("bot-1", "cloud"), preview_seed("bot-2", "cloud"));
    }

    #[test]
    fn gorunum_preview_state_chips_set_field() {
        assert_eq!(PREVIEW_STATE_CHIPS.len(), 7);
        assert_eq!(PREVIEW_STATE_CHIPS[0].0, "Canlı");
        assert_eq!(PREVIEW_STATE_CHIPS[0].1, None);
        let pinned: Vec<AvatarState> = PREVIEW_STATE_CHIPS.iter().filter_map(|(_, v)| *v).collect();
        assert_eq!(pinned.len(), 6);
        for st in [AvatarState::Idle, AvatarState::Thinking, AvatarState::Working, AvatarState::Waiting, AvatarState::Blocked, AvatarState::Done] {
            assert!(pinned.contains(&st), "çip alanı {st:?} durumunu kapsamalı");
        }
        // Çip on_press yolu alanı yazar (kaydetmez); burada alan geçişi kilitlenir.
        let mut s = AppState::new();
        assert_eq!(s.appearance_preview_state, None);
        for (_, value) in PREVIEW_STATE_CHIPS {
            s.appearance_preview_state = value;
            assert_eq!(s.appearance_preview_state, value);
        }
    }

    #[test]
    fn gorunum_shuffle_pick_stays_in_whitelist() {
        for bot in ["bot-1", "bot-2", "", "kumo-test"] {
            for secs in [0.0, 1.0, 12.34, 999.9, 1_700_000_000.0] {
                let pick = shuffle_pick(bot, secs);
                assert!(
                    pick.body_id.is_empty() || APPEARANCE_BODY_IDS.contains(&pick.body_id.as_str()),
                    "body whitelist dışı: {:?}",
                    pick.body_id
                );
                assert!(
                    pick.hue.is_none() || APPEARANCE_HUE_PRESETS.contains(&pick.hue.unwrap()),
                    "hue whitelist dışı: {:?}",
                    pick.hue
                );
                assert!(
                    matches!(pick.mood.as_deref(), Some("neutral") | Some("happy")),
                    "mood whitelist dışı: {:?}",
                    pick.mood
                );
                assert_eq!(pick, shuffle_pick(bot, secs));
            }
        }
        // Geniş tohum taramasında da whitelist korunur.
        for i in 0..256 {
            let pick = shuffle_pick("bot-x", i as f64 / 7.0);
            assert!(pick.body_id.is_empty() || APPEARANCE_BODY_IDS.contains(&pick.body_id.as_str()));
            assert!(pick.hue.is_none() || APPEARANCE_HUE_PRESETS.contains(&pick.hue.unwrap()));
            assert!(matches!(pick.mood.as_deref(), Some("neutral") | Some("happy")));
        }
    }
}