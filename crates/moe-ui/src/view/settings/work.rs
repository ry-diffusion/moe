//! What a conversation shows, and how much the orchestrator does by itself.

use moe_kit::settings::group;
use moe_proto::{Command, Preference};
use rune::El;
use rune_kit::Kit;

use super::{Ask, State, To, choice, named_by, number, setting, shown, stale};

/// The most minutes the routine notices wait (`moe-host`: `notices::MAX_BATCH_MINUTES`).
const MINUTES: u32 = 24 * 60;

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    let i = &s.i18n;
    if let Err(until) = shown(s, k, &s.model.set.prefs, Ask::Preferences) {
        return until;
    }
    let Some(p) = s.model.preferences() else {
        return Vec::new();
    };
    let set = |preference| To::Write(Command::SetPreference { preference });
    let hint = |id: &str| Some(i.t(id));
    let displays = ["summarized", "highlights", "omitted"];
    let chat = vec![
        choice(
            s,
            k,
            layer,
            "set-thinking-display",
            (
                i.t("set-thinking-display"),
                hint("set-thinking-display-hint"),
            ),
            &p.thinking_display,
            named_by(s, "thinking", &displays),
            |v| set(Preference::ThinkingDisplay(v)),
        ),
        setting(s, k, "set-thinking", p.thinking, |on| {
            Command::SetPreference {
                preference: Preference::Thinking(on),
            }
        }),
        setting(s, k, "set-tasks-full", p.tasks_full, |on| {
            Command::SetPreference {
                preference: Preference::TasksFull(on),
            }
        }),
    ];
    let flow = vec![
        choice(
            s,
            k,
            layer,
            "set-orchestrator",
            (i.t("set-orchestrator"), hint("set-orchestrator-hint")),
            &p.orchestrator_level,
            named_by(s, "lvl-name", &["off", "lite", "full", "ultra"]),
            |v| set(Preference::OrchestratorLevel(v)),
        ),
        setting(s, k, "set-auto-archive", p.auto_archive, |on| {
            Command::SetPreference {
                preference: Preference::AutoArchive(on),
            }
        }),
        number(
            s,
            k,
            "notice-minutes",
            (i.t("set-notice-minutes"), hint("set-notice-minutes-hint")),
            p.notice_minutes,
            (1, MINUTES),
            |n| Command::SetPreference {
                preference: Preference::NoticeMinutes(n),
            },
        ),
    ];
    let stale = stale(s, k, &s.model.set.prefs, Ask::Preferences);
    let groups = [
        group(k, "set-grp-chat", i.t("set-grp-chat"), None, chat),
        group(k, "set-grp-flow", i.t("set-grp-flow"), None, flow),
    ];
    stale.into_iter().chain(groups).collect()
}
