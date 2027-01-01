//! What a test or an agent tried and kept, by itself (card MOE-1402). It says first whether it passed, where it broke and why; the rest is a list to
//! walk with the arrows.

use moe_core::say;
use moe_kit::beside as look;
use moe_kit::board::chip;
use moe_kit::button::{quiet_icon, small};
use moe_kit::controls::Tone;
use moe_kit::nav::tight;
use moe_kit::result::{self as page, Step};
use moe_kit::{ISSUE_SIDE, SP_2, SP_4, STAGE_H, Width, icons, width};
use moe_proto::{SavedStep, SavedView};
use rune::{El, KeyEvent, ScrollSpec, Tx, col, row};
use rune_kit::{ButtonVariant, IconButton, Kit};

use crate::app::State;
use crate::inside::Doubt;
use crate::model::Event;
use crate::tabs;
use crate::talk::Picture;
use crate::views as act;

pub(super) fn saved(s: &State, k: &Kit, view: &SavedView) -> El {
    let i = &s.i18n;
    let load = s.model.saved_steps(view.id);
    let steps = load.and_then(|l| l.shown()).map(Vec::as_slice);
    let lost = load.is_some_and(|l| l.error().is_some());
    let head = verdict(s, k, view, steps);
    let side = width(k) != Width::Compact && !tight(k);
    let inside = match steps {
        Some(steps) if !steps.is_empty() => {
            let at = act::step(s, steps);
            let stage = stage(s, k, view, steps, at);
            let all = steps
                .iter()
                .enumerate()
                .map(|(n, step)| line(s, k, n, step, n == at));
            let all = col()
                .key(tabs::part(s, "result-steps"))
                .role("listbox")
                .label(i.t("result-steps"))
                .children(all);
            if side {
                let all = all.w(ISSUE_SIDE).h_full().min_h(0.0);
                let all = all.scroll(ScrollSpec::default()).pb(SP_4);
                let stage = look::scrolls("result-stage-page", stage.pb(SP_4));
                let both = row().w_full().grow(1.0).min_h(0.0).gap(SP_4);
                return col()
                    .key("view-saved-page")
                    .w_full()
                    .h_full()
                    .min_h(0.0)
                    .px(SP_4)
                    .gap(SP_4)
                    .child(head)
                    .child(both.child(all).child(stage.grow(1.0).shrink().min_w(0.0)));
            }
            vec![stage, all.w_full()]
        }
        _ if lost => vec![look::hint(k, i.t("view-lost"))],
        _ => vec![look::waits(k, i.t("view-reading"))],
    };
    let inside = col()
        .w_full()
        .padding(SP_4)
        .pt(SP_2)
        .gap(SP_4)
        .child(head)
        .children(inside);
    look::scrolls("view-saved-page", inside)
}

/// Whether it passed and, when it did not, at which step. It is said from what the list knows until the steps are here.
fn verdict(s: &State, k: &Kit, view: &SavedView, steps: Option<&[SavedStep]>) -> El {
    let i = &s.i18n;
    let all = view.steps as usize;
    let checks = steps.map(|all| all.iter().filter(|s| s.ok.is_some()).count());
    let first = steps.and_then(|all| all.iter().position(|s| s.ok == Some(false)));
    let more = view.failed.saturating_sub(1);
    let (ok, said) = if view.failed > 0 {
        let said = match first {
            Some(n) if more == 0 => i.ta(
                "result-failed-at",
                &[("n", (n + 1).into()), ("all", all.into())],
            ),
            Some(n) => i.ta(
                "result-failed-more",
                &[("n", (n + 1).into()), ("more", more.into())],
            ),
            None => i.t("view-step-failed"),
        };
        (Some(false), said)
    } else if checks == Some(0) {
        (None, i.t("result-no-checks"))
    } else {
        (Some(true), i.t("view-step-passed"))
    };
    let who = if view.ran {
        i.t("view-ran")
    } else {
        i.ta("view-reported", &[("who", view.by.as_str().into())])
    };
    // How many they are is in what is said of one that failed.
    let steps = (ok != Some(false)).then(|| i.ta("view-steps", &[("n", all.into())]));
    let checked = checks.filter(|n| *n > 0);
    let checked = checked.map(|n| i.ta("result-checks", &[("n", n.into())]));
    let commit = Some(view.commit.clone()).filter(|c| !c.is_empty());
    let when = say::sent_now(i, view.at);
    let by = [Some(who), steps, checked, commit, when];
    let by = by.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    page::verdict(k, ok, said, by, ends(s, k, view))
}

