//! What is neither words nor a step: the plan, what went wrong, what Moe says to the agent, breaks and delivered files.

use moe_core::ViewStep;
use moe_core::moe_cards::moved_cards;
use moe_core::tasks::card::{StateIcon, note_line};
use moe_core::tasks::record::notes;
use moe_core::{
    Decision, FileRef, Next, Permission, Step, StepStatus, one_line, ph, present, say,
    text as words_of,
};
use moe_kit::button::small;
use moe_kit::controls::Tone;
use moe_kit::talk::{self as look, Going, Word};
use moe_kit::{LINE, PICTURE_H, RULE, SP_1, SP_2, board, icons};
use moe_proto::{Command, Item, SavedStep, SavedView};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{ButtonVariant, Kit};

use super::words::{Sent, copy, file_of, markdown, opens_in, pictures, sent};
use super::{Talk, acts, artifact, going_of, plain, steps, thought, turn};
use crate::app::State;
use crate::model::Event;
use crate::talk::{Mark, Picture};

pub(super) fn item(t: Talk<'_>, at: usize, item: &Item) -> El {
    let (k, i) = (t.k, t.i());
    match item {
        Item::User {
            text,
            system: Some(kind),
            ..
        } => told(t, at, kind, text),
        Item::User {
            text,
            images,
            files,
            at: when,
            system: None,
        } => sent(
            t,
            at,
            Sent {
                text,
                images,
                files,
                at: *when,
            },
        ),
        Item::BotReply { name, text, .. } => {
            let words = markdown(t, k, format!("answer-{at}"), text, false);
            col().w_full().gap(SP_1).child(plain(k, name)).child(words)
        }
        Item::Thought { text, ms, .. } => thought(t, at, item, text, *ms),
        Item::Plan(steps) => plan(t, at, steps),
        Item::Permission(p) => permission(t, p),
        Item::Orchestrator { decision, sent } => decided(t, at, decision, *sent),
        Item::Artifact { id, version } => artifact::card(t, at, id, *version),
        Item::Files { caption, files } => delivered(t, at, caption, files),
        Item::View {
            title,
            by,
            at: when,
            steps,
        } => recorded(t, at, title, by, *when, steps),
        Item::Error { text } => trouble(t, at, text),
        Item::Compact {
            done: false,
            idle,
            leaving,
            ..
        } => {
            let said = say::compacting(i, *idle, leaving.as_deref());
            row()
                .role("status")
                .gap(SP_2)
                .items_center()
                .child(look::thinking_mark(k))
                .child(look::shimmer(k, said, k.ty.ui, k.c.text_faint))
        }
        Item::Compact {
            from,
            to,
            idle,
            leaving,
            ..
        } => {
            let said = match leaving {
                Some(to) => i.ta("compacted-leaving", &[("to", to.clone().into())]),
                None => say::compacted(i, *from, *to, *idle),
            };
            look::divider(k, None, said, false)
        }
        Item::Migrated { from, to, .. } => {
            let args = [("from", from.clone().into()), ("to", to.clone().into())];
            let said = i.ta("migrated-divider", &args);
            look::divider(k, Some(&icons::ARROWS_LEFT_RIGHT), said, false)
        }
        Item::Chapter { title } => look::divider(k, None, title.clone(), true),
        // These have rows of their own kind, or none.
        Item::Tool(_) | Item::Agent { .. } | Item::TurnEnd { .. } => {
            debug_assert!(false, "{item:?} is not drawn here");
            el()
        }
        Item::Unknown => el(),
    }
}

