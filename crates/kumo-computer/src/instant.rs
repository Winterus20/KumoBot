//! Strict single-intent EN+TR parser for instant (zero-LLM) computer-use commands.

use crate::normalize::Key;

/// Scroll direction for [`InstantCommand::Scroll`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollDir {
    Up,
    Down,
}

/// Parsed single-intent instant command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstantCommand {
    Scroll { direction: ScrollDir, repeat: u8 },
    TabSwitch { next: bool },
    PressKey { key: String },
    Again,
    ClickExact { label: String },
}

const MAX_INSTANT_CHARS: usize = 160;

const QUESTION_WORDS: &[&str] = &[
    "mı", "mi", "mu", "mü", "what", "how", "why", "when", "where", "who", "neden", "nasıl",
    "nasil", "ne", "kim",
];

const CONJUNCTION_WORDS: &[&str] = &["and", "then", "ve", "sonra", "ama", "because"];

fn canonical_safe_key(raw: &str) -> Option<&'static str> {
    let cleaned = raw
        .trim()
        .trim_matches(|c| matches!(c, '\'' | '"' | '`' | '’'));
    if cleaned.contains('+') || cleaned.contains(' ') {
        return None;
    }
    let key = Key::new(cleaned);
    for candidate in [key.tr.as_str(), key.ascii.as_str()] {
        let matched = match candidate {
            "enter" | "return" => Some("Enter"),
            "tab" => Some("Tab"),
            "escape" | "esc" => Some("Escape"),
            "up" | "yukarı" | "yukari" => Some("Up"),
            "down" | "aşağı" | "asagi" => Some("Down"),
            "left" | "sol" => Some("Left"),
            "right" | "sağ" | "sag" => Some("Right"),
            "pageup" | "pgup" => Some("PageUp"),
            "pagedown" | "pgdn" => Some("PageDown"),
            "home" => Some("Home"),
            "end" => Some("End"),
            "f1" => Some("F1"),
            "f2" => Some("F2"),
            "f3" => Some("F3"),
            "f4" => Some("F4"),
            "f5" => Some("F5"),
            "f6" => Some("F6"),
            "f7" => Some("F7"),
            "f8" => Some("F8"),
            "f9" => Some("F9"),
            "f10" => Some("F10"),
            "f11" => Some("F11"),
            "f12" => Some("F12"),
            _ => None,
        };
        if matched.is_some() {
            return matched;
        }
    }
    None
}

fn strip_tr_dative_suffix(token: &str) -> &str {
    for suffix in [
        "'ya", "'ye", "'a", "'e", "’ya", "’ye", "’a", "’e",
    ] {
        if let Some(stem) = token.strip_suffix(suffix) {
            return stem;
        }
    }
    token
}

fn parse_repeat(token: &str) -> Option<u8> {
    let n: u32 = token.parse().ok()?;
    if n == 0 {
        return None;
    }
    Some(n.clamp(1, 10) as u8)
}

