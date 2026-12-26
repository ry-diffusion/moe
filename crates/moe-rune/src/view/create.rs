//! "What do you want to create?" (`moe-ui`: `create.rs`), in the place of the conversation.

use moe_kit::button::{button, small};
use moe_kit::create as look;
use moe_kit::feedback::{loader, skeleton};
use moe_kit::motion::still;
use moe_kit::settings::{group, line};
use moe_kit::{IDEA_LINES, bar_h};
use moe_proto::{ProjectPlan, ProjectStep};
use rune::{El, ScrollSpec, Tx, col};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use super::conversation::{bar_of, framed};
use super::{failure, waiting};
use crate::app::State;
use crate::create;
use crate::load::{Load, LoadError};
use crate::model::{Event, Patience, Read};

/// Each example: its words and its key.
const EXAMPLES: [&str; 3] = [
    "create-example-roblox",
    "create-example-site",
    "create-example-app",
];

fn quiet(k: &Kit, key: &str, words: String, run: fn(&mut State, &mut Tx)) -> El {
    let b = Button::new(words).variant(ButtonVariant::GhostMuted);
    button(k, key, b.on_press(run))
}

fn offline(s: &State, k: &Kit) -> Option<El> {
    let said = || look::said(k, s.i18n.t("create-offline"));
    s.model.cut_off().then(said)
}