/// What Moe told the agent: the end of a run and a card that moved have lines of their own; the rest is one line that opens.
fn told(t: Talk<'_>, at: usize, kind: &str, said: &str) -> El {
    let (k, i, mark) = (t.k, t.i(), Mark::Item(at));
    let is_note = kind == "note";
    if is_note && let Some(notes) = notes(said) {
        let lines = notes.iter().map(|n| {
            let (icon, words) = note_line(i, n);
            // One that started is told once, and does not go on turning.
            let going = match icon {
                StateIcon::Clock => Going::Queued,
                _ => going_of(n.state),
            };
            look::remark(k, Some(look::run_mark(k, going)), words, k.c.text_faint)
        });
        return col().w_full().gap(SP_1).children(lines);
    }
    let code = |n| steps::card_code(t, n);
    if is_note && let Some(cards) = moved_cards(said, &code) {
        let open = t.is_open(mark, None);
        let cards = cards.into_iter().enumerate();
        let cards = cards.map(|(n, c)| steps::moe_card(t, format!("{at}-{n}"), mark, open, c));
        return col().w_full().gap(SP_2).children(cards);
    }
    let first = |said: &str| said.lines().next().unwrap_or_default().to_string();
    let (icon, label) = match kind {
        "orchestrator" => (&icons::TREE_STRUCTURE, i.t("sys-orchestrator")),
        "worker" => (&icons::TREE_STRUCTURE, i.t("sys-worker")),
        "note" => (&icons::LIGHTNING, first(said.trim_start_matches("[moe] "))),
        _ => match kind.strip_prefix("plugin:") {
            Some(plugin) => {
                let line = said.lines().find(|l| !l.trim().is_empty());
                let line = line.unwrap_or_default().trim_start_matches(['>', ' ']);
                (&icons::CHAT_CIRCLE, format!("{plugin} · {line}"))
            }
            None => (&icons::TREE_STRUCTURE, first(said)),
        },
    };
    let folds = !is_note || said.lines().count() > 1;
    let open = folds && t.is_open(mark, None);
    let icon = look::small_icon(k, icon);
    let line = look::line(
        k,
        format!("told-{at}"),
        folds.then_some(open),
        Some(icon),
        [Word::Long(label)],
        None,
    );
    let line = if folds {
        line.on_press(turn(mark))
    } else {
        line
    };
    let body = open.then(|| {
        let quiet = look::quieter(k);
        let words = markdown(t, &quiet, format!("told-md-{at}"), said, false);
        look::under(k, RULE, words)
    });
    col().w_full().child(line).children(body)
}

/// Only the newest plan is being worked on.
fn is_newest(t: Talk<'_>, at: usize) -> bool {
    let mut after = t.c.window().range(at + 1..t.c.end());
    !after.any(|item| matches!(item, Item::Plan(_)))
}

fn plan(t: Talk<'_>, at: usize, steps: &[Step]) -> El {
    let (k, i, mark) = (t.k, t.i(), Mark::Item(at));
    let done = steps
        .iter()
        .filter(|s| s.status == StepStatus::Done)
        .count();
    let now = say::plan_current(steps).and_then(|n| steps.get(n));
    let now = now.map(|s| s.content.clone()).filter(|s| !s.is_empty());
    let count = i.ta(
        "steps",
        &[("done", done.into()), ("total", steps.len().into())],
    );
    let open = t.is_open(mark, None);
    let line = look::pilled(k, |k| {
        look::plan_line(
            k,
            format!("plan-{at}"),
            open,
            now.unwrap_or_else(|| i.t("plan")),
            count,
            (done, steps.len()),
            t.s.model.running() && done < steps.len() && is_newest(t, at),
        )
        .on_press(turn(mark))
    });
    let list = open.then(|| {
        let steps = steps.iter().map(|s| {
            let is = match s.status {
                StepStatus::Done => Going::Done,
                StepStatus::Running => Going::Running,
                StepStatus::Pending => Going::Pending,
            };
            look::plan_step(k, is, s.content.clone())
        });
        look::plan_under(k, LINE, col().w_full().gap(SP_1).children(steps))
    });
    col().w_full().child(line).children(list)
}

