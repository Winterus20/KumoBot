//! Target resolution: turn a natural target string into a small, ordered
//! candidate set over the last UIA read.
//!
//! The order of operations is the security rule, not a detail: hard-class and
//! password elements are rejected **before** any scoring, so a refused element
//! can never appear as a candidate the decider might pick. Non-interactive and
//! offscreen elements are rejected next (they cannot be acted on).
//!
//! Scoring is lexical + role + order, with the order axis being the stable
//! index tie-break only: two equally-named elements keep a `top_margin` of `0`,
//! which is exactly the "ambiguous" signal the decider needs.

use crate::normalize::Key;

/// Truncation ceiling for the candidate list (the decider's closed set).
pub const MAX_CANDIDATES: usize = 24;

/// Minimum top score for a single candidate to count as a resolved target.
const UNIQUE_SCORE_FLOOR: f32 = 0.5;

/// Minimum lead over the runner-up for a resolved target.
const UNIQUE_MARGIN: f32 = 0.15;

/// One element of the last UIA read, as the executor keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElementDescriptor {
    /// Driver element id (`<snapshot_id>:N`); the only token the driver accepts.
    pub element_token: String,
    /// Accessibility role (`Button`, `Edit`, `Text`, ...).
    pub role: String,
    /// Accessible name; `None` when the read reported none.
    pub label: Option<String>,
    /// Row index inside the read (tree order).
    pub index: u64,
    /// Whether the element accepts an action (`actions[]` non-empty).
    pub interactive: bool,
    /// Whether the read reported it outside the viewport.
    pub offscreen: bool,
    /// Whether the control is a password field.
    pub password: bool,
    /// Whether the control matched the hard-class table (send/pay/delete/...).
    pub hard_class: bool,
}

/// One scored candidate.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Driver element id the executor will act on.
    pub element_token: String,
    /// Lexical + role score (`0.0..=0.95`).
    pub score: f32,
    /// True for candidates inside the `0.15` ambiguity band of the top score
    /// (the set a decider may arbitrate between).
    pub is_margin: bool,
}

/// Result of one resolution pass.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolveOutcome {
    /// Ordered candidates: score descending, then read order.
    pub candidates: Vec<Candidate>,
    /// Elements refused before scoring because they were hard-class or password.
    pub rejected_sensitive: usize,
    /// Elements refused for being non-interactive or offscreen.
    pub rejected_noninteractive: usize,
    /// True when the single top candidate both clears the score floor and
    /// leads the runner-up by the full margin.
    pub unique: bool,
    /// `top - second`, or `top` when there is only one candidate (`0.0` when
    /// there is none).
    pub top_margin: f32,
}

/// Resolve `target` over `elements`, keeping at most
/// `max_candidates.min(24)` candidates.
pub fn resolve(target: &str, elements: &[ElementDescriptor], max_candidates: usize) -> ResolveOutcome {
    let target_key = Key::new(target);
    let mut rejected_sensitive = 0usize;
    let mut rejected_noninteractive = 0usize;
    let mut scored: Vec<(u64, Candidate)> = Vec::new();

    for element in elements {
        if element.hard_class || element.password {
            rejected_sensitive += 1;
            continue;
        }
        if !element.interactive || element.offscreen {
            rejected_noninteractive += 1;
            continue;
        }
        let score = lexical_score_key(&target_key, element.label.as_deref(), &element.role);
        scored.push((
            element.index,
            Candidate {
                element_token: element.element_token.clone(),
                score,
                is_margin: false,
            },
        ));
    }

    // Deterministic tie-break on ElementDescriptor::index ascending regardless
    // of input slice order.
    scored.sort_by(|(left_idx, left), (right_idx, right)| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left_idx.cmp(right_idx))
    });
    let mut candidates: Vec<Candidate> = scored.into_iter().map(|(_, c)| c).collect();

    let top = candidates.first().map(|candidate| candidate.score).unwrap_or(0.0);
    let second = candidates.get(1).map(|candidate| candidate.score);
    let limit = max_candidates.min(MAX_CANDIDATES);
    candidates.truncate(limit);

    let unique = match (candidates.first(), second) {
        (Some(top_candidate), None) => top_candidate.score >= UNIQUE_SCORE_FLOOR,
        (Some(top_candidate), Some(runner_up)) => {
            top_candidate.score >= UNIQUE_SCORE_FLOOR
                && (top_candidate.score - runner_up) >= UNIQUE_MARGIN
        }
        (None, _) => false,
    };
    let top_margin = match (candidates.first(), second) {
        (Some(_), Some(runner_up)) => top - runner_up,
        (Some(_), None) => top,
        (None, _) => 0.0,
    };

    for candidate in &mut candidates {
        candidate.is_margin = top - candidate.score < UNIQUE_MARGIN;
    }

    ResolveOutcome {
        candidates,
        rejected_sensitive,
        rejected_noninteractive,
        unique,
        top_margin,
    }
}

