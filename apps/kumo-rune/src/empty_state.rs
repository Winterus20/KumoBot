//! Empty-state hero (WP1): a large title that reveals word by word over a
//! faint letter-spaced ghost copy of itself, a subtitle under it, and one
//! thin accent rule.
//!
//! Patterns copied from local code, not invented:
//! - Per-word entrance: Transition::reveal(Edge::Bottom) combined with
//!   opacity on mot::pair(mot::open()) (composer.rs queue strip uses
//!   reveal(Edge::Top); pinned Rune defines Edge::Bottom and reveal(edge)).
//! - Stagger delay: El::enter_delay fed by rune::Stagger (the local
//!   precedent is enter_delay in lib.rs / gorunum_editoru.rs; there is no
//!   child_enter in this codebase, so the delay is set per word).
//! - Ghost tracking: the TextStyle::tracking(f32) builder on ts::DOC
//!   (the builder exists in pinned Rune; no local call site used it yet).
//! - Colours and type come only from theme tokens; the spring comes only
//!   from mot.rs. With reduced = true the hero is a plain column with
//!   no transitions and no ghost layer.

use rune::{col, el, row, text, Edge, Stagger, Transition};

use crate::mot;
use crate::theme::{ts, with_alpha};

/// Beat between one title word and the next (the Stagger doc example gap).
const WORD_STAGGER_SECS: f32 = 0.06;
/// Extra letter spacing, in points, on the ghost copy only.
const GHOST_TRACKING: f32 = 6.0;

/// Splits a title into words on any run of whitespace; empty input yields
/// no words (never a single empty word).
fn split_words(title: &str) -> Vec<&str> {
    title.split_whitespace().collect()
}

/// The empty-state hero. reduced swaps every animated layer for a plain
/// column: title, subtitle, accent rule, nothing moving.
pub fn hero(title: &str, sub: &str, theme: &crate::theme::UiTheme, reduced: bool) -> rune::El {
    let rule = el()
        .key("hero-rule")
        .w(32.0)
        .h(2.0)
        .fill(theme.accent);

    if reduced {
        return col()
            .key("empty-state-hero")
            .gap(12.0)
            .center()
            .child(text(title).font(ts::DOC).color(theme.text))
            .child(text(sub).font(ts::BODY).color(theme.text_secondary))
            .child(rule);
    }

    let words = split_words(title);
    let stagger = Stagger::new(WORD_STAGGER_SECS);

    let mut word_row = row().key("hero-title-words").gap(6.0);
    for (i, word) in words.iter().enumerate() {
        word_row = word_row.child(
            text(*word)
                .key(format!("hero-word-{i}"))
                .font(ts::DOC)
                .color(theme.text)
                .transition(
                    Transition::reveal(Edge::Bottom)
                        .combined(Transition::opacity())
                        .springs(mot::pair(mot::open())),
                )
                .enter_delay(stagger.delay(i, words.len())),
        );
    }

    // The ghost sits behind the words at the box origin; being absolute it
    // stays out of flow, so the box below still sizes to the real title.
    let title_box = col()
        .key("hero-title")
        .child(
            text(title)
                .key("hero-title-ghost")
                .font(ts::DOC.tracking(GHOST_TRACKING))
                .color(with_alpha(theme.text_faint, 0.35))
                .absolute(0.0, 0.0),
        )
        .child(word_row);

    col()
        .key("empty-state-hero")
        .gap(12.0)
        .center()
        .child(title_box)
        .child(text(sub).font(ts::BODY).color(theme.text_secondary))
        .child(rule)
}

#[cfg(test)]
mod tests {
    use super::split_words;

    #[test]
    fn splits_on_whitespace_runs() {
        assert_eq!(split_words("Merhaba dünya"), vec!["Merhaba", "dünya"]);
        assert_eq!(split_words("  a  b\tc\nd  "), vec!["a", "b", "c", "d"]);
        assert_eq!(split_words("tek"), vec!["tek"]);
    }

    #[test]
    fn empty_and_blank_titles_have_no_words() {
        assert!(split_words("").is_empty());
        assert!(split_words("   ").is_empty());
    }
}