pub(super) fn screen(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let said = vec![
        rune::text(s.i18n.t("create-menu"))
            .font(k.ty.ui)
            .color(k.c.text_base)
            .truncate(),
    ];
    let bar = bar_of(s, k, layer, said, Vec::new());
    let c = &s.model.create;
    // Each stage is a column of its own, so no part of one is taken for a part of another.
    let (stage, parts) = if c.done.is_some() {
        ("stage-setup", setup(s, k))
    } else if create::making(s) {
        let working = loader(k, &s.i18n.t("create-working")).key("create-working");
        ("stage-making", vec![working])
    } else if create::planning(s) {
        ("stage-plan", plan(s, k))
    } else {
        ("stage-idea", idea(s, k))
    };
    let title = if c.done.is_some() {
        "setup-title"
    } else {
        "create-title"
    };
    let page = col()
        .key("create-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(bar_h(k))
        .scroll_margin(bar_h(k))
        .scroll(ScrollSpec::default())
        .child(look::page(k, s.i18n.t(title), parts).key(stage));
    framed(s, k, "create-page", bar, page)
}

/// The way to change where the project goes.
fn folder(s: &State, k: &Kit) -> El {
    small(k, "idea-folder", s.i18n.t("create-change"), |b| {
        b.on_press(create::change_folder)
    })
}

fn idea(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let area = TextArea::new(&s.create.idea)
        .label(i.t("create-title"))
        .placeholder(i.t("create-placeholder"))
        .auto_grow(3, IDEA_LINES)
        .width(None)
        .plain()
        .autofocus()
        .on_edit(|s: &mut State| &mut s.create.idea)
        .on_submit(create::see_plan);
    let examples = EXAMPLES.iter().enumerate().map(|(at, key)| {
        let words = format!("{}…", i.t(key));
        small(k, &format!("idea-example-{at}"), words, |b| {
            b.on_press(move |s: &mut State, tx: &mut Tx| create::example(s, tx, key))
        })
    });
    let empty = s.create.idea.text.trim().is_empty();
    let go = Button::new(i.t("create-see-plan"))
        .variant(ButtonVariant::Submit)
        .disabled(empty)
        .on_press(create::see_plan);
    let own = small(k, "idea-own-folder", i.t("create-advanced"), |b| {
        b.on_press(|s: &mut State, tx: &mut Tx| {
            if let Some(add) = crate::actions::find("project-add") {
                add.press(s, tx);
            }
        })
    });
    let area = area.build(k).key("idea").w_full();
    let foot = vec![folder(s, k), button(k, "idea-plan", go)];
    let mut parts = vec![look::said(k, i.t("create-sub")), look::boxed(k, area, foot)];
    let parent = s.model.create.parent.as_deref();
    parts.extend(parent.map(|p| look::said(k, format!("{}: {p}", i.t("create-where")))));
    parts.push(look::said(k, i.t("create-examples")));
    parts.push(look::line(examples.collect()));
    parts.push(look::line(vec![own]));
    parts.extend(offline(s, k));
    parts
}

fn planned(s: &State, k: &Kit, plan: &ProjectPlan) -> Vec<El> {
    let i = &s.i18n;
    let steps = plan.steps.iter().enumerate();
    let mut lines: Vec<El> = steps
        .map(|(at, step)| look::numbered(k, at + 1, step.clone()))
        .collect();
    let at = format!("{}/{}", plan.parent, plan.name);
    lines.push(line(k, i.t("create-where"), Some(at), Some(folder(s, k))));
    let (title, hint) = (i.t("create-plan-title"), i.t("create-plan-sub"));
    let mut parts = vec![
        look::said(k, s.model.create.of.clone()).color(k.c.text_base),
        group(k, "idea-steps", title, Some(hint), lines),
    ];
    let go = Button::new(i.t("create-go"))
        .variant(ButtonVariant::Submit)
        .disabled(s.model.cut_off())
        .on_press(create::confirm);
    let edit = quiet(k, "idea-edit", i.t("create-edit"), |s, tx| {
        s.send(tx.clock(), Event::EditIdea);
    });
    // A newer plan was refused: this one is of before.
    if let Some(error) = s.model.create.plan.load.error()
        && *error != LoadError::Offline
    {
        let read = Read::Plan(s.model.create.of.clone(), s.model.create.parent.clone());
        let failed = failure(s, k, "plan-failed", "create-plan-failed", error, read);
        parts.push(failed);
    }
    parts.push(look::line(vec![button(k, "idea-go", go), edit]));
    parts.extend(offline(s, k));
    parts
}

fn plan(s: &State, k: &Kit) -> Vec<El> {
    let fetch = &s.model.create.plan;
    if let Some(plan) = fetch.shown() {
        return planned(s, k, plan);
    }
    let read = Read::Plan(s.model.create.of.clone(), s.model.create.parent.clone());
    let edit = quiet(k, "idea-edit", s.i18n.t("create-edit"), |s, tx| {
        s.send(tx.clock(), Event::EditIdea);
    });
    let said = look::said(k, s.i18n.t("create-planning")).key("create-planning");
    let mut parts = match (&fetch.load, fetch.patience) {
        (
            Load::Failed {
                error: LoadError::Offline,
                ..
            },
            _,
        ) => vec![said, skeleton(&still(k), 4).key("plan-skeleton")],
        (Load::Failed { error, .. }, _) => vec![failure(
            s,
            k,
            "plan-failed",
            "create-plan-failed",
            error,
            read,
        )],
        (_, Patience::Slow) => vec![waiting(s, k, "plan-waiting", "create-planning", read)],
        (_, Patience::Waiting) => vec![said, skeleton(k, 4).key("plan-skeleton").busy(true)],
        _ => vec![said],
    };
    parts.push(look::line(vec![edit]));
    parts.extend(offline(s, k));
    parts
}

fn step(s: &State, k: &Kit, at: usize, step: &ProjectStep) -> El {
    let i = &s.i18n;
    let done = !s.model.create.left(step);
    let mut parts = Vec::new();
    if !done {
        parts.push(look::said(k, step.body.clone()));
        let mut buttons = Vec::new();
        if let Some(page) = step.page.clone() {
            let words = i.t(&format!("setup-{}-button", step.step));
            buttons.push(button(
                k,
                &format!("setup-page-{at}"),
                Button::new(words).on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Err(error) = tx.open_url(&page) {
                        tracing::warn!(%error, "the page did not open");
                        s.send(
                            tx.clock(),
                            Event::Failed(crate::writes::OPEN_FILE, error.to_string()),
                        );
                    }
                }),
            ));
        }
        if let Some(command) = step.command.clone() {
            let run = s.model.create.run.as_ref().filter(|r| r.step == step.step);
            if run.is_some_and(|r| r.tab.is_some()) {
                parts.push(look::said(k, i.t("setup-serve-running")));
                let stop = Button::new(i.t("setup-serve-stop")).on_press(create::stop);
                buttons.push(button(k, &format!("setup-stop-{at}"), stop));
            } else {
                let words = i.t(&format!("setup-{}-button", step.step));
                let off = s.model.cut_off() || create::starting(s);
                let (name, command) = (step.step.clone(), command.clone());
                let go = Button::new(words).disabled(off);
                let go = go.on_press(move |s: &mut State, tx: &mut Tx| {
                    create::run(s, tx, &name, command.clone())
                });
                buttons.push(button(k, &format!("setup-run-{at}"), go));
            }
            let copied = s.create.copied.as_ref() == Some(&step.step);
            let words = i.t(if copied {
                "setup-copied"
            } else {
                "setup-serve-copy"
            });
            let (name, command) = (step.step.clone(), command);
            buttons.push(button(
                k,
                &format!("setup-copy-{at}"),
                Button::new(words).on_press(move |s: &mut State, tx: &mut Tx| {
                    create::copy(s, tx, &name, command.clone())
                }),
            ));
        }
        // What Moe cannot see is for the person to say.
        if step.state == "ask" || step.step == "connect" {
            let name = step.step.clone();
            let ok = Button::new(i.t("setup-i-did-it")).on_press(move |s: &mut State| {
                s.model.create.confirmed.insert(name.clone());
            });
            buttons.push(button(k, &format!("setup-ok-{at}"), ok));
        } else {
            parts.push(look::said(k, i.t("setup-waiting")));
        }
        parts.push(look::line(buttons));
    }
    let title = if done {
        i.t(&format!("setup-{}-done", step.step))
    } else {
        step.title.clone()
    };
    look::step(k, format!("setup-step-{at}"), (at + 1, title), done, parts)
}

