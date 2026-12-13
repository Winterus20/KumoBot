//! Empty-state hero (WP1): a large title that reveals word by word, a
//! subtitle under it, and one thin accent rule.
//!
//! Patterns copied from local code, not invented:
//! - Per-word entrance: Transition::reveal(Edge::Bottom) combined with
//!   opacity on mot::pair(mot::open()) (composer.rs queue strip uses
//!   reveal(Edge::Top); pinned Rune defines Edge::Bottom and reveal(edge)).
//! - Stagger delay: El::enter_delay fed by rune::Stagger (the local
//!   precedent is enter_delay in lib.rs / gorunum_editoru.rs; there is no
//!   child_enter in this codebase, so the delay is set per word).
//! - Colours and type come only from theme tokens; the spring comes only
//!   from mot.rs. With reduced = true the hero is a plain column with
//!   no transitions.

use rune::{col, el, row, text, Edge, Stagger, Transition};

use crate::mot;
use crate::theme::{radius, ts};

/// Beat between one title word and the next (the Stagger doc example gap).
const WORD_STAGGER_SECS: f32 = 0.06;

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
        .w(36.0)
        .h(2.0)
        .radius(radius::ROW)
        .fill(theme.accent);

    if reduced {
        return col()
            .key("empty-state-hero")
            .gap(14.0)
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

    col()
        .key("empty-state-hero")
        .gap(14.0)
        .center()
        .child(word_row)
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
