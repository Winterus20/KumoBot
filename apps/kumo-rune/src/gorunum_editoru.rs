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
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

mod preview;

#[cfg(test)]
mod tests;

use preview::{
    body_picker, custom_color_section, hue_picker, mood_picker, preview, preview_state_chips,
    section_title, shuffle_pick,
};

pub fn render_section(s: &AppState, kit: &Kit, theme: &UiTheme) -> El {
    let mut root = col().key("appearance-section").w_full().gap(16.0);

    if let Some(err) = &s.appearance_error {
        root = root.child(text(err.clone()).font(ts::BODY).color(theme.danger).wrap());
    } else if let Some(note) = &s.appearance_saved_note {
        root = root.child(
            text(note.clone())
                .font(ts::BODY)
                .color(theme.success)
                .wrap(),
        );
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
                row().key("appearance-shuffle-row").gap(8.0).child(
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
            .child(section_title(
                theme,
                "Renk tonu",
                "Otomatik, bot kimliğinden veya galeri renginden gelir.",
            ))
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
                .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
                .center_y()
                .child(
                    TextInput::new(&s.appearance_image_edit)
                        .width(None)
                        .plain()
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
                el().key("appearance-image-pick")
                    .role("button")
                    .label("Fotoğraf seç")
                    .help("Fotoğraf seç")
                    .focusable(true)
                    .h(hit::SM)
                    .px(12.0)
                    .radius(radius::SHEET)
                    .fill(theme.inset)
                    .border(1.0, theme.border)
                    .hover(theme.hover_fill)
                    .token_hover_motion(mot::hover(), mot::hover())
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
                    .child(
                        text("Fotoğraf seç")
                            .font(ts::LABEL)
                            .color(theme.text_secondary),
                    ),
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
        text(
            "Avatar tasarımları: Open Bot Avatar (MIT) — github.com/DominikScholz/open-bot-avatar",
        )
        .key("appearance-credit")
        .font(ts::CAPTION)
        .color(theme.text_faint)
        .wrap(),
    );

    // No actions row (no Kaydet): picker changes already committed
    // immediately, and the photo field commits on blur/Enter/clear.
    root.child(body)
}