/// Where the agent asked something. It is answered in the composer; here stays that it waits, or what was answered.
fn permission(t: Talk<'_>, p: &Permission) -> El {
    let (k, i) = (t.k, t.i());
    let quiet = k.c.text_faint;
    match (&p.answer, p.questions.is_empty()) {
        (None, true) => el(),
        (None, false) => row()
            .gap(SP_2)
            .items_center()
            .child(text(i.t("ask-waiting")).font(k.ty.ui).color(quiet))
            .child(look::small_icon(k, &icons::CARET_RIGHT)),
        (Some(answer), false) => {
            let icon = look::small_icon(k, &icons::CHAT_CIRCLE);
            let line = look::remark(k, Some(icon), answer.clone(), quiet);
            // What the council said when it was the one to answer.
            let note = p.council.as_ref().map(|n| {
                let note = text(n.clone()).font(k.ty.small).color(quiet);
                note.wrap().w_full()
            });
            col().w_full().gap(SP_1).child(line).children(note)
        }
        (Some(answer), true) => {
            let title = words_of::display_command(&p.title).replace(&t.folder(), "");
            let icon = look::small_icon(k, &icons::SHIELD);
            let said = format!("{answer} · {}", one_line(&title));
            look::remark(k, Some(icon), said, quiet)
        }
    }
}

/// What the orchestrator decided. What it did not tell the agent yet can be sent from here.
fn decided(t: Talk<'_>, at: usize, decision: &Decision, sent: bool) -> El {
    let (k, i) = (t.k, t.i());
    let ink = match decision {
        Decision::Done => return el(),
        Decision::Continue(Next::FixNow { .. }) => k.c.danger.fg,
        Decision::Continue(Next::Verify) => k.c.warning.fg,
        Decision::Continue(_) => k.c.text_accent,
        Decision::Stop { .. } => k.c.text_faint,
    };
    let send = (matches!(decision, Decision::Continue(_)) && !sent).then(|| {
        let session_id = t.key.to_string();
        small(k, &format!("orch-send-{at}"), i.t("orch-send"), |b| {
            b.variant(ButtonVariant::Submit)
                .disabled(t.s.model.sending(at))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    let command = Command::SendSuggestion {
                        session_id: session_id.clone(),
                        index: at,
                    };
                    s.send(tx.clock(), Event::Write(command));
                })
        })
    });
    let said = say::decision_text(i, decision);
    look::suggestion(k, &icons::TREE_STRUCTURE, said, ink, send)
}

pub(super) fn trouble(t: Talk<'_>, at: usize, said: &str) -> El {
    let (k, i) = (t.k, t.i());
    let what = say::Trouble::of(said);
    let icon = if what == say::Trouble::Limit {
        ph!("clock")
    } else {
        ph!("warning-circle")
    };
    let (main, notes) = say::error_parts(said);
    look::trouble(
        k,
        icons::at(icon),
        what.passes(),
        i.t(what.key()),
        main.to_string(),
        notes.into_iter().map(String::from).collect(),
        row().gap(SP_1).children(acts::retry(t, at)).child(copy(
            t,
            &format!("copy-{at}"),
            "u-copy",
            said.trim().into(),
        )),
    )
}

/// A View in the conversation it was saved in.
fn recorded(t: Talk<'_>, at: usize, title: &str, by: &str, when: u64, steps: &[ViewStep]) -> El {
    let steps = steps.iter().map(|s| {
        let picture = s.picture.as_ref().map(Picture::of);
        (s.label.as_str(), picture, s.ok)
    });
    let steps: Vec<_> = steps.collect();
    let room = |p: &Picture| t.c.size_of(p);
    let key = format!("view-{at}");
    let (head, cells) = view_parts(t.s, t.k, &key, Who::Agent(by), when, &steps, &room);
    let (chips, said) = head;
    look::view(t.k, title.to_string(), chips, said, look::strip(key, cells))
}

/// One that was saved, by itself: every step in sight.
pub(in crate::view) fn saved_view(s: &State, k: &Kit, v: &SavedView, steps: &[SavedStep]) -> El {
    let steps = steps.iter().map(|s| {
        let picture = s.picture.clone().map(Picture::Content);
        (s.label.as_str(), picture, s.ok)
    });
    let steps: Vec<_> = steps.collect();
    let who = if v.ran {
        Who::Moe(&v.commit)
    } else {
        Who::Agent(&v.by)
    };
    let (head, cells) = view_parts(s, k, "view-step", who, v.at, &steps, &|_| None);
    let (chips, said) = head;
    look::view(k, v.title.clone(), chips, said, look::wrapped(cells))
}

