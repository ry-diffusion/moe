//! How the window looks and speaks, and what Moe does with the system.

use std::sync::Arc;

use moe_kit::button::small;
use moe_kit::controls::switch;
use moe_kit::settings::{group, line};
use moe_proto::{Command, Preference};
use rune::El;
use rune_kit::{Kit, Switch};

use crate::browser::{Engine, EngineHas};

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
            named_by(s, "set-chat-style", &["claude", "antigravity", "moe"]),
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
        overview(s, k),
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
            Some(format!("Moe {}", moe_core::version::full())),
            None,
        ),
    ];
    let stale = stale(s, k, &s.model.set.prefs, Ask::Preferences);
    let groups = [
        group(k, "set-grp-look", i.t("set-grp-look"), None, look),
        group(k, "set-grp-system", i.t("set-grp-system"), None, system),
    ];
    stale
        .into_iter()
        .chain(groups)
        .chain(browser(s, k))
        .collect()
}

/// The line of what goes on, and its page. It is of this window, as the tabs are.
fn overview(s: &State, k: &Kit) -> El {
    let title = s.i18n.t("set-overview");
    let look = Switch::new(!s.overview.off)
        .label(title.clone())
        .hide_label()
        .on_toggle(|s: &mut State| s.overview.off = !s.overview.off);
    let hint = Some(s.i18n.t("set-overview-hint"));
    line(k, title, hint, Some(switch(k, "set-overview", look)))
}

/// How the engine's files are on this computer, and what may be done with them. `None`: it is another computer.
pub(in crate::view) fn engine_files(s: &State, k: &Kit) -> Option<(String, Option<El>)> {
    let i = &s.i18n;
    let engine = s.browser.engine.as_ref().filter(|_| s.model.local)?;
    let has = engine.has();
    let act = |key: &str, name: String, press: fn(&dyn Engine, rune::Waker)| {
        small(k, key, name, |b| {
            b.on_press(move |s: &mut State| {
                let waker = s.waker.clone();
                if let Some(engine) = &s.browser.engine {
                    press(engine.as_ref(), waker.unwrap_or_else(|| Arc::new(|| {})));
                }
            })
        })
    };
    let mb = |bytes: u64| (bytes / 1_000_000).to_string();
    let sizes = |id: &str, download: u64, disk: u64| {
        i.ta(
            id,
            &[("download", mb(download).into()), ("disk", mb(disk).into())],
        )
    };
    let get = |name: &str| {
        act("set-browser-engine-get", i.t(name), |e, news| {
            e.install(news);
        })
    };
    Some(match has {
        EngineHas::Unsupported => (i.t("set-browser-engine-none"), None),
        EngineHas::NoPrograms => (i.t("set-browser-engine-bare"), None),
        EngineHas::Absent { download, disk } => (
            sizes("set-browser-engine-absent", download, disk),
            Some(get("set-browser-engine-download")),
        ),
        EngineHas::Getting { done, total } => (
            i.ta(
                "set-browser-engine-getting",
                &[("done", mb(done).into()), ("total", mb(total).into())],
            ),
            Some(act(
                "set-browser-engine-cancel",
                i.t("act-cancel"),
                |e, _| e.cancel(),
            )),
        ),
        EngineHas::Installed { version } => (
            i.ta("set-browser-engine-there", &[("version", version.into())]),
            Some(act(
                "set-browser-engine-remove",
                i.t("set-browser-engine-remove"),
                |e, _| e.remove(),
            )),
        ),
        EngineHas::Failed {
            why,
            download,
            disk,
        } => (
            format!(
                "{} {}",
                i.ta("set-browser-engine-failed", &[("why", why.into())]),
                sizes("set-browser-engine-absent", download, disk)
            ),
            Some(get("set-browser-engine-again")),
        ),
    })
}

/// The engine of the agents' browser (ADR 0194). It is of this computer, so it is not one of the Host's preferences.
fn browser(s: &State, k: &Kit) -> Option<El> {
    let engine = s.browser.engine.as_ref().filter(|_| s.model.local)?;
    let i = &s.i18n;
    let on = engine.on();
    let has = engine.has();
    let title = i.t("set-browser-engine");
    let look = Switch::new(on)
        .label(title.clone())
        .hide_label()
        .disabled(matches!(
            has,
            EngineHas::Unsupported | EngineHas::NoPrograms
        ))
        .on_toggle(move |s: &mut State| {
            if let Some(engine) = &s.browser.engine {
                engine.set_on(!on);
            }
        });
    let used = line(
        k,
        title,
        Some(i.t("set-browser-engine-hint")),
        Some(switch(k, "set-browser-engine", look)),
    );
    let (said, does) = engine_files(s, k)?;
    let download = line(k, i.t("set-browser-engine-files"), Some(said), does);
    let name = "set-grp-browser";
    Some(group(k, name, i.t(name), None, vec![used, download]))
}
