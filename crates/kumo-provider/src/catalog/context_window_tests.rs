    use super::{context_window_for, resolve_context_window};

    #[test]
    fn claude_family_resolves_to_a_sane_window() {
        for id in [
            "claude-sonnet-4-20250514",
            "claude-opus-4-6",
            "anthropic/claude-3-5-haiku-latest",
            "CLAUDE-SONNET-4-5",
        ] {
            let window = context_window_for(id).unwrap_or_else(|| panic!("{id} must resolve"));
            assert!(
                (100_000..=1_000_000).contains(&window),
                "{id} -> {window} is not a sane claude window"
            );
        }
    }

    #[test]
    fn other_known_families_resolve() {
        assert_eq!(
            context_window_for("deepseek-v4.1-flash:free"),
            Some(128_000)
        );
        assert_eq!(context_window_for("openai/gpt-5.2"), Some(128_000));
        assert_eq!(context_window_for("gpt-4o"), Some(128_000));
        assert_eq!(context_window_for("gpt-3.5-turbo"), Some(16_385));
        assert_eq!(context_window_for("o4-mini"), Some(200_000));
        assert_eq!(context_window_for("o1-preview"), Some(200_000));
        assert_eq!(context_window_for("gemini-2.5-pro"), Some(1_000_000));
        assert_eq!(context_window_for("auto"), Some(128_000));
        assert_eq!(context_window_for("copilot/gpt-4.1"), Some(128_000));
    }

    #[test]
    fn unknown_model_resolves_to_none_instead_of_a_guess() {
        assert_eq!(context_window_for("totally-unknown"), None);
        assert_eq!(context_window_for("unknown-default"), None);
        assert_eq!(context_window_for(""), None);
        assert_eq!(context_window_for("   "), None);
        // `o` followed by a non-digit is not a reasoning model.
        assert_eq!(context_window_for("orca-7b"), None);
    }

    #[test]
    fn reported_window_wins_over_the_family_default() {
        assert_eq!(
            resolve_context_window("claude-sonnet-4-20250514", Some(500_000)),
            Some(500_000)
        );
        // A zero/absent report falls back to the family table.
        assert_eq!(
            resolve_context_window("claude-sonnet-4-20250514", Some(0)),
            Some(200_000)
        );
        assert_eq!(resolve_context_window("totally-unknown", None), None);
    }
