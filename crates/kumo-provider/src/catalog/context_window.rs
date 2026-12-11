/// Conservative context window defaults per model family, used only when the provider did not
/// report a window for the model.
///
/// These are deliberately the *smallest* window a family commonly ships with: under-estimating
/// makes the memory layer compact earlier (safe), while over-estimating overflows the request.
fn family_default_context_window(model: &str) -> Option<u64> {
    let id = model.trim().to_ascii_lowercase();
    if id.is_empty() {
        return None;
    }
    // Strip a vendor prefix such as `anthropic/` or `openrouter/openai/`.
    let leaf = id.rsplit('/').next().unwrap_or(id.as_str());

    if leaf.contains("claude") {
        return Some(200_000);
    }
    if leaf.contains("gemini") {
        return Some(1_000_000);
    }
    if leaf.contains("deepseek") {
        return Some(128_000);
    }
    // Reasoning families (`o1`, `o3`, `o4-mini`) share a 200k window.
    if is_reasoning_family(leaf) {
        return Some(200_000);
    }
    if leaf.contains("gpt-3.5") || leaf.contains("gpt-35") {
        return Some(16_385);
    }
    if leaf.contains("gpt") {
        return Some(128_000);
    }
    if leaf == "auto" || leaf.starts_with("auto") || leaf.contains("copilot") {
        // Copilot `auto` routes to the account's default model; assume the smallest common window.
        return Some(128_000);
    }
    None
}

/// True for OpenAI reasoning ids such as `o1`, `o3-mini`, `o4-mini`.
fn is_reasoning_family(leaf: &str) -> bool {
    let mut chars = leaf.chars();
    if chars.next() != Some('o') {
        return false;
    }
    matches!(chars.next(), Some(digit) if digit.is_ascii_digit())
}

/// Resolves a model id to a usable context window for budgeting.
///
/// Returns `None` for unknown families instead of guessing: the caller must then fall back to
/// the legacy `compact_after_tokens` behaviour rather than inventing a window.
pub fn context_window_for(model_id: &str) -> Option<u64> {
    family_default_context_window(model_id)
}

/// Resolves the context window to budget against, preferring the window the provider reported.
pub fn resolve_context_window(model_id: &str, reported: Option<u64>) -> Option<u64> {
    reported
        .filter(|w| *w > 0)
        .or_else(|| context_window_for(model_id))
}
