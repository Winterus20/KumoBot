//! In-chat search card (Ctrl+F): the command palette's visual language —
//! a full-viewport scrim plus a centered Popover-material card — with a
//! search field on top and the daemon's result rows under it. Every key
//! asks the daemon (no debounce, see `AppState::set_chat_search_query`),
//! ↑/↓ move the row cursor, Enter narrows the conversation to that
//! message (the timeline's focus view) and Escape closes the card.

use kumo_proto::MessageRole;
use rune::{
    col, el, icon, row, text, El, GrowthSpec, Key, MotionIntent, SystemMaterial, Transition,
};
use rune_kit::{Kit, TextInput};

use crate::icons;
use crate::mot;
use crate::state::{day_label, time_label, AppState, SearchStatus};
use crate::theme::{hit, radius, ts, with_alpha, UiTheme, FOCUS_RING_OFFSET, FOCUS_RING_WIDTH};

/// Speaker word of a result row; the product name for the assistant, the
/// same second person the composer uses for the user (COPY.md R1/R8).
fn speaker(role: MessageRole) -> &'static str {
    match role {
        MessageRole::User => "Sen",
        _ => "Kumo",
    }
}

/// Date of a result row: the day label plus its clock, whichever parts
/// the timestamp carries (both empty for a malformed stamp).
fn hit_date(stamp: &str) -> String {
    let day = day_label(stamp);
    let time = time_label(stamp);
    match (day.is_empty(), time.is_empty()) {
        (false, false) => format!("{day} · {time}"),
        (false, true) => day,
        (true, false) => time,
        (true, true) => String::new(),
    }
}

/// Scrolling the hit list with the keyboard: the card's viewport only
/// mounts the rows it can show, so a move past the fold asks the viewport
/// to bring the newly selected row into view (the header model pane's
/// `reveal_cursor_row` pattern in chat.rs).
fn reveal_search_row(s: &AppState, tx: &mut rune::Tx) {
    if s.chat_search.hits.is_empty() {
        return;
    }
    let key = format!("chat-search-item-{}", s.chat_search.selected);
    tx.scroll_into_view(key);
}

/// Uniform row height: the card's viewport virtualizes on it, so only the
/// rows that fit (plus the one the keyboard walked to) ever mount.
const ROW_H: f32 = 46.0;
/// Tallest the hit list grows before the wheel takes over: exactly six rows,
/// so no half-row can straddle the fold (a partially mounted row painted
/// below the card in the live capture).
const LIST_MAX_H: f32 = ROW_H * 6.0;

/// One result row: speaker word, a one-line snippet, the date. A single
/// line is what keeps every row the same height; the full text is what the
/// focus view opens, so truncating here loses nothing the row must show.
fn search_row(st: &AppState, theme: &UiTheme, i: usize) -> El {
    let Some(h) = st.chat_search.hits.get(i) else {
        return el().key(format!("chat-search-item-{i}")).h(0.0);
    };
    let selected = i == st.chat_search.selected;
    let role_word = speaker(h.role);
    let mut entry = row()
        .key(format!("chat-search-item-{i}"))
        .role("button")
        .label(format!("{role_word}: {}", h.snippet))
        .focusable(true)
        .w_full()
        .h(ROW_H - 2.0)
        .px(10.0)
        .gap(8.0)
        .radius(radius::ROW)
        .focus_ring(FOCUS_RING_WIDTH, -FOCUS_RING_OFFSET, theme.focus_ring)
        // Same pointer feedback and authored motion as the command
        // palette's rows: one selection pill travels between rows.
        .fill(with_alpha(theme.text, 0.0))
        .hover(theme.hover_fill)
        .token_hover_motion(mot::hover(), mot::hover())
        .press_scale(0.985)
        .token_press_motion(mot::press(), mot::press())
        .motion_intent(MotionIntent::COMPOSITE | MotionIntent::OVERSHOOT)
        .center_y()
        .on_press(move |st: &mut AppState, tx: &mut rune::Tx| {
            if st.focus_search_hit(i) {
                // The card leaves with the focus view: hand focus to its
                // back button so Escape/Enter keep working, and scroll the
                // window so the target itself is on screen (the six
                // neighbours above it can fill the viewport on their own).
                tx.focus_when_shown("search-focus-back", false);
                tx.scroll_into_view("search-focus-target");
            }
        });
    if selected {
        entry = entry.child(
            el().key("chat-search-selection")
                .matched("chat-search-selection")
                .matched_in_place()
                .matched_motion(mot::row())
                .pin(Some(-10.0), Some(0.0), Some(-10.0), Some(0.0))
                .radius(radius::ROW)
                .fill(with_alpha(crate::bot_list::bot_accent_or(st, theme), 0.20)),
        );
    }
    entry
        .child(
            el().w(34.0).shrink_by(0.0).child(
                text(role_word)
                    .font(ts::CAPTION)
                    .color(theme.text_secondary),
            ),
        )
        .child(
            col()
                .key(format!("chat-search-snippet-{i}"))
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(h.snippet.clone())
                        .font(ts::LABEL)
                        .color(theme.text)
                        .min_w(0.0)
                        .truncate(),
                ),
        )
        .child(
            text(hit_date(&h.created_at))
                .font(ts::CAPTION)
                .color(theme.text_faint)
                .shrink_by(0.0),
        )
}

