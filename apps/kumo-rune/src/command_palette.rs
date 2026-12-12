//! Command palette (design/spec.md section 3.8): Ctrl+K opens, arrows move,
//! Enter runs, Escape closes. Rendered as an absolute Popover-material card
//! over the shell; the chat flow underneath keeps streaming.

use rune::{col, el, row, text, El, Key, MotionIntent, SystemMaterial};
use rune_kit::{Kit, TextInput};

use crate::mot;
use crate::state::AppState;
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, win_w: f32) -> El {
    let items = s.palette_items();
    let mut list = col().key("palette-list").gap(2.0);
    if items.is_empty() {
        list = list.child(
            text("Sonuç yok")
                .font(ts::LABEL)
                .color(theme.text_secondary),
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
                // Authored motion (motion gate): COMPOSITE = the selection pill
                // and the label over it are one visual; OVERSHOOT = the row
                // token's ~1 % bounce on the pill's travel.
                .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
                .center_y()
                .on_press(move |st: &mut AppState| st.palette_run(i));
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
            list = list.child(
                entry
                    // Keyed so the selection pill mounting as the row's first child
                    // moves the label's index instead of remounting it: an unkeyed
                    // label is rebuilt on every arrow key, which the motion gate
                    // reports as `remount` ("Yeni sohbet leaves as a copy mounts").
                    .child(
                        col().key(format!("palette-label-{i}")).grow(1.0).child(
                            text(item.label.clone())
                                .font(ts::LABEL)
                                .color(theme.text)
                                .truncate(),
                        ),
                    )
                    .child(
                        // On the overlay level, faint ink falls under 4.5:1, so the
                        // hint takes the secondary tier instead.
                        text(item.hint.clone())
                            .key(format!("palette-hint-{i}"))
                            .font(ts::CAPTION)
                            .color(theme.text_secondary),
                    ),
            );
        }
    }

    col()
        .key("command-palette")
        .role("dialog")
        .label("Komut paleti")
        // Narrow (<600pt): the fixed 360pt offset + 560pt card sits entirely
        // off a 412pt window, so the card spans the window minus margins.
        .absolute(if narrow { 16.0 } else { 360.0 }, 16.0)
        .w(if narrow {
            (win_w - 32.0).max(0.0)
        } else {
            560.0
        })
        .gap(8.0)
        .padding(10.0)
        .radius(radius::CARD)
        // Level 4: the palette is the topmost surface, so it takes the overlay
        // tone, the strongest shadow in the app and a hairline edge.
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .shadow(12.0, 40.0, theme.shadow_color())
        .border(1.0, theme.border)
        .child(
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
                    |st: &mut AppState, ev: &rune::KeyEvent, _tx: &mut rune::Tx| -> bool {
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
                                st.palette_run(i);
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
        )
        .child(list)
}
