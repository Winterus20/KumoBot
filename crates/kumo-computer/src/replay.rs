//! Verified action replay: the cache key, its signature, and the read-only
//! re-check that must pass before a stored step sequences is reused.
//!
//! The Stagehand/PreAct lever is worth 8.5–13× on repeated tasks, but a stale
//! selector on a dynamic screen is exactly how an automation clicks the wrong
//! button. Three rules therefore gate every reuse:
//!
//! 1. **Nothing sensitive is ever stored** — hard-class and password steps are
//!    refused at write time ([`verify_before_store`]).
//! 2. **The window signature must still match** ([`tree_signature`], FNV-1a over
//!    `role|label|index|flags`, no element tokens: tokens are snapshot-scoped).
//! 3. **Every step's role + label must still exist** — one mismatch and the
//!    caller falls back to the planner instead of clicking blind.
//!
//! Replay never clicks; it only answers "does the stored picture still hold".

use crate::normalize::Key;
use crate::resolve::ElementDescriptor;
use crate::semantic::StepVerb;

/// Cache key of one replayable sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayKey {
    /// Bot the sequence was stored for.
    pub bot_id: String,
    /// Application the sequence ran in.
    pub app_id: String,
    /// Normalized step intent ([`intent_norm`]).
    pub intent_norm: String,
    /// Window signature at store time ([`tree_signature`]).
    pub tree_sig: String,
}

/// Normalized intent text: folded, punctuation stripped, single-spaced.
pub fn intent_norm(text: &str) -> String {
    Key::new(text).tokens().join(" ")
}

/// Stable signature of one read: FNV-1a 64 over `role|label|index|flags` in
/// index order. Element tokens are deliberately excluded — they expire with
/// the snapshot and would make every signature differ.
pub fn tree_signature(elements: &[ElementDescriptor]) -> String {
    let mut ordered: Vec<&ElementDescriptor> = elements.iter().collect();
    ordered.sort_by_key(|element| element.index);

    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for element in ordered {
        let role = Key::new(&element.role).words();
        let label = element
            .label
            .as_deref()
            .map(|text| Key::new(text).words())
            .unwrap_or_default();
        let flags: u8 = u8::from(element.password)
            | (u8::from(element.hard_class) << 1)
            | (u8::from(element.interactive) << 2)
            | (u8::from(element.offscreen) << 3);
        fnv_mix(&mut hash, &role);
        fnv_mix(&mut hash, "|");
        fnv_mix(&mut hash, &label);
        fnv_mix(&mut hash, "|");
        fnv_mix(&mut hash, &element.index.to_string());
        fnv_mix(&mut hash, "|");
        hash ^= u64::from(flags);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        fnv_mix(&mut hash, "\u{1e}");
    }
    format!("{hash:016x}")
}

/// May this sequence be stored and later replayed at all?
///
/// Hard-class (send/pay/delete/publish/identity) and password steps are never
/// cached, and a sequence with no mutating step has nothing worth replaying.
pub fn verify_before_store(hard_class: bool, password: bool, has_mutating_step: bool) -> bool {
    !hard_class && !password && has_mutating_step
}

/// One stored step, described by role + label instead of a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayStep {
    /// The verb the step performs.
    pub verb: StepVerb,
    /// Role the target had at store time.
    pub role: Option<String>,
    /// Accessible name the target had at store time.
    pub label: Option<String>,
    /// Token the target had at store time (kept for audit, never for matching:
    /// tokens are snapshot-scoped and must not be trusted on replay).
    pub element_token: Option<String>,
}

/// Does the stored sequence still hold over the current read?
///
/// Read-only: signature mismatch or one missing role/label pair means `false`,
/// and the caller falls back to the planner. A step that names neither role nor
/// label cannot be verified at all, so it also fails closed.
pub fn replay_predicate_holds(
    steps: &[ReplayStep],
    elements: &[ElementDescriptor],
    stored_sig: &str,
) -> bool {
    if stored_sig.trim().is_empty() {
        return false;
    }
    if tree_signature(elements) != stored_sig {
        return false;
    }

    for step in steps {
        let role = step
            .role
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(Key::new);
        let label = step
            .label
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(Key::new);
        if role.is_none() && label.is_none() {
            return false;
        }
        if !elements
            .iter()
            .any(|element| element_matches(element, role.as_ref(), label.as_ref()))
        {
            return false;
        }
    }
    true
}

fn element_matches(
    element: &ElementDescriptor,
    role: Option<&Key>,
    label: Option<&Key>,
) -> bool {
    if let Some(role) = role {
        if !Key::new(&element.role).same(role) {
            return false;
        }
    }
    if let Some(label) = label {
        let element_label = element
            .label
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(Key::new);
        match element_label {
            Some(element_label) if element_label.same(label) => {}
            _ => return false,
        }
    }
    true
}

