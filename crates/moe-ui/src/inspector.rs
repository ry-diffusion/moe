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
