//! Tools and reliability, and which projects join the routine notices of their orchestrator.

use moe_kit::settings::group;
use moe_proto::{Command, Preference};
use rune::El;
use rune_kit::Kit;

use super::{Ask, State, To, flag, projects, setting, shown, stale};

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    if let Err(until) = shown(s, k, &s.model.set.prefs, Ask::Preferences) {
        return until;
    }
    let Some(p) = s.model.preferences() else {
        return Vec::new();
    };
    let tools = vec![
        setting(s, k, "set-blast-radius", p.blast_radius, |on| {
            Command::SetBlastRadius { on }
        }),
        setting(s, k, "set-run-task", p.run_task, |on| {
            Command::SetPreference {
                preference: Preference::RunTask(on),
            }
        }),
        setting(s, k, "set-script-only", p.script_only, |on| {
            Command::SetPreference {
                preference: Preference::ScriptOnly(on),
            }
        }),
    ];
    let recovery = vec![
        setting(s, k, "set-auto-continue", p.auto_continue, |on| {
            Command::SetPreference {
                preference: Preference::AutoContinue(on),
            }
        }),
        setting(s, k, "set-io-warning", p.io_warning, |on| {
            Command::SetPreference {
                preference: Preference::IoWarning(on),
            }
        }),
    ];
    let talks = vec![setting(
        s,
        k,
        "set-move-conversations",
        crate::moving::is_allowed(s, s.in_use()),
        |on| Command::SetPreference {
            preference: Preference::MoveConversations(on),
        },
    )];
    let joins = projects(s).into_iter().map(|(project, name)| {
        let on = !p.unbatched_projects.contains(&project);
        let key = format!("set-of-notices-{project}");
        flag(s, k, &key, (name, None), on, move |on| {
            let project = project.clone();
            let preference = Preference::BatchNotices { project, on };
            To::Write(Command::SetPreference { preference })
        })
    });
    let joins: Vec<El> = joins.collect();
    let notices = (!joins.is_empty()).then(|| {
        let hint = Some(i.t("set-notices-hint"));
        group(k, "set-notices", i.t("set-notices"), hint, joins)
    });
    let stale = stale(s, k, &s.model.set.prefs, Ask::Preferences);
    let groups = [
        group(k, "set-grp-tools", i.t("set-grp-tools"), None, tools),
        group(
            k,
            "set-grp-recovery",
            i.t("set-grp-recovery"),
            None,
            recovery,
        ),
        group(k, "set-grp-talks", i.t("set-grp-talks"), None, talks),
    ];
    stale.into_iter().chain(groups).chain(notices).collect()
}