/// The way to the conversation, which is where it goes on, and what is less asked for after it.
fn ends(s: &State, k: &Kit, view: &SavedView) -> Vec<El> {
    let i = &s.i18n;
    let of = view.session_id.clone();
    let talk = small(k, "view-talk", i.t("view-open-talk"), |b| {
        b.variant(ButtonVariant::Outline)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.send(tx.clock(), Event::Open(of.clone()));
            })
    });
    // A run with no conversation has none to open.
    let talk = (s.model.session(&view.session_id).is_some()).then_some(talk);
    let all = IconButton::new(&icons::COLUMNS)
        .label(i.t("results-all"))
        .on_press(|s: &mut State| s.views.saved = None);
    let all = quiet_icon(k, "view-list", all).help(i.t("results-all"));
    let gone = s.model.focused().map(|of| Doubt::Forget {
        project: of.into(),
        id: view.id,
        title: view.title.clone(),
    });
    let gone = gone.map(|doubt| {
        let name = i.t("view-remove");
        let gone = IconButton::new(&icons::TRASH)
            .label(name.clone())
            .on_press(move |s: &mut State| crate::inside::ask(s, doubt.clone()));
        quiet_icon(k, "view-remove", gone).help(name)
    });
    talk.into_iter().chain([all]).chain(gone).collect()
}

/// The word for how a step went.
fn went(s: &State, ok: bool) -> String {
    s.i18n.t(if ok {
        "view-step-passed"
    } else {
        "view-step-failed"
    })
}

/// How long it took, when it is long enough to say.
fn took(ms: Option<u32>) -> Option<String> {
    let ms = ms.filter(|ms| *ms >= 100)?;
    Some(if ms < 60_000 {
        format!("{}.{}s", ms / 1000, ms % 1000 / 100)
    } else {
        say::secs_text(u64::from(ms / 1000))
    })
}

fn line(s: &State, k: &Kit, n: usize, step: &SavedStep, on: bool) -> El {
    let line = page::step(
        k,
        Step {
            n: n + 1,
            label: step.label.clone(),
            ok: step.ok.map(|ok| (ok, went(s, ok))),
            took: took(step.ms),
            on,
        },
    );
    line.on_press(move |s: &mut State, tx: &mut Tx| act::go_to_step(s, tx, n))
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| act::walk_steps(s, tx, ev))
}

/// The step that is looked at.
fn stage(s: &State, k: &Kit, view: &SavedView, steps: &[SavedStep], at: usize) -> El {
    let i = &s.i18n;
    let step = &steps[at];
    let picture = step.picture.clone().map(Picture::Content);
    let picture = match &picture {
        Some(of) => super::talk::opens_in(
            s,
            k,
            "view-step".into(),
            of,
            &format!("{}. {}", at + 1, step.label),
            None,
            STAGE_H,
        ),
        None => page::blank(k, i.t("result-no-picture")),
    };
    let way = |key: &str, icon, name: &str, to: Option<usize>| {
        let name = i.t(name);
        let b = IconButton::new(icon)
            .label(name.clone())
            .disabled(to.is_none())
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if let Some(to) = to {
                    act::go_to_step(s, tx, to);
                }
            });
        quiet_icon(k, key, b).help(name)
    };
    let before = way(
        "step-before",
        &icons::CARET_LEFT,
        "result-before",
        at.checked_sub(1),
    );
    let after = Some(at + 1).filter(|n| *n < steps.len());
    let after = way("step-after", &icons::CARET_RIGHT, "result-after", after);
    let which = i.ta(
        "result-step",
        &[("n", (at + 1).into()), ("all", steps.len().into())],
    );
    let how = step.ok.map(|ok| {
        let (mark, tone) = if ok {
            (&icons::CHECK, Tone::Success)
        } else {
            (&icons::X, Tone::Danger)
        };
        chip(k, Some(mark), went(s, ok), tone)
    });
    // On a phone the list has it, and here it would take a line.
    let took = took(step.ms).filter(|_| width(k) != Width::Compact);
    let took = took.map(|t| chip(k, None, t, Tone::Neutral));
    let turn = page::turn(
        k,
        before,
        which,
        after,
        how.into_iter().chain(took).collect(),
    );
    let mut words = vec![page::done(k, step.label.clone())];
    if step.ok == Some(false) {
        // One that was kept before the reason was says so, instead of nothing.
        let known = !step.why.is_empty();
        let why = if known {
            step.why.clone()
        } else {
            i.t(if view.ran {
                "result-why-old"
            } else {
                "result-why-none"
            })
        };
        let at = Some(step.at.clone()).filter(|at| !at.is_empty());
        let all = [Some(step.label.clone()), at.clone(), Some(why.clone())];
        let all = all.into_iter().flatten().collect::<Vec<_>>().join("\n");
        let copy = super::talk::copy_words(i, k, "result-copy", "result-copy", all.into());
        let copy = if known { copy } else { row() };
        words.push(page::why(k, i.t("result-why"), why, at, copy));
    }
    page::stage(picture, turn, words)
}