/// Lexical score of one element against `target`.
///
/// Deterministic constants, highest first: exact label `0.95`, whole-token
/// subset `0.8`, label prefix `0.65`, label substring `0.5`, role substring
/// `0.35`, partial token overlap `0.2`, otherwise `0.0`.
pub fn lexical_score(target: &str, label: Option<&str>, role: &str) -> f32 {
    lexical_score_key(&Key::new(target), label, role)
}

fn lexical_score_key(target: &Key, label: Option<&str>, role: &str) -> f32 {
    if target.is_empty() {
        return 0.0;
    }

    let target_tokens = target.tokens();
    let label_key = label.filter(|text| !text.trim().is_empty()).map(Key::new);

    if let Some(ref label_key) = label_key {
        if label_key.same(target) {
            return 0.95;
        }
        let label_tokens = label_key.tokens();
        if !target_tokens.is_empty() && target_tokens.iter().all(|token| label_tokens.contains(token)) {
            return 0.8;
        }
        if label_key.starts_with(target) {
            return 0.65;
        }
        if label_key.contains(target) {
            return 0.5;
        }
    }

    let role_key = Key::new(role);
    if role_key.contains(target) {
        return 0.35;
    }

    if let Some(label_key) = label_key {
        let shares_token = label_key
            .tokens()
            .iter()
            .any(|token| target_tokens.contains(token));
        if shares_token {
            return 0.2;
        }
    }

    0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(
        token: &str,
        role: &str,
        label: Option<&str>,
        index: u64,
        interactive: bool,
    ) -> ElementDescriptor {
        ElementDescriptor {
            element_token: token.to_string(),
            role: role.to_string(),
            label: label.map(str::to_string),
            index,
            interactive,
            offscreen: false,
            password: false,
            hard_class: false,
        }
    }

    fn clickable(token: &str, label: &str, index: u64) -> ElementDescriptor {
        element(token, "Button", Some(label), index, true)
    }

    #[test]
    fn sensitive_elements_are_rejected_before_scoring() {
        let mut send = clickable("s1:1", "Gönder", 1);
        send.hard_class = true;
        send.interactive = true;
        let mut secret = clickable("s1:2", "Gönder", 2);
        secret.password = true;
        let normal = clickable("s1:3", "Kaydet", 3);

        let outcome = resolve("Gönder", &[send, secret, normal], 24);
        assert_eq!(outcome.rejected_sensitive, 2, "hard-class and password are refused first");
        assert_eq!(outcome.rejected_noninteractive, 0);
        assert_eq!(outcome.candidates.len(), 1, "a refused element can never be a candidate");
        assert_eq!(outcome.candidates[0].element_token, "s1:3");
        assert_eq!(outcome.candidates[0].score, 0.0, "the surviving label does not match");
        assert!(!outcome.unique);
    }

    #[test]
    fn sensitive_rejection_wins_over_noninteractive_counting() {
        // Hard-class beats every other rejection reason: the counter that
        // matters for the audit trail is the sensitive one.
        let mut hidden = element("s1:0", "Button", Some("Öde"), 0, false);
        hidden.hard_class = true;
        hidden.offscreen = true;
        let outcome = resolve("Öde", &[hidden], 24);
        assert_eq!(outcome.rejected_sensitive, 1);
        assert_eq!(outcome.rejected_noninteractive, 0);
        assert!(outcome.candidates.is_empty());
    }

    #[test]
    fn noninteractive_and_offscreen_elements_are_rejected() {
        let mut offscreen = clickable("s1:0", "Kaydet", 0);
        offscreen.offscreen = true;
        let noninteractive = element("s1:1", "Text", Some("Kaydet"), 1, false);
        let good = clickable("s1:2", "Kaydet", 2);

        let outcome = resolve("Kaydet", &[offscreen, noninteractive, good], 24);
        assert_eq!(outcome.rejected_noninteractive, 2);
        assert_eq!(outcome.rejected_sensitive, 0);
        assert_eq!(outcome.candidates.len(), 1);
        assert!(outcome.unique);
        assert_eq!(outcome.candidates[0].score, 0.95);
    }

    #[test]
    fn candidate_list_is_truncated_to_twenty_four() {
        let elements: Vec<ElementDescriptor> = (0..40)
            .map(|index| clickable(&format!("s1:{index}"), "Kaydet", index))
            .collect();
        let outcome = resolve("Kaydet", &elements, 100);
        assert_eq!(outcome.candidates.len(), MAX_CANDIDATES);
        assert_eq!(outcome.top_margin, 0.0, "identical labels leave no margin");

        let capped = resolve("Kaydet", &elements, 3);
        assert_eq!(capped.candidates.len(), 3);
        assert_eq!(resolve("Kaydet", &elements, 0).candidates.len(), 0);
    }

    #[test]
    fn clear_winner_is_unique_and_ambiguous_pair_is_not() {
        let unique = resolve(
            "Kaydet",
            &[clickable("s1:0", "Kaydet", 0), clickable("s1:1", "İptal", 1)],
            24,
        );
        assert!(unique.unique);
        assert!((unique.top_margin - 0.95).abs() < 1e-6);
        assert!(unique.candidates[0].is_margin);
        assert!(!unique.candidates[1].is_margin);

        let ambiguous = resolve(
            "Kaydet",
            &[clickable("s1:0", "Kaydet", 0), clickable("s1:1", "kaydet", 1)],
            24,
        );
        assert!(!ambiguous.unique, "two equally good labels are never unique");
        assert_eq!(ambiguous.candidates.len(), 2);
        assert!((ambiguous.top_margin - 0.0).abs() < 1e-6);
        assert!(ambiguous.candidates.iter().all(|candidate| candidate.is_margin));
        assert_eq!(
            ambiguous.candidates[0].element_token, "s1:0",
            "read order breaks the tie"
        );

        // Even when input elements arrive out of index order, ties break by index ascending.
        let out_of_order = resolve(
            "Kaydet",
            &[
                clickable("s1:5", "Kaydet", 5),
                clickable("s1:2", "Kaydet", 2),
                clickable("s1:9", "kaydet", 9),
            ],
            24,
        );
        let tokens: Vec<&str> = out_of_order
            .candidates
            .iter()
            .map(|c| c.element_token.as_str())
            .collect();
        assert_eq!(tokens, vec!["s1:2", "s1:5", "s1:9"]);
    }

    #[test]
    fn weak_and_flat_matches_are_never_unique() {
        // Two prefix-level matches keep each other in check: no margin, no unique.
        let tied = resolve(
            "Kayd",
            &[clickable("s1:0", "Kaydet", 0), clickable("s1:1", "Kaydır", 1)],
            24,
        );
        assert_eq!(tied.candidates[0].score, 0.65);
        assert_eq!(tied.top_margin, 0.0);
        assert!(!tied.unique);

        // A single weak (partial-token) match never clears the floor.
        let weak = resolve("kaydet mavi", &[clickable("s1:0", "Kaydet düğmesi", 0)], 24);
        assert_eq!(weak.candidates[0].score, 0.2);
        assert!(!weak.unique);

        let only_role = resolve("button", &[clickable("s1:0", "Bir şey", 0)], 24);
        assert_eq!(only_role.candidates[0].score, 0.35, "role substring match");
        assert!(!only_role.unique, "0.35 is below the unique floor");

        let nothing = resolve("hiçbir şey", &[clickable("s1:0", "Kaydet", 0)], 24);
        assert_eq!(nothing.candidates[0].score, 0.0);
        assert!(!nothing.unique);
    }

    #[test]
    fn turkish_capital_i_resolves_the_same_label() {
        let elements = [clickable("s1:0", "İptal", 0)];
        let outcome = resolve("iptal", &elements, 24);
        assert_eq!(outcome.candidates[0].score, 0.95);
        assert!(outcome.unique);

        // ASCII-only spelling of the same word.
        let upper = resolve("İPTAL", &elements, 24);
        assert_eq!(upper.candidates[0].score, 0.95);

        // Capital `I` typed by an ASCII keyboard still matches the Turkish
        // dotless `ı` (the ascii form unifies both).
        let ascii_i = resolve("IŞIK", &[clickable("s1:0", "ışık", 0)], 24);
        assert_eq!(ascii_i.candidates[0].score, 0.95);
    }

    #[test]
    fn lexical_score_ladder_is_deterministic() {
        assert_eq!(lexical_score("Kaydet", Some("Kaydet"), "Button"), 0.95);
        assert_eq!(
            lexical_score("Kaydet düğmesi", Some("Kaydet düğmesi mavi"), "Button"),
            0.8
        );
        assert_eq!(lexical_score("Kay", Some("Kaydet"), "Button"), 0.65);
        assert_eq!(lexical_score("aydet", Some("Kaydet"), "Button"), 0.5);
        assert_eq!(lexical_score("PushButton", None, "pushbutton"), 0.35);
        assert_eq!(lexical_score("Kaydet mavi", Some("Kaydet düğmesi"), "Button"), 0.2);
        assert_eq!(lexical_score("", Some("Kaydet"), "Button"), 0.0);
        assert_eq!(lexical_score("zzz", Some("Kaydet"), "Button"), 0.0);
    }
}