fn fnv_mix(hash: &mut u64, text: &str) {
    for byte in text.as_bytes() {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(token: &str, role: &str, label: Option<&str>, index: u64) -> ElementDescriptor {
        ElementDescriptor {
            element_token: token.to_string(),
            role: role.to_string(),
            label: label.map(str::to_string),
            index,
            interactive: true,
            offscreen: false,
            password: false,
            hard_class: false,
        }
    }

    fn step(role: &str, label: &str) -> ReplayStep {
        ReplayStep {
            verb: StepVerb::Click,
            role: Some(role.to_string()),
            label: Some(label.to_string()),
            element_token: Some("s1:1".to_string()),
        }
    }

    #[test]
    fn sensitive_sequences_are_never_stored() {
        assert!(!verify_before_store(true, false, true), "hard-class is refused");
        assert!(!verify_before_store(false, true, true), "password is refused");
        assert!(!verify_before_store(true, true, true));
        assert!(
            !verify_before_store(false, false, false),
            "no mutation, nothing to replay"
        );
        assert!(verify_before_store(false, false, true));
    }

    #[test]
    fn intent_normalization_is_stable_and_turkish_aware() {
        assert_eq!(intent_norm("  Kaydet   (Ctrl+S) "), "kaydet ctrl s");
        assert_eq!(intent_norm("İPTAL ET"), intent_norm("iptal et"));
        assert_eq!(intent_norm(""), "");
        // Same intent, different punctuation and case, same key.
        assert_eq!(intent_norm("Aç: Ayarlar!"), intent_norm("aç ayarlar"));
    }

    #[test]
    fn signature_ignores_tokens_and_follows_index_order() {
        let first = element("s1:1", "Button", Some("Kaydet"), 1);
        let second = element("s1:2", "Edit", Some("Ad"), 2);

        let signature = tree_signature(&[first.clone(), second.clone()]);
        // Reordered input, same index order, same signature.
        assert_eq!(
            tree_signature(&[second.clone(), first.clone()]),
            signature,
            "the signature is taken in index order"
        );
        // Different snapshot tokens, same roles/labels: still the same picture.
        assert_eq!(
            tree_signature(&[
                element("s9:1", "Button", Some("Kaydet"), 1),
                element("s9:2", "Edit", Some("Ad"), 2)
            ]),
            signature,
            "tokens are snapshot-scoped and never part of the signature"
        );
        // A real difference changes it.
        assert_ne!(
            tree_signature(&[element("s1:1", "Button", Some("İptal"), 1)]),
            tree_signature(&[element("s1:1", "Button", Some("Kaydet"), 1)])
        );
        assert_eq!(tree_signature(&[]).len(), 16);
    }

    #[test]
    fn signature_is_stable_across_case_and_turkish_i() {
        assert_eq!(
            tree_signature(&[element("s1:1", "Button", Some("İPTAL"), 1)]),
            tree_signature(&[element("s1:1", "button", Some("iptal"), 1)])
        );
    }

    #[test]
    fn signature_changes_when_element_flags_change() {
        let base = element("s1:1", "Button", Some("Kaydet"), 1);
        let base_sig = tree_signature(std::slice::from_ref(&base));

        let mut password = base.clone();
        password.password = true;
        assert_ne!(tree_signature(&[password]), base_sig);

        let mut hard_class = base.clone();
        hard_class.hard_class = true;
        assert_ne!(tree_signature(&[hard_class]), base_sig);

        let mut non_interactive = base.clone();
        non_interactive.interactive = false;
        assert_ne!(tree_signature(&[non_interactive]), base_sig);

        let mut offscreen = base;
        offscreen.offscreen = true;
        assert_ne!(tree_signature(&[offscreen]), base_sig);
    }

    #[test]
    fn replay_holds_only_when_the_whole_picture_matches() {
        let elements = [
            element("s1:1", "Button", Some("Kaydet"), 1),
            element("s1:2", "Edit", Some("Ad"), 2),
        ];
        let signature = tree_signature(&elements);
        let steps = [step("Button", "Kaydet"), step("Edit", "Ad")];

        assert!(replay_predicate_holds(&steps, &elements, &signature));

        // Label drift: the element is still there, but not the one stored.
        let drifted = [
            element("s2:1", "Button", Some("İptal"), 1),
            element("s2:2", "Edit", Some("Ad"), 2),
        ];
        assert!(!replay_predicate_holds(
            &steps,
            &drifted,
            &tree_signature(&drifted)
        ));

        // Stored signature no longer matches the read.
        assert!(!replay_predicate_holds(&steps, &drifted, &signature));

        // Empty signature can never verify anything.
        assert!(!replay_predicate_holds(&steps, &elements, ""));

        // A step that names nothing is unverifiable.
        let unnamed = [ReplayStep {
            verb: StepVerb::Click,
            role: None,
            label: None,
            element_token: Some("s1:1".to_string()),
        }];
        assert!(!replay_predicate_holds(&unnamed, &elements, &signature));

        // No steps at all: the signature check alone is the answer.
        assert!(replay_predicate_holds(&[], &elements, &signature));
    }

    #[test]
    fn replay_matches_role_or_label_alone() {
        let elements = [element("s1:1", "Button", Some("Kaydet"), 1)];
        let signature = tree_signature(&elements);
        let by_role = [ReplayStep {
            verb: StepVerb::Click,
            role: Some("Button".to_string()),
            label: None,
            element_token: None,
        }];
        assert!(replay_predicate_holds(&by_role, &elements, &signature));
        let by_label = [ReplayStep {
            verb: StepVerb::Click,
            role: None,
            label: Some("kaydet".to_string()),
            element_token: None,
        }];
        assert!(replay_predicate_holds(&by_label, &elements, &signature));
    }
}
