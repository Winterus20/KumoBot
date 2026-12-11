use std::collections::BTreeMap;

use kumo_provider::ChatToolDef;

const MAX_TOOL_NAME_LEN: usize = 64;

// ---------------------------------------------------------------------------
// Tool registry
// ---------------------------------------------------------------------------

/// Where a tool definition came from; drives name-collision precedence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolSource {
    Builtin,
    Management,
    Plugin(String),
    Mcp(String),
}

impl ToolSource {
    /// Builtin > Management > Plugin > Mcp.
    pub fn precedence(&self) -> u8 {
        match self {
            ToolSource::Builtin => 3,
            ToolSource::Management => 2,
            ToolSource::Plugin(_) => 1,
            ToolSource::Mcp(_) => 0,
        }
    }

    /// Human-readable origin used in collision diagnostics.
    pub fn describe(&self) -> String {
        match self {
            ToolSource::Builtin => "builtin".to_string(),
            ToolSource::Management => "management".to_string(),
            ToolSource::Plugin(id) => format!("plugin '{id}'"),
            ToolSource::Mcp(name) => format!("mcp '{name}'"),
        }
    }
}

#[derive(Debug)]
struct RegistryEntry {
    def: ChatToolDef,
    source: ToolSource,
}

/// Deterministically merges tool definitions from every source. Names are
/// unique after `insert`; `into_sorted_vec` yields a name-sorted vec so the
/// serialized tool block is byte-stable across iterations.
#[derive(Debug, Default)]
pub struct ToolRegistry {
    entries: BTreeMap<String, RegistryEntry>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    /// Inserts `def`, resolving name collisions by source precedence.
    ///
    /// Returns `Err` only when two *different* registrations claim the same
    /// name at the same precedence (the incoming definition is the loser).
    pub fn insert(&mut self, def: ChatToolDef, source: ToolSource) -> Result<(), String> {
        if !is_valid_tool_name(&def.name) {
            return Err(format!(
                "invalid tool name '{}': must match ^[a-zA-Z0-9_-]{{1,{MAX_TOOL_NAME_LEN}}}$",
                def.name
            ));
        }
        let Some(existing) = self.entries.get(&def.name) else {
            self.entries
                .insert(def.name.clone(), RegistryEntry { def, source });
            return Ok(());
        };
        if existing.def == def && existing.source == source {
            return Ok(());
        }
        let existing_rank = existing.source.precedence();
        let incoming_rank = source.precedence();
        if incoming_rank > existing_rank {
            self.entries
                .insert(def.name.clone(), RegistryEntry { def, source });
            Ok(())
        } else if incoming_rank < existing_rank {
            Ok(())
        } else if existing.source == source {
            // Same source claiming a name twice (e.g. one plugin shipping two
            // tools with the same name): keep the first registration so the
            // result is deterministic, but surface the authoring bug.
            tracing::warn!(
                tool = %def.name,
                source = %source.describe(),
                "tool name registered twice by the same source; keeping the first definition"
            );
            Ok(())
        } else {
            Err(format!(
                "tool name collision for '{}': {} and {} have the same precedence; keeping the first registration ({}). Rename one of them.",
                def.name,
                existing.source.describe(),
                source.describe(),
                existing.source.describe()
            ))
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up a winning definition. Used by tests and by callers that validate before
    /// advertising the tool list.
    #[allow(dead_code)]
    pub fn get(&self, name: &str) -> Option<&ChatToolDef> {
        self.entries.get(name).map(|entry| &entry.def)
    }

    /// Consumes the registry and returns the winning definitions sorted by name.
    pub fn into_sorted_vec(self) -> Vec<ChatToolDef> {
        self.entries.into_values().map(|entry| entry.def).collect()
    }
}

/// Tool names must be provider-safe: `^[a-zA-Z0-9_-]{1,64}$`.
pub fn is_valid_tool_name(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_TOOL_NAME_LEN {
        return false;
    }
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}
