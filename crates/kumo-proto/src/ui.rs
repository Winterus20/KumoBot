use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Semantic tone for badges, stats, and action buttons in Server-Driven UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum UiBadgeTone {
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}

/// Input field definition inside a `UiBlock::Form`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UiFormField {
    pub name: String,
    pub label: String,
    pub field_type: String,
    pub placeholder: Option<String>,
    pub default_value: Option<String>,
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

/// Server-Driven UI block primitives rendered across desktop, web, and mobile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum UiBlock {
    Card {
        title: String,
        subtitle: Option<String>,
        children: Vec<UiBlock>,
    },
    Stat {
        label: String,
        value: String,
        hint: Option<String>,
        tone: Option<UiBadgeTone>,
    },
    List {
        items: Vec<String>,
        ordered: bool,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Markdown {
        content: String,
    },
    Form {
        action_id: String,
        submit_label: String,
        fields: Vec<UiFormField>,
    },
    Button {
        action_id: String,
        label: String,
        tone: Option<UiBadgeTone>,
        payload: Option<serde_json::Value>,
    },
    Badge {
        label: String,
        tone: UiBadgeTone,
    },
}

/// Plugin-registered Server-Driven UI panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UiPanel {
    pub id: String,
    pub plugin_id: String,
    pub title: String,
    pub blocks: Vec<UiBlock>,
    pub updated_at: String,
}

/// Client action dispatched from a `UiBlock::Button` or `UiBlock::Form`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UiActionRequest {
    pub panel_id: String,
    pub action_id: String,
    pub payload: serde_json::Value,
}

/// Daemon response after handling a UI panel action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct UiActionResponse {
    pub ok: bool,
    pub message: Option<String>,
    pub panel: Option<UiPanel>,
}