/// Parses a single-intent EN+TR instant command, returning `None` for anything
/// ambiguous, multi-step, interrogative, overly long, or unsafe.
pub fn parse_instant_command(raw: &str) -> Option<InstantCommand> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_INSTANT_CHARS {
        return None;
    }
    if trimmed
        .chars()
        .any(|c| matches!(c, '\n' | '\r' | '?' | ',' | ';'))
    {
        return None;
    }

    let lower = Key::new(trimmed).tr;
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }

    for &w in &words {
        let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
        if QUESTION_WORDS.contains(&bare) || CONJUNCTION_WORDS.contains(&bare) {
            return None;
        }
    }

    // 1. Again
    if matches!(words.as_slice(), ["again"] | ["tekrar"] | ["bir", "daha"]) {
        return Some(InstantCommand::Again);
    }

    // 2. TabSwitch
    if matches!(
        words.as_slice(),
        ["next", "tab"]
            | ["sonraki", "sekme"]
            | ["sonraki", "sekmeye", "geç"]
            | ["sonraki", "sekmeye", "gec"]
    ) {
        return Some(InstantCommand::TabSwitch { next: true });
    }
    if matches!(
        words.as_slice(),
        ["prev", "tab"]
            | ["previous", "tab"]
            | ["önceki", "sekme"]
            | ["onceki", "sekme"]
            | ["önceki", "sekmeye", "geç"]
            | ["onceki", "sekmeye", "gec"]
            | ["önceki", "sekmeye", "gec"]
            | ["onceki", "sekmeye", "geç"]
    ) {
        return Some(InstantCommand::TabSwitch { next: false });
    }

    // 3. Scroll: EN `scroll up/down [N]`, TR `yukarı/aşağı kaydır [N]`
    match words.as_slice() {
        ["scroll", "up"] | ["yukarı", "kaydır"] | ["yukari", "kaydir"] => {
            return Some(InstantCommand::Scroll {
                direction: ScrollDir::Up,
                repeat: 1,
            });
        }
        ["scroll", "up", n] | ["yukarı", "kaydır", n] | ["yukari", "kaydir", n] => {
            return Some(InstantCommand::Scroll {
                direction: ScrollDir::Up,
                repeat: parse_repeat(n)?,
            });
        }
        ["scroll", "down"] | ["aşağı", "kaydır"] | ["asagi", "kaydir"] => {
            return Some(InstantCommand::Scroll {
                direction: ScrollDir::Down,
                repeat: 1,
            });
        }
        ["scroll", "down", n] | ["aşağı", "kaydır", n] | ["asagi", "kaydir", n] => {
            return Some(InstantCommand::Scroll {
                direction: ScrollDir::Down,
                repeat: parse_repeat(n)?,
            });
        }
        _ => {}
    }

    // 4. PressKey: EN `press <safe_key>`, TR `<key>'a bas` / `<key> tuşuna bas`
    if let ["press", key_tok] = words.as_slice() {
        let key = canonical_safe_key(key_tok)?;
        return Some(InstantCommand::PressKey {
            key: key.to_string(),
        });
    }
    if let [key_tok, "bas"] = words.as_slice() {
        let stem = strip_tr_dative_suffix(key_tok);
        let key = canonical_safe_key(stem)?;
        return Some(InstantCommand::PressKey {
            key: key.to_string(),
        });
    }
    if let [key_tok, "tuşuna" | "tusuna", "bas"] = words.as_slice() {
        let key = canonical_safe_key(key_tok)?;
        return Some(InstantCommand::PressKey {
            key: key.to_string(),
        });
    }

    // 5. ClickExact: preserve original casing of `<label>`
    let orig_words: Vec<&str> = trimmed.split_whitespace().collect();
    if orig_words.len() >= 2 && Key::new(orig_words[0]).ascii == "click" {
        let label = orig_words[1..]
            .join(" ")
            .trim()
            .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
            .trim()
            .to_string();
        if !label.is_empty() {
            return Some(InstantCommand::ClickExact { label });
        }
    }

    if orig_words.len() >= 2 {
        let last_lower = Key::new(orig_words[orig_words.len() - 1]).ascii;
        if last_lower == "tikla" {
            let mut end = orig_words.len() - 1;
            if end >= 2 {
                let prev_lower = Key::new(orig_words[end - 1]).ascii;
                if matches!(
                    prev_lower.as_str(),
                    "düğmesine" | "dugmesine" | "butonuna"
                ) {
                    end -= 1;
                }
            }
            let joined = orig_words[..end].join(" ");
            let label = strip_tr_dative_suffix(joined.trim())
                .trim()
                .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
                .trim()
                .to_string();
            if !label.is_empty() {
                return Some(InstantCommand::ClickExact { label });
            }
        }
    }

    None
}

fn sanitize_single_line(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = false;
    for ch in text.chars() {
        match ch {
            '\n' | '\r' | '\t' | ' ' => {
                if !prev_space && !out.is_empty() {
                    out.push(' ');
                    prev_space = true;
                }
            }
            '<' => {
                out.push_str("&lt;");
                prev_space = false;
            }
            '>' => {
                out.push_str("&gt;");
                prev_space = false;
            }
            other => {
                out.push(other);
                prev_space = false;
            }
        }
    }
    out.trim_end().to_string()
}

