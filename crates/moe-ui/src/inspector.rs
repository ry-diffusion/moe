//! The inspector, the Overview at the right of a session (card #702). The screen is `impl Ui`; this first cut holds its state.

use std::collections::HashSet;

/// What the inspector remembers between frames.
#[derive(Default)]
pub struct InspectorState {
    /// Sessions whose Subagentes list is expanded past `SUBS_SHOWN` rows.
    pub subs_open: HashSet<u64>,
    /// Expanded subagent tool rows (`(session_id, tool_id)`): their steps show.
    pub sub_detail_open: HashSet<(u64, String)>,
}

/// A plugin's section in the inspector, as plain data: what the plugin host holds (`wit_ui::Panel`) is converted by the shell
/// (`ShellReads::inspector_panels`), so this crate never names `moe-plugins` (ADR 0005).
#[derive(Clone, Debug, PartialEq)]
pub struct PluginPanel {
    pub plugin: String,
    pub title: String,
    pub items: Vec<PanelItem>,
    /// What a click on the title sends back to the plugin.
    pub action: Option<String>,
}

/// One row of a plugin's section: a coloured dot and a line, clickable when it carries an action.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelItem {
    pub text: String,
    pub color: crate::plugin::Color,
    pub action: Option<String>,
}
