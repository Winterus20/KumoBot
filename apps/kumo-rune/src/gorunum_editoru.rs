//! Appearance editor (plan 11 D16, task-27): bot başına görünüm formu --
//! body / hue / mood seçimi ve fotoğraf data URL alanı.
//!
//! Giriş noktaları:
//! - RailTab::Appearance ("Görünüm", state.rs ALL) -- rail ve komut paleti
//!   bot_list.rs / settings.rs dosyalarına dokunmadan buraya ulaşır.
//! - Settings hattı bu ekranı sonra kendi bölümünün içine de gömebilir:
//!   gorunum_editoru::render(s, kit, theme) çağrısı yeterlidir; bot
//!   seçimi AppState::select_bot üzerinden akar ve taslağı yeniden tohumlar
//!   (state.rs sync_appearance_draft).
//!
//! Kaydetme yolu (doğrulandı): UiCommand::UpdateAppearance -> worker,
//! kumo-client update_bot çağrısında yalnızca appearance taşıyan bir
//! UpdateBotRequest gönderir (PATCH /api/bots/{id}); dönen BotProfile
//! ClientEvent::BotUpdated olarak gelir ve taslağı yeniden tohumlar.
//!
//! Dürüst eksikler: Pinlenmiş rev'de doğrulanmış bir dosya seçici yüzeyi
//! yok; fotoğraf data URL olarak yapıştırılır (yerel doğrulama
//! kumo-proto APPEARANCE_IMAGE_MAX_CHARS sınırına göre yapılır). Fotoğraf
//! data URL'leri burada önizleme için çözülmez -- bu dilimde doğrulanmış
//! bayt-from-image öğesi yoktur; kaydedilen fotoğraf bot listesindeki
//! avatar yuvasında görünür.

use kumo_proto::{APPEARANCE_BODY_IDS, APPEARANCE_HUE_PRESETS, APPEARANCE_IMAGE_MAX_CHARS, BotProfile};
use rune::tok::type_;
use rune::{col, el, row, text, El, ScrollSpec, Transition};
use rune_kit::{Button, ButtonVariant, Divider, Kit, TextInput};

use crate::avatar::definition::{hue_to_rgb, resolve_body, resolve_body_color, AvatarMood};
use crate::avatar::motion::AvatarState;
use crate::mot;
use crate::state::AppState;
use crate::theme::{body_style, with_alpha, UiTheme};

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
        .child(text(label).font(type_::SECTION).color(theme.text_secondary));
    if !hint.is_empty() {
        c = c.child(text(hint.to_string()).font(type_::LABEL).color(theme.text_faint).wrap());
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
        .radius(20.0)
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
                .child(text(initial).font(type_::TITLE).color(theme.text_secondary))
                .child(text("Fotoğraf").font(type_::MONO_CAPTION).color(theme.text_faint)),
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
    for chunk in ids.chunks(4) {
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
                    .w(118.0)
                    .h(34.0)
                    .radius(8.0)
                    .fill(fill)
                    .border(1.0, border)
                    .center()
                    .on_press(move |st: &mut AppState| {
                        st.appearance_body_id = id_owned.clone();
                    })
                    .child(text(label).font(type_::LABEL).color(ink).truncate()),
            );
        }
        out = out.child(r);
    }
    out
}

