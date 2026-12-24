//! Command palette (design/spec.md section 3.8): Ctrl+K opens, arrows move,
//! Enter runs, Escape closes. Rendered as a full-viewport scrim + centered
//! Popover-material card over the shell; the chat flow underneath keeps streaming.

use rune::{col, el, icon, row, text, El, Key, MotionIntent, SystemMaterial, Transition, Tx};
use rune_kit::{Kit, TextInput};

use crate::icons;
use crate::mot;
use crate::state::AppState;
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, win_w: f32) -> El {
    let items = s.palette_items();
    let mut list = col().key("palette-list").gap(2.0);
    if items.is_empty() {
        list = list.child(
            el().w_full().py(16.0).center().child(
                text("Sonuç yok")
                    .font(ts::LABEL)
                    .color(theme.text_secondary),
            ),
        );
    } else {
        for (i, item) in items.iter().enumerate() {
            let selected = i == s.palette_selected;
            let mut entry = row()
                .key(format!("palette-item-{i}"))
                .role("button")
                .label(item.label.clone())
                .focusable(true)
                .w_full()
                .h(hit::SM)
                .px(10.0)
                .gap(8.0)
                .radius(radius::ROW)
                .focus_ring(FOCUS_RING_WIDTH, -FOCUS_RING_OFFSET, theme.focus_ring)
                // Pointer feedback (docs/14-motion-plan.md slice 2): the base
                // stays transparent and the pointer gets theme.hover_fill on
                // the hover token, so the row tints in and out.
                .fill(with_alpha(theme.text, 0.0))
                .hover(theme.hover_fill)
                .token_hover_motion(mot::hover(), mot::hover())
                .press_scale(0.985)
                .token_press_motion(mot::press(), mot::press())
                // Authored motion (motion gate): COMPOSITE = the selection pill
                // and the label over it are one visual; OVERSHOOT = the row
                // token's ~1 % bounce on the pill's travel.
                .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
                .center_y()
                .on_press(move |st: &mut AppState, tx: &mut Tx| st.palette_run(i, tx));
            if selected {
                // ONE selection indicator for the whole list: the arrow keys
                // change palette_selected, so the old pill leaves and the new
                // one mounts in the same commit and Rune flies it there on
                // mot::row() (El::matched) instead of every row swapping its
                // own fill. pin(-px, 0, -px, 0) stretches it across the row's
                // outer box (the row keeps its 10 pt padding for the text);
                // first child + matched_in_place keep it behind the label.
                entry = entry.child(
                    el().key("palette-selection")
                        .matched("palette-selection")
                        .matched_in_place()
                        .matched_motion(mot::row())
                        .pin(Some(-10.0), Some(0.0), Some(-10.0), Some(0.0))
                        .radius(radius::ROW)
                        .fill(with_alpha(crate::bot_list::bot_accent_or(s, theme), 0.20)),
                );
            }
            // Keyed so the selection pill mounting as the row's first child
            // moves the label's index instead of remounting it: an unkeyed
            // label is rebuilt on every arrow key, which the motion gate
            // reports as `remount` ("Yeni sohbet leaves as a copy mounts").
            entry = entry.child(
                col()
                    .key(format!("palette-label-{i}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(item.label.clone())
                            .font(ts::LABEL)
                            .color(theme.text)
                            .truncate(),
                    ),
            );
            if !item.hint.is_empty() {
                // On the overlay level, faint ink falls under 4.5:1, so the
                // keycap hint takes the secondary tier instead.
                entry = entry.child(
                    el().key(format!("palette-hint-{i}"))
                        .px(6.0)
                        .py(2.0)
                        .radius(radius::ROW)
                        .fill(theme.inset)
                        .border(1.0, theme.separator)
                        .center()
                        .shrink_by(0.0)
                        .child(
                            text(item.hint.clone())
                                .font(ts::CAPTION)
                                .color(theme.text_secondary),
                        ),
                );
            }
            list = list.child(entry);
        }
    }

    let card_w = if narrow {
        (win_w - 32.0).max(0.0)
    } else {
        560.0
    };
    let card_x = ((win_w - card_w) / 2.0).max(16.0);
    let card_y = if narrow { 16.0 } else { 72.0 };

    let scrim = el()
        .key("palette-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(with_alpha(
            rune::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            0.45,
        ))
        .transition(Transition::opacity().springs(mot::pair(mot::popover())))
        .on_press(|st: &mut AppState| st.palette_open = false);

    let search_row = row()
        .key("palette-search-row")
        .w_full()
        .h(hit::SM)
        .px(6.0)
        .gap(8.0)
        .radius(radius::ROW)
        .focus_within_ring(FOCUS_RING_WIDTH, 0.0, theme.focus_ring)
        .center_y()
        .child(
            icon(&icons::MAGNIFYING_GLASS, 16.0)
                .color(theme.text_secondary)
                .shrink_by(0.0),
        )
        .child(
            col().grow(1.0).min_w(0.0).child(
                // Task-8 (palette focus): every arrow key, Enter and Escape goes
                // through this field's `TextInput::on_key`, so the card must open with
                // the editor focused. `.autofocus()` only marks the editor for a
                // modal/popover host (`El::autofocus`, crates/rune/src/el/focus.rs:761,
                // read by `El::modal` and `Cx::focus_into_popovers`); an absolute card
                // is neither, so main.rs hands focus over explicitly with
                // `Tx::focus_when_shown("palette-input")`. The key lives on the built
                // box because `TextInput` keys only its inner editor `"input"`.
                TextInput::new(&s.palette_edit)
                    .width(None)
                    .plain()
                    .placeholder("Komut ara…")
                    .label("Komut ara")
                    .autofocus()
                    // The accessor is what makes the editor focusable at all: Rune only
                    // takes focus on a text field with a model accessor
                    // (`locally_focusable`, crates/rune/src/runtime/input/focus/query.rs:191
                    // — `input.access.is_some()`). Without it the field is reported
                    // `focusable: false` in `--tree`, no click or hand-off can focus it,
                    // and the typed text never reaches `palette_edit` for `on_change`.
                    .on_edit(|st: &mut AppState| &mut st.palette_edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                        st.palette_query = st.palette_edit.text.clone();
                        st.palette_selected = 0;
                    })
                    .on_key(
                        |st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| -> bool {
                            match &ev.key {
                                Key::Down => {
                                    st.palette_move(true);
                                    true
                                }
                                Key::Up => {
                                    st.palette_move(false);
                                    true
                                }
                                Key::Enter => {
                                    let i = st.palette_selected;
                                    st.palette_run(i, tx);
                                    true
                                }
                                Key::Escape => {
                                    st.palette_open = false;
                                    true
                                }
                                _ => false,
                            }
                        },
                    )
                    .build(kit)
                    .key("palette-input"),
            ),
        );

    let card = col()
        .key("command-palette")
        .role("dialog")
        .label("Komut paleti")
        .absolute(card_x, card_y)
        .w(card_w)
        .gap(8.0)
        .padding(10.0)
        .radius(radius::CARD)
        // Level 4: the palette is the topmost surface, so it takes the overlay
        // tone, the strongest shadow in the app and a hairline edge.
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .shadow(12.0, 40.0, theme.shadow_color())
        .border(1.0, theme.border)
        .on_press(|_st: &mut AppState| {})
        .child(search_row)
        .child(
            el().key("palette-divider")
                .w_full()
                .h(1.0)
                .fill(theme.separator),
        )
        .child(list);

    el().key("palette-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(scrim)
        .child(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, ElementInfo, Env, Runtime};

    fn palette_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
        let theme = UiTheme::new(s.theme_pref.is_dark(cx.system_dark()));
        let kit = std::sync::Arc::new(theme.kit());
        let (win_w, _win_h) = cx.window_size();
        render(s, &kit, &theme, win_w < 600.0, win_w)
    }

    fn find(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key}"))
    }

    fn has_key(rt: &Runtime<AppState>, key: &str) -> bool {
        rt.elements()
            .into_iter()
            .any(|e| e.key.as_deref() == Some(key))
    }

    #[test]
    fn palette_is_centered_with_scrim_and_keycap_hints() {
        let mut s = AppState::new();
        s.palette_open = true;
        let mut rt = Runtime::new(s, palette_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        assert!(has_key(&rt, "palette-backdrop"));
        assert!(has_key(&rt, "palette-scrim"));
        assert!(has_key(&rt, "palette-search-row"));
        assert!(has_key(&rt, "palette-input"));
        assert!(has_key(&rt, "palette-divider"));
        assert!(has_key(&rt, "palette-list"));
        assert!(has_key(&rt, "palette-selection"));
        assert!(has_key(&rt, "palette-hint-0"));
        // Row order: "Yeni sohbet" (Ctrl+K), "Sohbette ara" (Ctrl+F), then
        // the panel toggle, which has no chord and therefore no badge.
        assert!(has_key(&rt, "palette-hint-1"), "Ctrl+F row carries its chord");
        assert!(!has_key(&rt, "palette-hint-2"), "empty hint omits badge");

        let card = find(&rt, "command-palette");
        assert_eq!(card.rect[0], 220.0, "centered horizontally at 1000pt");
        assert_eq!(card.rect[1], 72.0, "wide top offset");
        assert_eq!(card.rect[2], 560.0, "wide card width");

        // Pressing the scrim outside the card closes the palette.
        rt.pointer_move(10.0, 10.0);
        rt.pointer_down(10.0, 10.0);
        rt.pointer_up(10.0, 10.0);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.palette_open, "scrim click closes palette");
    }

    #[test]
    fn narrow_palette_spans_viewport_with_margins() {
        let mut s = AppState::new();
        s.palette_open = true;
        let mut rt = Runtime::new(s, palette_view, (412.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);

        let card = find(&rt, "command-palette");
        assert_eq!(card.rect[0], 16.0);
        assert_eq!(card.rect[1], 16.0);
        assert_eq!(card.rect[2], 380.0);
    }
}
