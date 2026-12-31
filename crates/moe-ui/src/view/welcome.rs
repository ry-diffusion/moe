//! How to begin, in the place of the start while nobody used this Moe.

use moe_kit::button::{button, quiet, small};
use moe_kit::controls::Tone;
use moe_kit::create as look;
use moe_kit::feedback::loading;
use moe_kit::settings::command;
use moe_kit::{Width, above, bar_h, width};
use moe_proto::EngineAccounts;
use rune::{El, ScrollSpec, Tx, col, row};
use rune_kit::{Button, ButtonVariant, Kit};

use super::conversation::{bar_of, framed};
use super::failure;
use super::home::way;
use crate::app::State;
use crate::model::Read;
use crate::settings::Ask;
use crate::welcome::{self, works};

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let i = &s.i18n;
    let phone = width(k) == Width::Compact;
    let bar = (!phone).then(|| bar_of(s, k, layer, Vec::new(), Vec::new()));
    let ready = welcome::picked(s).is_some_and(works);
    let has = s.model.grouped().is_some_and(|p| !p.projects.is_empty());
    let engine = (1, i.t("welcome-engine"));
    let engine = look::step(k, "welcome-engine".into(), engine, ready, engines(s, k));
    let ways = [("project-add", !has), ("create-app", false)];
    let ways: Vec<El> = ways
        .into_iter()
        .filter_map(|(id, main)| way(s, k, id, main && ready))
        .collect();
    let far = ways
        .is_empty()
        .then(|| look::said(k, i.t("welcome-project-far")));
    let project = vec![look::said(k, i.t("home-first-why")), look::line(ways)];
    let project = project.into_iter().chain(far).collect();
    let project = look::step(
        k,
        "welcome-project".into(),
        (2, i.t("welcome-project")),
        has,
        project,
    );
    let account = way(s, k, "account-join", false).map(|join| {
        let parts = vec![
            look::said(k, i.t("welcome-phone-why")),
            look::line(vec![join]),
        ];
        look::step(
            k,
            "welcome-phone".into(),
            (3, i.t("welcome-phone")),
            false,
            parts,
        )
    });
    let on = Button::new(i.t(if ready {
        "welcome-start"
    } else {
        "welcome-later"
    }))
    .on_press(welcome::done);
    let on = if ready {
        button(k, "welcome-done", on.variant(ButtonVariant::Submit))
    } else {
        quiet(k, "welcome-done", on)
    };
    let parts = [look::said(k, i.t("welcome-about")), engine, project];
    let parts = parts.into_iter().chain(account).chain([row().child(on)]);
    let page = look::page(k, i.t("welcome-title"), parts.collect());
    let page = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(if phone { above(k) } else { bar_h(k) })
        .scroll(ScrollSpec::default())
        .child(page);
    framed(
        s,
        k,
        "welcome",
        bar.unwrap_or_else(col),
        page.key("welcome-body"),
    )
}

/// Each engine with how it is on that computer, and what is left to do for the one that is picked.
fn engines(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let mut parts = vec![look::said(k, i.t("welcome-engine-why"))];
    let asked = &s.model.set.accounts.load;
    if let Some(all) = asked.shown() {
        let picked = welcome::picked(s).map(|e| e.agent.as_str());
        parts.extend(
            all.engines
                .iter()
                .map(|e| engine(s, k, e, picked == Some(&e.agent))),
        );
        parts.extend(
            welcome::picked(s)
                .filter(|e| !works(e))
                .into_iter()
                .flat_map(|e| missing(s, k, e)),
        );
    } else if let Some(why) = asked.error() {
        let read = Read::Settings(Ask::Accounts);
        parts.push(failure(
            s,
            k,
            "welcome-failed",
            "welcome-engines-failed",
            why,
            read,
        ));
    } else {
        parts.push(loading(k).key("welcome-loading"));
    }
    parts
}

fn engine(s: &State, k: &Kit, e: &EngineAccounts, on: bool) -> El {
    let i = &s.i18n;
    let (said, tone) = match (&e.path, &e.signed_in) {
        (Some(_), Some(_)) => ("welcome-ready", Tone::Success),
        (Some(_), None) => ("welcome-no-account", Tone::Warning),
        (None, _) => ("welcome-missing", Tone::Neutral),
    };
    let agent = e.agent.clone();
    look::choice(
        k,
        &format!("welcome-with-{agent}"),
        e.name.clone(),
        e.signed_in.clone(),
        (i.t(said), tone),
        on,
    )
    .on_press(move |s: &mut State| s.welcome.engine = Some(agent.clone()))
}

/// What to run on that computer for this engine to work.
fn missing(s: &State, k: &Kit, e: &EngineAccounts) -> Vec<El> {
    let i = &s.i18n;
    let (why, run) = match (&e.install, &e.sign_in) {
        (Some(run), _) => ("welcome-install", run.clone()),
        (None, Some(run)) => ("welcome-sign-in", run.clone()),
        // A Host from before the commands.
        (None, None) => return vec![look::said(k, i.t("set-cli-install"))],
    };
    let copied = s.welcome.copied.as_ref() == Some(&run);
    let words = i.t(if copied {
        "welcome-copied"
    } else {
        "welcome-copy"
    });
    let copy = run.clone();
    let copy = small(k, "welcome-copy", words, |b| {
        b.on_press(move |s: &mut State, tx: &mut Tx| welcome::copy(s, tx, copy.clone()))
    });
    vec![
        look::said(k, i.ta(why, &[("name", e.name.as_str().into())])),
        look::line(vec![command(k, run), copy]),
        look::said(k, i.t("welcome-watching")),
    ]
}