pub fn render(s: &AppState, kit: &Kit, theme: &UiTheme, narrow: bool, win_w: f32) -> El {
    let search = &s.chat_search;
    let theme2 = *theme;
    // The hit list is virtualized inside a height-capped viewport (the
    // timeline's pattern) instead of a plain child column: a column laid its
    // rows out past the card's bottom edge and painted them over the chat
    // behind it (scratch/live-search/01-overlay.png). Only mounted rows can
    // paint, and the explicit clip ends the viewport at its own box.
    let list = if search.hits.is_empty() {
        col().key("chat-search-list").w_full().h(0.0)
    } else {
        let rows = search.hits.len();
        col()
            .key("chat-search-list")
            .w_full()
            .min_h(0.0)
            .h((rows as f32 * ROW_H).min(LIST_MAX_H))
            .clip_y()
            .scroll(rune::ScrollSpec::default())
            .child(
                col()
                    .key("chat-search-rows")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        rows,
                        ROW_H,
                        |_st: &AppState, i: usize| {
                            std::borrow::Cow::Owned(format!("chat-search-item-{i}"))
                        },
                        move |st: &AppState, i: usize| search_row(st, &theme2, i),
                    )
                    .virtual_rows_version(search.revision),
            )
    };

    // One line, always the same slot: the state of the query, never a
    // second copy of the list's content (COPY.md R2).
    let status = match search.status.line() {
        Some(line) => {
            let ink = if matches!(search.status, SearchStatus::Failed(_) | SearchStatus::Missing) {
                theme.danger
            } else {
                theme.text_secondary
            };
            el()
                .key("chat-search-status")
                .role("status")
                .label(line.clone())
                .w_full()
                .px(6.0)
                .child(text(line).font(ts::CAPTION).color(ink).min_w(0.0).wrap())
        }
        None => el().key("chat-search-status").w_full().h(0.0),
    };

    let card_w = if narrow {
        (win_w - 32.0).max(0.0)
    } else {
        560.0
    };
    let card_x = ((win_w - card_w) / 2.0).max(16.0);
    let card_y = if narrow { 16.0 } else { 72.0 };

    let scrim = el()
        .key("chat-search-scrim")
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
        .on_press(|st: &mut AppState| st.close_chat_search());

    let field_row = row()
        .key("chat-search-field-row")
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
                // Ctrl+F hands focus over with
                // `Tx::focus_when_shown("chat-search-input")` (root_view's
                // shortcut): an absolute card is neither a modal nor a
                // popover host, so `.autofocus()` alone would not reach it.
                TextInput::new(&search.edit)
                    .width(None)
                    .plain()
                    .placeholder("Sohbette ara…")
                    .label("Sohbette ara")
                    .autofocus()
                    // Rune only focuses a text field that carries a model
                    // accessor (the command palette's note): without it the
                    // typed text never reaches `chat_search.edit`.
                    .on_edit(|st: &mut AppState| &mut st.chat_search.edit)
                    .on_change(|st: &mut AppState, _tx: &mut rune::Tx| {
                        let query = st.chat_search.edit.text.clone();
                        st.set_chat_search_query(&query);
                    })
                    .on_key(
                        |st: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| -> bool {
                            match &ev.key {
                                Key::Down => {
                                    st.move_search_selection(true);
                                    reveal_search_row(st, tx);
                                    true
                                }
                                Key::Up => {
                                    st.move_search_selection(false);
                                    reveal_search_row(st, tx);
                                    true
                                }
                                Key::Enter => {
                                    if st.focus_selected_search_hit() {
                                        tx.focus_when_shown("search-focus-back", false);
                                        // Six neighbours can fill the
                                        // viewport ahead of the target.
                                        tx.scroll_into_view("search-focus-target");
                                    }
                                    // Consumed even when the row was stale:
                                    // the status line explains it and nothing
                                    // behind the card may take this Enter.
                                    true
                                }
                                Key::Escape => {
                                    st.close_chat_search();
                                    true
                                }
                                _ => false,
                            }
                        },
                    )
                    .build(kit)
                    .key("chat-search-input"),
            ),
        );

    let card = col()
        .key("chat-search-card")
        .role("dialog")
        .label("Sohbette ara")
        .absolute(card_x, card_y)
        .w(card_w)
        .gap(8.0)
        .padding(10.0)
        .radius(radius::CARD)
        // The hit list scrolls inside the card, so the card must own the clip:
        // without it the rows below the 300 pt viewport painted straight
        // through the card's bottom edge and over the chat behind it (seen in
        // the live headless capture, scratch/live-search/01-overlay.png).
        .clip_rounded(radius::CARD)
        // The topmost material, like the palette it replaces on screen.
        .fill(theme.overlay)
        .system_material(SystemMaterial::Popover)
        .shadow(12.0, 40.0, theme.shadow_color())
        .border(1.0, theme.border)
        .on_press(|_st: &mut AppState| {})
        .child(field_row)
        .child(
            el().key("chat-search-divider")
                .w_full()
                .h(1.0)
                .fill(theme.separator),
        )
        .child(status)
        .child(list);

    el()
        .key("chat-search-backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(scrim)
        .child(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumo_proto::MessageRole as Role;
    use rune::{Cx, ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

    fn messages(s: &mut AppState, n: usize) {
        for i in 0..n {
            s.messages.push(crate::state::ChatMsg {
                id: format!("m{i}"),
                bot_id: "bot-1".to_string(),
                role: Role::User,
                text: format!("metin {i}"),
                streaming: false,
                turn_id: None,
                tools: Vec::new(),
                worked_secs: None,
                summary: None,
                attachments: Vec::new(),
                created_at: "2026-12-24T09:00:00".to_string(),
                send_error: None,
                segments: Vec::new(),
            });
        }
    }

    /// Card state with `rows` results that exist in the transcript.
    fn searching_state(rows: usize) -> AppState {
        let mut s = AppState::new();
        s.selected_bot = Some("bot-1".to_string());
        messages(&mut s, rows);
        s.open_chat_search();
        s.set_chat_search_query("parça");
        s.chat_search.query = "parça".to_string();
        s.chat_search.bot_id = Some("bot-1".to_string());
        s.chat_search.hits = (0..rows)
            .map(|i| crate::state::SearchHit {
                id: format!("m{i}"),
                role: Role::User,
                snippet: format!("parça {i}"),
                text: format!("metin {i}"),
                created_at: "2026-12-24T09:00:00".to_string(),
            })
            .collect();
        s.chat_search.status = SearchStatus::Done(rows);
        s.rebuild_timeline();
        s
    }

    fn card_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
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

    fn centre(e: &ElementInfo) -> (f32, f32) {
        (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
    }

    /// Clicking the field is what puts the editor's key handler in charge:
    /// the card is not a modal host, so no focus is handed to it here.
    fn focus_field(rt: &mut Runtime<AppState>) {
        let (x, y) = centre(&find(rt, "chat-search-input"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn card_mounts_scrim_field_status_and_rows() {
        let mut rt = Runtime::new(
            searching_state(3),
            card_view,
            (1000.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);

        assert!(has_key(&rt, "chat-search-backdrop"));
        assert!(has_key(&rt, "chat-search-scrim"));
        assert!(has_key(&rt, "chat-search-card"));
        assert!(has_key(&rt, "chat-search-input"));
        assert!(has_key(&rt, "chat-search-status"));
        assert!(has_key(&rt, "chat-search-list"));
        for i in 0..3 {
            assert!(has_key(&rt, &format!("chat-search-item-{i}")));
        }
        assert!(has_key(&rt, "chat-search-selection"), "selected row is marked");

        // Same geometry as the command palette: centered 560 pt card.
        let card = find(&rt, "chat-search-card");
        assert_eq!(card.rect[0], 220.0);
        assert_eq!(card.rect[1], 72.0);
        assert_eq!(card.rect[2], 560.0);
        assert_eq!(card.role, "dialog");
        assert_eq!(card.label.as_deref(), Some("Sohbette ara"));

        // The status row carries one Turkish line, not a repeated list.
        let status = find(&rt, "chat-search-status");
        assert_eq!(status.role, "status");
        assert_eq!(status.label.as_deref(), Some("3 sonuç"));

        let first = find(&rt, "chat-search-item-0");
        assert_eq!(first.role, "button");
        assert_eq!(first.label.as_deref(), Some("Sen: parça 0"));
        let second = find(&rt, "chat-search-item-1");
        assert_eq!(second.label.as_deref(), Some("Sen: parça 1"));

        // Narrow keeps the 16 pt margins the palette keeps.
        let mut narrow = Runtime::new(
            searching_state(1),
            card_view,
            (412.0, 800.0),
            Env::new(true, 1.0),
        );
        narrow.frame(1.0 / 60.0);
        let card = find(&narrow, "chat-search-card");
        assert_eq!(card.rect[0], 16.0);
        assert_eq!(card.rect[2], 380.0);
        let row = find(&narrow, "chat-search-item-0");
        assert!(
            row.rect[0] + row.rect[2] <= 412.0,
            "a result row stays inside the window: rect {:?}",
            row.rect
        );
    }

    #[test]
    fn scrim_press_closes_the_card() {
        let mut rt = Runtime::new(
            searching_state(2),
            card_view,
            (1000.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        assert!(rt.state.chat_search.open);
        rt.pointer_move(10.0, 10.0);
        rt.pointer_down(10.0, 10.0);
        rt.pointer_up(10.0, 10.0);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.chat_search.open, "scrim click closes the card");
        // The rows and the query survive: a second Ctrl+F shows them again.
        assert_eq!(rt.state.chat_search.hits.len(), 2);
    }

    #[test]
    fn arrow_keys_move_the_selection_and_stop_at_the_ends() {
        let mut rt = Runtime::new(
            searching_state(3),
            card_view,
            (1000.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        focus_field(&mut rt);

        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.chat_search.selected, 1);
        assert!(has_key(&rt, "chat-search-selection"));
        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.chat_search.selected, 2, "down stops at the last row");
        rt.key(KeyEvent {
            key: Key::Up,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.chat_search.selected, 1);
        rt.key(KeyEvent {
            key: Key::Up,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent {
            key: Key::Up,
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.chat_search.selected, 0, "up stops at the first row");
        assert!(rt.state.chat_search.open, "arrows never close the card");
    }

    #[test]
    fn enter_opens_the_focus_view_and_escape_closes_the_card() {
        let mut rt = Runtime::new(
            searching_state(2),
            card_view,
            (1000.0, 800.0),
            Env::new(true, 1.0),
        );
        rt.frame(1.0 / 60.0);
        focus_field(&mut rt);
        rt.key(KeyEvent::from(Key::Down));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.chat_search.selected, 1);

        rt.key(KeyEvent::from(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.chat_search.open, "the card leaves on Enter");
        assert_eq!(
            rt.state.chat_search.focus,
            Some(1),
            "Enter focuses the selected row"
        );
        assert_eq!(
            rt.state.focused_search_hit().map(|h| h.id.as_str()),
            Some("m1")
        );
        assert!(
            rt.state.search_focus_window().is_some(),
            "the target sits in the loaded transcript"
        );

        // Escape closes the card; the focus view (if any) waits for the
        // next Escape.
        let mut card = Runtime::new(
            searching_state(2),
            card_view,
            (1000.0, 800.0),
            Env::new(true, 1.0),
        );
        card.frame(1.0 / 60.0);
        focus_field(&mut card);
        card.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        card.frame(1.0 / 60.0);
        assert!(!card.state.chat_search.open, "Escape closes the card");
        assert!(card.state.chat_search.focus.is_none());
    }

    #[test]
    fn status_line_reports_empty_and_error_without_a_second_list_headline() {
        let mut s = searching_state(0);
        s.chat_search.status = SearchStatus::Done(0);
        let mut rt = Runtime::new(s, card_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "chat-search-status").label.as_deref(),
            Some("Sonuç yok")
        );
        assert!(has_key(&rt, "chat-search-list"), "the list stays mounted");
        assert!(!has_key(&rt, "chat-search-item-0"));

        let mut s = searching_state(0);
        s.chat_search.status = SearchStatus::Failed("Ağa ulaşılamadı.".to_string());
        let mut rt = Runtime::new(s, card_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "chat-search-status").label.as_deref(),
            Some("Ağa ulaşılamadı.")
        );

        let mut s = searching_state(0);
        s.chat_search.status = SearchStatus::Searching;
        let mut rt = Runtime::new(s, card_view, (1000.0, 800.0), Env::new(true, 1.0));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            find(&rt, "chat-search-status").label.as_deref(),
            Some("Aranıyor…")
        );
    }
}