/// Formats a single-line sanitized `<system-update type="instant_action">` note.
pub fn format_instant_system_update(command: &InstantCommand, summary: &str) -> String {
    let cmd_desc = match command {
        InstantCommand::Scroll { direction, repeat } => match direction {
            ScrollDir::Up => format!("scroll up x{repeat}"),
            ScrollDir::Down => format!("scroll down x{repeat}"),
        },
        InstantCommand::TabSwitch { next: true } => "tab_switch next".to_string(),
        InstantCommand::TabSwitch { next: false } => "tab_switch prev".to_string(),
        InstantCommand::PressKey { key } => format!("press_key {}", sanitize_single_line(key)),
        InstantCommand::Again => "again".to_string(),
        InstantCommand::ClickExact { label } => {
            format!("click_exact {}", sanitize_single_line(label))
        }
    };
    let clean_summary = sanitize_single_line(summary);
    format!(
        "<system-update type=\"instant_action\">{cmd_desc}: {clean_summary}</system-update>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_en_and_tr_commands() {
        assert_eq!(
            parse_instant_command("scroll down 3"),
            Some(InstantCommand::Scroll {
                direction: ScrollDir::Down,
                repeat: 3
            })
        );
        assert_eq!(
            parse_instant_command("yukarı kaydır 25"),
            Some(InstantCommand::Scroll {
                direction: ScrollDir::Up,
                repeat: 10
            })
        );
        assert_eq!(
            parse_instant_command("next tab"),
            Some(InstantCommand::TabSwitch { next: true })
        );
        assert_eq!(
            parse_instant_command("önceki sekmeye geç"),
            Some(InstantCommand::TabSwitch { next: false })
        );
        assert_eq!(
            parse_instant_command("press enter"),
            Some(InstantCommand::PressKey {
                key: "Enter".to_string()
            })
        );
        assert_eq!(
            parse_instant_command("Escape tuşuna bas"),
            Some(InstantCommand::PressKey {
                key: "Escape".to_string()
            })
        );
        assert_eq!(
            parse_instant_command("F5'e bas"),
            Some(InstantCommand::PressKey {
                key: "F5".to_string()
            })
        );
        assert_eq!(parse_instant_command("again"), Some(InstantCommand::Again));
        assert_eq!(
            parse_instant_command("bir daha"),
            Some(InstantCommand::Again)
        );
        assert_eq!(
            parse_instant_command("click Save Changes"),
            Some(InstantCommand::ClickExact {
                label: "Save Changes".to_string()
            })
        );
        assert_eq!(
            parse_instant_command("Kaydet düğmesine tıkla"),
            Some(InstantCommand::ClickExact {
                label: "Kaydet".to_string()
            })
        );
        assert_eq!(
            parse_instant_command("Gönder'e tıkla"),
            Some(InstantCommand::ClickExact {
                label: "Gönder".to_string()
            })
        );
        assert_eq!(
            parse_instant_command("YUKARI KAYDIR 2"),
            Some(InstantCommand::Scroll {
                direction: ScrollDir::Up,
                repeat: 2
            })
        );
        assert_eq!(
            parse_instant_command("AŞAĞI'ya bas"),
            Some(InstantCommand::PressKey {
                key: "Down".to_string()
            })
        );
        assert_eq!(
            parse_instant_command("İptal düğmesine tıkla"),
            Some(InstantCommand::ClickExact {
                label: "İptal".to_string()
            })
        );
    }

    #[test]
    fn rejects_unsafe_multi_intent_and_questions() {
        assert_eq!(parse_instant_command(""), None);
        assert_eq!(parse_instant_command(&"a".repeat(161)), None);
        assert_eq!(parse_instant_command("scroll down\nclick ok"), None);
        assert_eq!(parse_instant_command("scroll down?"), None);
        assert_eq!(parse_instant_command("kaydır mı"), None);
        assert_eq!(parse_instant_command("scroll down and click Save"), None);
        assert_eq!(parse_instant_command("scroll down, click Save"), None);
        assert_eq!(parse_instant_command("scroll down; click Save"), None);
        assert_eq!(parse_instant_command("press Alt+F4"), None);
        assert_eq!(parse_instant_command("press Delete"), None);
        assert_eq!(parse_instant_command("press Backspace"), None);
        assert_eq!(parse_instant_command("press Win"), None);
    }

    #[test]
    fn formats_single_line_sanitized_system_update() {
        let cmd = InstantCommand::ClickExact {
            label: "Save".to_string(),
        };
        let formatted = format_instant_system_update(&cmd, "clicked\n<Save>\tok");
        assert!(!formatted.contains('\n'));
        assert_eq!(
            formatted,
            "<system-update type=\"instant_action\">click_exact Save: clicked &lt;Save&gt; ok</system-update>"
        );
    }
}
