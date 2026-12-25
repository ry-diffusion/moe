//! How the window looks and speaks, and what Moe does with the system.

use moe_kit::settings::{group, line};
use moe_proto::{Command, Preference};
use rune::El;
use rune_kit::Kit;

use super::{Ask, State, To, choice, named_by, setting, shown, stale};

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    let i = &s.i18n;
    if let Err(until) = shown(s, k, &s.model.set.prefs, Ask::Preferences) {
        return until;
    }
    let Some(p) = s.model.preferences() else {
        return Vec::new();
    };
    let set = |preference| To::Write(Command::SetPreference { preference });
    let languages = [("en", "English"), ("pt-BR", "Português (Brasil)")];
    let languages = languages.map(|(code, name)| (code.to_string(), name.to_string()));
    let hint = |id: &str| Some(i.t(id));
    let look = vec![
        choice(
            s,
            k,
            layer,
            "set-appearance",
            (i.t("set-appearance"), None),
            &p.appearance,
            named_by(s, "set-appearance", &["system", "light", "dark"]),
            |v| set(Preference::Appearance(v)),
        ),
        choice(
            s,
            k,
            layer,
            "set-chat-style",
            (i.t("set-chat-style"), hint("set-chat-style-hint")),
            &p.chat_style,
            named_by(s, "set-chat-style", &["claude", "antigravity"]),
            |v| set(Preference::ChatStyle(v)),
        ),
        choice(
            s,
            k,
            layer,
            "set-language",
            (i.t("set-language"), None),
            &p.language,
            languages.into(),
            |v| set(Preference::Language(v)),
        ),
        setting(s, k, "set-group-column", p.group_column, |on| {
            Command::SetPreference {
                preference: Preference::GroupColumn(on),
            }
        }),
    ];
    let awake = ["off", "while_agents_run", "always"];
    let system = vec![
        choice(
            s,
            k,
            layer,
            "set-keep-awake",
            (i.t("set-keep-awake"), hint("set-keep-awake-hint")),
            &p.keep_awake,
            named_by(s, "keep-awake", &awake),
            |v| set(Preference::KeepAwake(v)),
        ),
        setting(s, k, "set-notifications", p.notifications, |on| {
            Command::SetPreference {
                preference: Preference::Notifications(on),
            }
        }),
        setting(s, k, "set-progress-in-header", p.progress_in_header, |on| {
            Command::SetPreference {
                preference: Preference::ProgressInHeader(on),
            }
        }),
        line(
            k,
            i.t("set-about"),
            Some(format!("Moe {}", env!("CARGO_PKG_VERSION"))),
            None,
        ),
    ];
    let stale = stale(s, k, &s.model.set.prefs, Ask::Preferences);
    let groups = [
        group(k, "set-grp-look", i.t("set-grp-look"), None, look),
        group(k, "set-grp-system", i.t("set-grp-system"), None, system),
    ];
    stale.into_iter().chain(groups).collect()
}
