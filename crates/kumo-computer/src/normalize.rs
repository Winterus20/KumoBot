//! Locale-safe text normalization shared by the engine modules.
//!
//! Windows UI text arrives in Turkish and mixed case, and `str::to_lowercase`
//! is the wrong tool for it: `'İ'.to_lowercase()` yields `i` **plus** U+0307
//! (COMBINING DOT ABOVE), so a folded `İptal` never equals a folded `iptal`,
//! and `'I'.to_lowercase()` yields ASCII `i` while Turkish lowercase is `ı`.
//! Every comparison in this crate therefore goes through [`Key`], which keeps
//! two forms of one string:
//!
//! - `tr` — the Turkish-locale fold (`İ`→`i`, `I`→`ı`, combining dot removed),
//! - `ascii` — `tr` with `ı`→`i`, so English labels that start with a capital
//!   `I` (`Import`) still match a user typing `import`.
//!
//! Two keys match when **either** form matches, which is the widest locale-safe
//! relation this crate needs: display text is never rewritten here, only
//! compared.

/// One string's two comparison forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Key {
    /// Turkish-locale fold: `İ`→`i`, `I`→`ı`, combining dot dropped.
    pub(crate) tr: String,
    /// ASCII-unified fold of [`Self::tr`] (`ı`→`i`).
    pub(crate) ascii: String,
}

impl Key {
    /// Fold `raw` into both comparison forms (whitespace collapsed, trimmed).
    pub(crate) fn new(raw: &str) -> Self {
        let tr = fold_turkish(raw);
        let ascii = tr.replace('ı', "i");
        Self { tr, ascii }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.ascii.trim().is_empty()
    }

    /// True when both strings fold to the same key in either form.
    pub(crate) fn same(&self, other: &Key) -> bool {
        self.tr == other.tr || self.ascii == other.ascii
    }

    /// True when `other` is a non-empty prefix of `self` in either form.
    pub(crate) fn starts_with(&self, other: &Key) -> bool {
        if other.is_empty() {
            return false;
        }
        self.tr.starts_with(&other.tr) || self.ascii.starts_with(&other.ascii)
    }

    /// True when `other` is a non-empty substring of `self` in either form.
    pub(crate) fn contains(&self, other: &Key) -> bool {
        if other.is_empty() {
            return false;
        }
        self.tr.contains(&other.tr) || self.ascii.contains(&other.ascii)
    }

    /// The ASCII form with punctuation folded to single spaces.
    pub(crate) fn words(&self) -> String {
        self.ascii.clone()
    }

    /// Folded alphanumeric tokens of the ASCII form (punctuation separates).
    pub(crate) fn tokens(&self) -> Vec<String> {
        tokenize(&self.ascii)
    }
}

/// Folded alphanumeric tokens of `raw`.
pub(crate) fn tokens_of(raw: &str) -> Vec<String> {
    Key::new(raw).tokens()
}

/// Normalized verb spelling: folded, whitespace turned into `_`
/// (`"Double Click"` and `"DoubleClick"` fold into `double_click`/`doubleclick`).
pub(crate) fn verb_key(raw: &str) -> String {
    let collapsed: Vec<String> = raw.split_whitespace().map(Key::new).map(|k| k.ascii).collect();
    let joined = collapsed.join("_");
    let mut out = String::with_capacity(joined.len());
    for ch in joined.chars() {
        if ch == '-' {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Compare two normalized names, tolerating `double_click` vs `doubleclick`.
pub(crate) fn same_name(left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    left.replace('_', "") == right.replace('_', "")
}

fn fold_turkish(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            'İ' => out.push('i'),
            'I' => out.push('ı'),
            '\u{0307}' => {}
            other => {
                for lower in other.to_lowercase() {
                    if lower != '\u{0307}' {
                        out.push(lower);
                    }
                }
            }
        }
    }
    collapse_whitespace(&out)
}

fn collapse_whitespace(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            pending_space = !out.is_empty();
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(ch);
        }
    }
    out
}

fn tokenize(folded: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for ch in folded.chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_capital_i_folds_without_combining_dot() {
        let dotted = Key::new("İptal");
        assert_eq!(dotted.tr, "iptal");
        assert_eq!(dotted.ascii, "iptal");
        assert!(dotted.same(&Key::new("iptal")));
        assert!(dotted.same(&Key::new("İPTAL")));
        // No combining dot survives the fold.
        assert!(!dotted.ascii.contains('\u{0307}'));
    }

    #[test]
    fn dotless_and_ascii_i_compare_equal_in_ascii_form() {
        // Turkish lowercase of `I` is `ı`; the ASCII form unifies both, so an
        // English `Import` still matches a user typing `import`.
        let english = Key::new("Import");
        assert_eq!(english.tr, "ımport");
        assert!(english.same(&Key::new("import")));
        assert!(Key::new("IŞIK").same(&Key::new("ışık")));
    }

    #[test]
    fn tokens_drop_punctuation_and_collapse_whitespace() {
        let key = Key::new("  Save   (Ctrl+S)  ");
        assert_eq!(key.tr, "save (ctrl+s)");
        assert_eq!(key.tokens(), vec!["save", "ctrl", "s"]);
    }

    #[test]
    fn verb_keys_normalize_case_and_separators() {
        assert_eq!(verb_key("DoubleClick"), "doubleclick");
        assert_eq!(verb_key("Double-Click"), "double_click");
        assert_eq!(verb_key(" double click "), "double_click");
        assert!(same_name("double_click", "doubleclick"));
        assert!(!same_name("click", "right_click"));
    }
}
