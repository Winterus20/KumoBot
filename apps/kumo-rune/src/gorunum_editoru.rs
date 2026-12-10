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

use crate::avatar::definition::{hue_to_rgb, resolve_body, resolve_body_color, AvatarMood};
use crate::avatar::motion::AvatarState;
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
    } else {
        let body_id = if draft.body_id.is_empty() { None } else { Some(draft.body_id.as_str()) };
        let def = resolve_body(body_id);
        let hue = draft.hue.map(|h| h as f32);
        let rgb = resolve_body_color(hue, &def.id, &bot_id);
        let mood = AvatarMood::resolve(draft.mood.as_deref());
        tile = tile.child(
            crate::avatar::render::bot_avatar_el(&def, 104.0, rgb, AvatarState::Idle, mood)
                .key("appearance-preview-avatar")
                .transition(Transition::opacity().springs(mot::pair(mot::settle()))),
        );
    }
    tile
}

fn body_picker(s: &AppState, theme: &UiTheme) -> El {
    let mut out = col().key("appearance-bodies").gap(6.0);
    let mut ids: Vec<&str> = vec![""];
    ids.extend(APPEARANCE_BODY_IDS.iter().copied());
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
            r = r.child(
                el()
                    .key(format!("appearance-body-{label}"))
                    .role("button")
                    .label(format!("Gövde: {label}"))
                    .focusable(true)
                    .focus_ring(FOCUS_RING_WIDTH, FOCUS_RING_OFFSET, theme.focus_ring)
                    .w(148.0)
                    .h(34.0)
                    .radius(radius::ROW)
                    .fill(fill)
                    .border(1.0, border)
                    .center()
                    .on_press(move |st: &mut AppState| {
                        st.appearance_body_id = id_owned.clone();
                        st.commit_appearance_now();
                    })
                    .child(text(label).font(ts::LABEL).color(ink).truncate()),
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

    let validation = s.appearance_validation_error();
    let image_len = s.appearance_image_edit.text.trim().len();
    let dirty = s.appearance_is_dirty();

    let mut body = col().key("appearance-body").w_full().gap(16.0);

    let mut mood_col = col().gap(6.0).child(section_title(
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

    body = body.child(
        col()
            .gap(6.0)
            .child(section_title(
                theme,
                "Gövde",
                "Otomatik, cloud silüetine düşer. Bazı gövdeler bu sürümde cloud olarak görünür.",
            ))
            .child(body_picker(s, theme)),
    );

    body = body.child(
        col()
            .gap(6.0)
            .child(section_title(theme, "Renk tonu", "Otomatik, bot kimliğinden veya galeri renginden gelir."))
            .child(hue_picker(s, theme)),
    );

    let mut photo = col()
        .gap(6.0)
        .child(section_title(
            theme,
            "Fotoğraf",
            "data:image/ data URL yapıştırın (dosya seçici yok). Fotoğraf, üretilen gövdenin yerine geçer.",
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

    // No actions row (no Kaydet): picker changes already committed
    // immediately, and the photo field commits on blur/Enter/clear.
    root.child(body)
}