/// What is left to the person, after the project was made.
fn setup(s: &State, k: &Kit) -> Vec<El> {
    let c = &s.model.create;
    let Some(done) = &c.done else {
        return Vec::new();
    };
    let name = crate::project::name(s, &done.project);
    let made = s.i18n.ta("create-made", &[("name", name.into())]);
    let mut parts = vec![look::said(k, made)];
    let read = Read::Setup(done.project.clone());
    match (&c.setup.load, c.setup.patience) {
        (Load::Loading { .. }, Patience::Waiting) => {
            parts.push(skeleton(k, 3).key("setup-skeleton").busy(true));
        }
        (Load::Loading { .. }, Patience::Slow) => {
            parts.push(waiting(s, k, "setup-waiting", "setup-waiting", read));
        }
        (
            Load::Failed {
                error: LoadError::Offline,
                shown: None,
            },
            _,
        ) => parts.push(skeleton(&still(k), 3).key("setup-skeleton")),
        (Load::Failed { error, .. }, _) if *error != LoadError::Offline => {
            parts.push(failure(s, k, "setup-failed", "setup-failed", error, read));
        }
        _ => {}
    }
    if let Some(setup) = c.setup.shown() {
        let steps = setup.steps.iter().enumerate();
        parts.extend(steps.map(|(at, one)| step(s, k, at, one)));
        let all = !setup.steps.is_empty() && !setup.steps.iter().any(|one| c.left(one));
        if all {
            parts.push(look::said(k, s.i18n.t("setup-all-done")).color(k.c.success.fg));
        }
    }
    parts.extend(offline(s, k));
    let project = done.project.clone();
    let board =
        Button::new(s.i18n.t("plain-details")).on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Board(project.clone()));
        });
    parts.push(look::line(vec![button(k, "setup-board", board)]));
    parts
}
