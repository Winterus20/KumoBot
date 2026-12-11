use super::*;

use kumo_proto::{BotProfile, BotRole};

/// Validates a delegation transition from `caller` to `target` at `current_depth`.
///
/// Enforces:
/// - No self-delegation.
/// - Root caller (`current_depth == 0`) must have `BotRole::Primary`.
/// - `next_depth <= max_delegation_depth` (defaults to `3` if configured as `0`).
pub fn validate_delegation(
    caller: &BotProfile,
    target: &BotProfile,
    current_depth: u32,
) -> BotResult<u32> {
    if current_depth == 0 && caller.role != BotRole::Primary {
        return Err(BotError::NotPrimary(caller.id.clone()));
    }
    if caller.id == target.id {
        return Err(BotError::SelfDelegation(caller.id.clone()));
    }

    let max_depth = if caller.max_delegation_depth == 0 {
        DEFAULT_MAX_DELEGATION_DEPTH
    } else {
        caller.max_delegation_depth
    };
    let next_depth = current_depth.saturating_add(1);
    if next_depth > max_depth {
        return Err(BotError::DelegationDepthExceeded {
            depth: next_depth,
            max_depth,
        });
    }
    Ok(next_depth)
}

/// Formats a `<system-update>` roster notification suitable for appending at the message tail
/// without mutating the fixed system prompt prefix.
pub fn format_roster_update(bots: &[BotProfile]) -> String {
    let mut lines = Vec::with_capacity(bots.len() + 2);
    lines.push("<system-update type=\"bot_roster\">".to_string());
    for bot in bots {
        let role = match bot.role {
            BotRole::Primary => "primary",
            BotRole::Worker => "worker",
        };
        lines.push(format!(
            "- id={} | name={} | role={} | model={} | primary={}",
            bot.id, bot.name, role, bot.model, bot.is_primary
        ));
    }
    lines.push("</system-update>".to_string());
    lines.join("\n")
}
