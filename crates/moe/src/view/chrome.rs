//! The title bar is drawn by `moe_ui::chrome` (card #708); the shell gathers what it shows. The orchestrator's title is told apart here.

use std::path::PathBuf;

use moe_ui::chrome::TitleBarModel;

use crate::app::Moe;
use crate::theme::Pal;
use super::*;

impl Moe {
    /// What the title bar draws: the session or board on screen, its menus' state, the plugin buttons and the slow I/O stats.
    pub(crate) fn title_bar_data(&self, p: &Pal) -> TitleBarModel {
        let i = &self.i18n;
        let has_session = self.current_id().is_some() && self.board.is_none();
        let folder = self.current().map_or(self.cwd.as_path(), |s| s.cwd());
        let project = self.board.as_deref().or_else(|| {
            self.projects().iter().find(|path| {
                path.as_path() == folder || self.worktrees_of(path).iter().any(|tree| tree.path == folder)
            }).map(PathBuf::as_path)
        }).unwrap_or(folder);
        let project = self.project_name(project);
        let title = if self.board.is_some() {
            i.t("m-board")
        } else {
            self.current().map_or_else(|| project.clone(), |s| {
                let raw = s.display_title();
                if raw.is_empty() {
                    i.t("untitled")
                } else if s.role() == "coordinator" && is_orchestrator_title(raw) {
                    i.t("orchestrator")
                } else {
                    raw.to_string()
                }
            })
        };
        // Orchestrator ↔ Board: shown on a project's board and on its orchestrator chat.
        let orch_switch: Option<(PathBuf, bool)> = match (&self.board, self.current()) {
            (Some(b), _) => Some((b.clone(), true)),
            (None, Some(s)) if s.role() == "coordinator" => Some((s.cwd().to_path_buf(), false)),
            _ => None,
        };
        let side_on = self.current_id().and_then(|s| self.layout_of(s)).is_some_and(crate::tiles::Layout::side_open);
        let plugin_views = self.plugin_views_snapshot();
        let active_plugin_view = self.current_id().and_then(|s| self.shown_plugin_key(s, &plugin_views));
        let (plugin_buttons, pending_busy) = self.with_plugin_shared(|sh| {
            let btns: Vec<_> = sh
                .views
                .iter()
                .map(|((pl, id), v)| {
                    let is_on = active_plugin_view.as_ref().is_some_and(|k| k.0 == *pl && k.1 == *id);
                    let dot = v.badge.as_ref().map(|b| color_of(p, b.color));
                    let busy = sh.busy.contains(pl);
                    (pl.clone(), id.clone(), v.title.clone(), crate::panels::plugin_icon_path(v.icon.as_deref()), dot, is_on, busy)
                })
                .collect();
            let pending = sh.busy.iter().any(|pl| !sh.views.keys().any(|(vp, _)| vp == pl));
            (btns, pending)
        });
        TitleBarModel {
            has_session,
            board: self.board.clone(),
            sidebar_open: self.sidebar_open,
            inspector_open: self.inspector_open && has_session,
            project,
            title,
            renaming: self.renaming.is_some(),
            card_pop: self.current().and_then(leading_card_id).and_then(|cid| self.card_popover_for(cid)),
            orch_switch,
            awake_mode: self.mirror.keep_awake_mode,
            awake_hold: self.keep_awake_hold(),
            view_mode: self.view_mode,
            back: self.can_go(true),
            fwd: self.can_go(false),
            side_on,
            current: self.current_id(),
            plugin_buttons,
            pending_busy,
            // Memory only: the stats were read on the plugin tick (card #302).
            host_pill: None, slow_io: self.io_slow.then(|| moe_host::iostats::slowest(6).into_iter().map(|s| (s.what, s.max_ms, s.count)).collect()),
        }
    }
}

/// The `orch-session` prefix ("Orchestrator · ") of every language: a title saved in either one
/// still counts after the language is switched.
fn orchestrator_prefixes() -> &'static [String] {
    static PREFIXES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    PREFIXES.get_or_init(|| {
        [moe_i18n::Lang::En, moe_i18n::Lang::PtBr]
            .into_iter()
            .map(|l| moe_i18n::I18n::new(l).ta("orch-session", &[("name", String::new().into())]))
            .collect()
    })
}

/// Whether `title` is an orchestrator session title (the key `orch-session` filled with a project name).
fn is_orchestrator_title(title: &str) -> bool {
    orchestrator_prefixes().iter().any(|p| title.starts_with(p.as_str()))
}

#[cfg(test)]
mod orchestrator_title_tests {
    use super::*;

    #[test]
    fn recognises_the_orchestrator_title_in_both_languages() {
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let t = moe_i18n::I18n::new(lang).ta("orch-session", &[("name", "moe".to_string().into())]);
            assert!(is_orchestrator_title(&t), "{t}");
        }
        assert!(is_orchestrator_title("Orquestrador · moe"));
        assert!(is_orchestrator_title("Orchestrator · moe"));
        assert!(!is_orchestrator_title("Fix the orchestrator"));
        assert!(!is_orchestrator_title("Orchestrator"));
    }
}