fn hue_picker(s: &AppState, theme: &UiTheme) -> El {
    let mut r = row().key("appearance-hues").gap(8.0).center_y();
    let auto_selected = s.appearance_hue.is_none();
    r = r.child(
        el()
            .key("appearance-hue-auto")
            .role("button")
            .label("Renk tonu: Otomatik")
            .focusable(true)
            .w(84.0)
            .h(36.0)
            .radius(18.0)
            .fill(if auto_selected { theme.selected_fill } else { theme.inset })
            .border(1.0, if auto_selected { theme.accent } else { theme.border })
            .center()
            .on_press(|st: &mut AppState| st.appearance_hue = None)
            .child(
                text("Otomatik")
                    .font(type_::LABEL)
                    .color(if auto_selected { theme.accent } else { theme.text_secondary }),
            ),
    );
    for h in APPEARANCE_HUE_PRESETS.iter().copied() {
        let selected = s.appearance_hue == Some(h);
        let fill = rgb_color(hue_to_rgb(h as f32));
        r = r.child(
            el()
                .key(format!("appearance-hue-{h}"))
                .role("button")
                .label(format!("Renk tonu: {h} derece"))
                .focusable(true)
                .size(40.0, 40.0)
                .radius(20.0)
                .fill(fill)
                .border(if selected { 2.0 } else { 1.0 }, if selected { theme.text } else { theme.border })
                .center()
                .on_press(move |st: &mut AppState| st.appearance_hue = Some(h))
                .child(text(format!("{h}")).font(type_::MONO_CAPTION).color(theme.card)),
        );
    }
    r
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
        .radius(18.0)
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
                .h(28.0)
                .px(12.0)
                .radius(14.0)
                .fill(fill)
                .center()
                .on_press(move |st: &mut AppState| {
                    st.appearance_mood = value.map(str::to_string);
                })
                .child(text(label).font(type_::LABEL).color(ink)),
        );
    }
    seg
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let profile: Option<&BotProfile> = s.selected_bot_profile();
    let mut root = col()
        .key("appearance-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(20.0)
        .py(16.0)
        .gap(12.0)
        .fill(theme.canvas);

    root = root.child(
        col()
            .key("appearance-header")
            .gap(2.0)
            .child(text("Görünüm").font(type_::TITLE).color(theme.text))
            .child(
                text(
                    profile
                        .map(|p| format!("{} botunun görünümü", p.name))
                        .unwrap_or_else(|| "Bir bot için görünüm".to_string()),
                )
                .font(type_::LABEL)
                .color(theme.text_secondary),
            ),
    );

    if let Some(err) = &s.appearance_error {
        root = root.child(text(err.clone()).font(body_style()).color(theme.danger).wrap());
    } else if let Some(note) = &s.appearance_saved_note {
        root = root.child(text(note.clone()).font(body_style()).color(theme.success).wrap());
    }

    if profile.is_none() {
        root = root.child(
            text("Önce botlar listesinden bir bot seçin; görünüm seçili bot için düzenlenir.")
                .font(body_style())
                .color(theme.text_secondary)
                .wrap(),
        );
        return root;
    }

    let validation = s.appearance_validation_error();
    let image_len = s.appearance_image_edit.text.trim().len();
    let dirty = s.appearance_is_dirty();

    let mut body = col().key("appearance-body").w_full().grow(1.0).min_h(0.0).gap(16.0);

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
                .font(type_::MONO_CAPTION)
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
                .h(36.0)
                .px(10.0)
                .radius(6.0)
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
                        .build(kit)
                        .key("appearance-image-input"),
                ),
        )
        .child(
            text(format!(
                "{} / {} karakter · boş bırakırsanız fotoğraf kullanılmaz",
                image_len, APPEARANCE_IMAGE_MAX_CHARS
            ))
            .font(type_::MONO_CAPTION)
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
                .font(body_style())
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
                    })
                    .build(kit),
            ),
    );
    body = body.child(photo);

    body = body.child(
        row()
            .key("appearance-actions")
            .gap(8.0)
            .center_y()
            .child(
                Button::new(if s.appearance_saving { "Kaydediliyor…" } else { "Görünümü kaydet" })
                    .variant(ButtonVariant::Submit)
                    .on_press(|st: &mut AppState| {
                        if !st.appearance_saving {
                            st.save_appearance();
                        }
                    })
                    .build(kit),
            )
            .child(
                Button::new("Kaydedileni geri yükle")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.reload_appearance_draft())
                    .build(kit),
            )
            .child(
                Button::new("Otomatiğe dön")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|st: &mut AppState| st.reset_appearance_to_automatic())
                    .build(kit),
            ),
    );

    root.child(Divider::horizontal().build(kit)).child(
        col()
            .key("appearance-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(body),
    )
}
