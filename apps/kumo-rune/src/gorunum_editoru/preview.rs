use super::*;

fn rgb_color(rgb: [u8; 3]) -> rune::Color {
    rune::Color {
        r: rgb[0] as f32 / 255.0,
        g: rgb[1] as f32 / 255.0,
        b: rgb[2] as f32 / 255.0,
        a: 1.0,
    }
}

pub(super) fn section_title(theme: &UiTheme, label: &str, hint: &str) -> El {
    let mut c = col()
        .gap(2.0)
        .child(text(label).font(ts::MICRO).color(theme.text_secondary));
    if !hint.is_empty() {
        c = c.child(
            text(hint.to_string())
                .font(ts::LABEL)
                .color(theme.text_faint)
                .wrap(),
        );
    }
    c
}

/// Önizleme tohumu: aynı bot + gövde her zaman aynı bakış/göz kırpma fazını
/// üretir; bot ya da gövde değişince faz da değişir (WP-B compute_pose).
pub(super) fn preview_seed(bot_id: &str, body_id: &str) -> u32 {
    hash_string(bot_id) ^ hash_string(body_id)
}

/// Önizleme çipiyle sabitlenen durum için anlık poz (WP-C canlı pozu
/// yokken ya da çip seçiliyken kullanılır).
pub(super) fn preview_pose(
    bot_id: &str,
    body_id: &str,
    state: AvatarState,
    mood: AvatarMood,
    time_secs: f64,
    reduced_motion: bool,
    gaze: Option<(f32, f32, f32)>,
) -> Pose {
    compute_pose(&PoseInput {
        seed: preview_seed(bot_id, body_id),
        time_secs,
        state,
        mood,
        state_age: None,
        gaze,
        reduced_motion,
        idle_motion: true,
    })
}

