//! Notification types for toasts and the title-bar progress chip (ADR 0014, ADR 0059). Plain mirrors of the plugin API's
//! `notification`, `progress`, `button` and `color` (the wasmtime-generated ones live in `moe-plugins`), so `moe-ui` can
//! hold the toast model and still build for wasm32 (ADR 0050). The shell converts at the plugin boundary, matching every
//! variant, so a new WIT variant fails to compile there.

use serde::{Deserialize, Serialize};

/// Owner name of the notices the app raises itself; any other owner is a plugin.
pub const APP: &str = "Moe";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    Accent,
    Red,
    Amber,
    Green,
    Muted,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    None,
    Indeterminate,
    Fraction(f64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub label: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    pub color: Color,
    pub progress: Progress,
    /// Stays until dismissed; otherwise it fades after a few seconds (never while it has progress).
    pub sticky: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
}

/// A notification change from a plugin, or from the app itself (plugin "Moe").
#[derive(Clone, Debug, PartialEq)]
pub enum NoteOp {
    Set { plugin: String, id: String, n: Notification },
    Dismiss { plugin: String, id: String },
}