/// Who says what a View says: the agent that saved it, or Moe, which ran it on this commit.
#[derive(Clone, Copy)]
enum Who<'a> {
    Agent(&'a str),
    Moe(&'a str),
}

/// What was done, its picture, and whether it passed.
type StepOf<'a> = (&'a str, Option<Picture>, Option<bool>);

/// How the checks of a View went, who says so, and the steps with their pictures.
fn view_parts(
    s: &State,
    k: &Kit,
    key: &str,
    by: Who<'_>,
    when: u64,
    steps: &[StepOf<'_>],
    room: &dyn Fn(&Picture) -> Option<[u32; 2]>,
) -> ((Vec<El>, String), Vec<El>) {
    let i = &s.i18n;
    let count = |ok| steps.iter().filter(|s| s.2 == Some(ok)).count();
    let of = |key: &str, n: usize| i.ta(key, &[("n", n.into())]);
    let chip =
        |drawn, key, n: usize, tone| (n > 0).then(|| board::chip(k, Some(drawn), of(key, n), tone));
    let chips = [
        chip(&icons::CHECK, "view-passed", count(true), Tone::Success),
        chip(&icons::X, "view-failed", count(false), Tone::Danger),
    ];
    let all = Some(board::chip(
        k,
        None,
        of("view-steps", steps.len()),
        Tone::Neutral,
    ));
    let said = match by {
        Who::Agent(who) => i.ta("view-reported", &[("who", who.into())]),
        Who::Moe("") => i.t("view-ran"),
        Who::Moe(commit) => format!("{} · {commit}", i.t("view-ran")),
    };
    let said = match say::sent_now(i, when) {
        Some(date) => format!("{said} · {date}"),
        None => said,
    };
    let cells = steps.iter().enumerate().map(|(n, (words, picture, ok))| {
        let label = format!("{}. {words}", n + 1);
        let shown = picture.as_ref().map(|p| {
            let which = format!("{key}-{n}");
            opens_in(s, k, which, p, &label, room(p), PICTURE_H)
        });
        let ok = ok.map(|ok| {
            let word = if ok {
                "view-step-passed"
            } else {
                "view-step-failed"
            };
            (ok, i.t(word))
        });
        look::view_step(k, shown, label, ok)
    });
    let chips = chips.into_iter().chain([all]).flatten().collect();
    ((chips, said), cells.collect())
}

/// The files the agent gave: the pictures first, then the others as cards. A picture that did not come is a card like the rest.
fn delivered(t: Talk<'_>, at: usize, caption: &str, files: &[FileRef]) -> El {
    let k = t.k;
    let (mut shown, mut cards) = (Vec::new(), Vec::new());
    for (n, f) in files.iter().enumerate() {
        let of = Picture::file(t.key, &f.path);
        let refused =
            t.s.model
                .pictures
                .get(&of)
                .is_some_and(|p| p.error().is_some());
        let broken = t.s.images.get(&of).is_some_and(|i| i.error().is_some());
        if present::is_image(&f.name) && !refused && !broken {
            shown.push((of, f.name.clone()));
        } else {
            // One that is known to be gone has nothing to be pressed.
            let acts = if refused {
                Vec::new()
            } else {
                acts::of_file(t, &format!("{at}-{n}"), f)
            };
            cards.push(file_of(t, f, acts));
        }
    }
    let caption = (!caption.is_empty()).then(|| {
        text(caption.to_string())
            .font(k.ty.small)
            .color(k.c.text_muted)
            .wrap()
            .w_full()
    });
    let all = acts::save_all(t, at, files);
    // Under the pictures when there is nothing else, over the cards when there is.
    let (over, under) = if cards.is_empty() {
        (None, caption)
    } else {
        (caption, None)
    };
    col()
        .w_full()
        .gap(SP_2)
        .children(pictures(t, format!("pictures-{at}"), &shown))
        .children(over)
        .children(cards)
        .children(all)
        .children(under)
}