/// Durum çiplerinin alanı: ilki "Canlı" (None = botun gerçek durumu),
/// gerisi önizleme karesinde sabitlenen tekil durumlar.
pub(super) const PREVIEW_STATE_CHIPS: [(&str, Option<AvatarState>); 7] = [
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
pub(super) struct ShufflePick {
    pub(super) body_id: String,
    pub(super) hue: Option<u16>,
    pub(super) mood: Option<String>,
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
pub(super) fn shuffle_pick(bot_id: &str, last_poll_secs: f64) -> ShufflePick {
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

pub(super) fn preview(s: &AppState, theme: &UiTheme) -> El {
    let bot_id = s.selected_bot.clone().unwrap_or_default();
    let bot_name = s
        .selected_bot_profile()
        .map(|b| b.name.clone())
        .unwrap_or_default();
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
    if draft
        .image_data_url
        .as_deref()
        .is_some_and(|u| !u.is_empty())
    {
        if let Some(img) = s.photo_image(&bot_id) {
            tile = tile.child(
                el().key("appearance-preview-photo")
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
        let body_id = if draft.body_id.is_empty() {
            None
        } else {
            Some(draft.body_id.as_str())
        };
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
        // The chip pose takes the same pointer gaze the live path
        // springs toward, so the preview tracks the mouse in every mode.
        // Sprung chip gaze: reuse the live avatar follow springs (they
        // already ease toward this pointer via appearance_follow in
        // tick) instead of the raw OS pointer gaze, which jumped with
        // every pointer event and made the preview shake. Raw gaze is
        // only a first-frame fallback before any tick created the live
        // avatar.
        // When a live avatar exists its sprung output is authoritative
        // even at rest (None): falling back to raw gaze whenever the
        // springs rest would snap the chip pose at the tile edge.
        let chip_gaze = match s.live_avatars.get(&bot_id) {
            Some(live) => crate::avatar::follow::follow_gaze(live.follow()),
            None => match (s.pointer_window, s.avatar_boxes.get(&bot_id).copied()) {
                (Some(pointer), Some(box_)) => {
                    let (x, y) = crate::avatar::follow::pointer_gaze(
                        pointer,
                        box_,
                        (def.eyes.x / 100.0, def.eyes.y / 100.0),
                    );
                    Some((x, y, 1.0))
                }
                _ => None,
            },
        };
        let avatar: El = if let Some(state) = s.appearance_preview_state {
            // Motion off (OS reduced or the persisted Avatar hareketi
            // switch): still pose for the chipped state, no pointer gaze.
            let motion_off = s.avatar_motion_off();
            let pose = preview_pose(
                &bot_id,
                &def.id,
                state,
                mood,
                s.last_poll_secs,
                motion_off,
                if motion_off { None } else { chip_gaze },
            );
            crate::avatar::render::bot_avatar_live_el(
                &def,
                104.0,
                rgb,
                &pose,
                s.last_poll_secs,
                false,
            )
        } else if let Some(pose) = s.live_poses.get(&bot_id) {
            crate::avatar::render::bot_avatar_live_el(
                &def,
                104.0,
                rgb,
                pose,
                s.last_poll_secs,
                false,
            )
        } else {
            crate::avatar::render::bot_avatar_el(&def, 104.0, rgb, AvatarState::Idle, mood)
        };
        let hover_id = bot_id.clone();
        let avatar = avatar.on_pointer_move_local(move |s: &mut AppState, p, tx| {
            s.avatar_boxes.insert(
                hover_id.clone(),
                (p.window_x - p.x, p.window_y - p.y, p.w, p.h),
            );
            s.avatar_hover_bot = Some(hover_id.clone());
            tx.live_only();
            tx.request_poll();
        });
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
pub(super) fn preview_state_chips(s: &AppState, theme: &UiTheme) -> El {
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
            let fill = if active {
                theme.accent
            } else {
                with_alpha(theme.text, 0.0)
            };
            let ink = if active {
                theme.accent_fg
            } else {
                theme.text_secondary
            };
            seg = seg.child(
                el().key(format!("appearance-preview-state-{label}"))
                    .role("button")
                    .label(format!("Önizleme durumu: {label}"))
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .h(28.0)
                    .px(8.0)
                    .radius(radius::CARD)
                    .fill(fill)
                    .hover(theme.hover_fill)
                    .token_hover_motion(mot::hover(), mot::hover())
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

pub(super) fn body_picker(s: &AppState, theme: &UiTheme) -> El {
    let mut out = col().key("appearance-bodies").gap(6.0);
    let mut ids: Vec<&str> = vec![""];
    ids.extend(APPEARANCE_BODY_IDS.iter().copied());
    // Küçük resimler taslak tonu/ifadesiyle çizilir; Otomatik cloud'dur.
    let bot_id = s.selected_bot.clone().unwrap_or_default();
    let draft_hue = s.appearance_hue.map(|h| h as f32);
    let draft_mood = AvatarMood::resolve(s.appearance_mood.as_deref());
    let draft_custom: Option<String> = {
        let t = s.appearance_custom_edit.text.trim().to_ascii_lowercase();
        if t.is_empty() {
            None
        } else {
            Some(t)
        }
    };
    // Two per row: the section lives in the 344pt right panel (~316pt
    // content), where the old full-tab 4-up row overflowed.
    for chunk in ids.chunks(2) {
        let mut r = row()
            .key(format!("appearance-body-row-{}", chunk[0]))
            .w_full()
            .gap(6.0);
        for id in chunk {
            let selected = s.appearance_body_id == *id;
            let label = if id.is_empty() {
                "Otomatik".to_string()
            } else {
                (*id).to_string()
            };
            let fill = if selected {
                theme.selected_fill
            } else {
                theme.inset
            };
            let ink = if selected {
                theme.accent
            } else {
                theme.text_secondary
            };
            let border = if selected { theme.accent } else { theme.border };
            let id_owned = (*id).to_string();
            let def = resolve_body(if id.is_empty() { None } else { Some(*id) });
            let rgb = crate::avatar::definition::resolve_body_color_ex(
                draft_custom.as_deref(),
                draft_hue,
                &def.id,
                &bot_id,
            );
            let thumb = crate::avatar::render::bot_avatar_el(
                &def,
                36.0,
                rgb,
                AvatarState::Idle,
                draft_mood,
            );
            r = r.child(
                el().key(format!("appearance-body-{label}"))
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
                    .hover(theme.hover_fill)
                    .token_hover_motion(mot::hover(), mot::hover())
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

pub(super) fn hue_picker(s: &AppState, theme: &UiTheme) -> El {
    // Rows of the auto chip plus five 34pt swatches: the section lives in
    // the 344pt right panel, where one 10-swatch row (400pt+) overflowed.
    let mut out = col().key("appearance-hues").gap(6.0);
    let auto_selected = s.appearance_hue.is_none();
    let mut r = row().key("appearance-hue-row-0").gap(6.0).center_y();
    r = r.child(
        el().key("appearance-hue-auto")
            .role("button")
            .label("Renk tonu: Otomatik")
            .focusable(true)
            .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
            .w(78.0)
            .h(hit::SM)
            .radius(radius::SHEET)
            .fill(if auto_selected {
                theme.selected_fill
            } else {
                theme.inset
            })
            .border(
                1.0,
                if auto_selected {
                    theme.accent
                } else {
                    theme.border
                },
            )
            .hover(theme.hover_fill)
            .token_hover_motion(mot::hover(), mot::hover())
            .center()
            .on_press(|st: &mut AppState| {
                st.appearance_hue = None;
                st.appearance_custom_edit.text.clear();
                st.appearance_custom_edit.anchor = 0;
                st.appearance_custom_edit.focus = 0;
                st.commit_appearance_now();
            })
            .child(text("Otomatik").font(ts::LABEL).color(if auto_selected {
                theme.accent
            } else {
                theme.text_secondary
            })),
    );
    let mut in_row = 1usize;
    let mut row_idx = 0usize;
    for h in APPEARANCE_HUE_PRESETS.iter().copied() {
        if in_row >= 6 {
            out = out.child(r);
            row_idx += 1;
            r = row()
                .key(format!("appearance-hue-row-{row_idx}"))
                .gap(6.0)
                .center_y();
            in_row = 0;
        }
        in_row += 1;
        let selected = s.appearance_hue == Some(h);
        let fill = rgb_color(hue_to_rgb(h as f32));
        r = r.child(
            el().key(format!("appearance-hue-{h}"))
                .role("button")
                .label(format!("Renk tonu: {h} derece"))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .size(34.0, 34.0)
                .radius(radius::SHEET)
                .fill(fill)
                .border(
                    if selected { 2.0 } else { 1.0 },
                    if selected { theme.text } else { theme.border },
                )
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

pub(super) fn mood_picker(s: &AppState, theme: &UiTheme) -> El {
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
        let fill = if active {
            theme.accent
        } else {
            with_alpha(theme.text, 0.0)
        };
        let ink = if active {
            theme.accent_fg
        } else {
            theme.text_secondary
        };
        seg = seg.child(
            el().key(format!("appearance-mood-{label}"))
                .role("button")
                .label(format!("İfade: {label}"))
                .focusable(true)
                .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                .h(28.0)
                .px(12.0)
                .radius(radius::CARD)
                .fill(fill)
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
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
pub(super) fn custom_color_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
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
                .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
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
                        .plain()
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
