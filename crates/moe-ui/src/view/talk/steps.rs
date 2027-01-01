//! What the agent did: a tool, several in a row, one of Moe's own tools, a run of `run_task`.

use moe_core::ansi::strip_ansi;
use moe_core::diff::Kind;
use moe_core::moe_cards::{Lookup, MoeCard, Target, card_of};
use moe_core::persona::parts;
use moe_core::say::TranscriptView;
use moe_core::steps as said;
use moe_core::tasks::card::{Body, Slots, Square, TaskCard, card_for, in_words, run_of};
use moe_core::{Diff, Img, Tool, code, one_line, say};
use moe_i18n::I18n;
use moe_kit::button::{quiet_icon, small};
use moe_kit::dialog::dialog;
use moe_kit::diff::Sort;
use moe_kit::talk::{self as look, Going, Place, Word};
use moe_kit::{OUTPUT_H, SP_1, SP_2, SP_3, SP_5, SP_6, STEPS_H, WHOLE_W, chat_look, icons};
use moe_proto::Item;
use rune::{El, Mods, Tx, col, row, text};
use rune_kit::{ButtonVariant, IconButton, Kit};

use super::words::{copy_words, named, pictures};
use super::{Talk, acts, boxes, turn};
use crate::app::{State, Surface};
use crate::model::Event;
use crate::talk::{Mark, Picture};

/// How many of the pictures of closed steps show at the end of their line.
const THUMBS: usize = 4;

pub(super) fn thumbs(t: Talk<'_>, images: &[&Img]) -> Option<El> {
    let cells = images.iter().take(THUMBS);
    let cells = cells.map(|i| look::thumb(t.k, t.s.images.get(&Picture::of(i))));
    let more = images.len().saturating_sub(THUMBS);
    (!images.is_empty()).then(|| look::thumbs(t.k, cells.collect(), more))
}

fn label(t: Talk<'_>, tool: &Tool) -> Word {
    let is = said::step_label(t.i(), tool, &t.folder());
    let live = tool.status.is_live();
    match is.verb {
        Some(verb) => {
            let verb = if live {
                Word::Live(verb)
            } else {
                Word::Quiet(verb)
            };
            Word::Step(Box::new(verb), Box::new(Word::Strong(is.what)))
        }
        None if live => Word::Live(is.what),
        None => Word::Long(is.what),
    }
}

/// The agents of Moe that these steps started, each with what it does now (MOE-1522). They are in sight whether the steps are open or not. A
/// press goes to its conversation, and the button to where it is in the code.
fn helpers(t: Talk<'_>, tools: &[(usize, &Tool)]) -> Vec<El> {
    let (k, i, all) = (t.k, t.i(), t.c.window());
    let one = |&(at, tool): &(usize, &Tool)| {
        let task = tool.title.strip_prefix("Agent: ")?;
        // Asked again, it is under the last step that did.
        let same = |i: &Item| matches!(i, Item::Tool(x) if x.of_script() && x.title == tool.title);
        if !tool.of_script() || all.range(at + 1..t.c.end()).any(same) {
            return None;
        }
        let mut here = t.s.model.listed().iter();
        let info = here.find(|s| {
            let mine = crate::tree::helper(s) && s.parent.as_deref() == Some(t.key);
            mine && parts(&s.title).1 == task
        })?;
        let place = info.place.as_ref()?;
        let works = crate::tree::running(info);
        let (is, now) = match works {
            _ if place.waiting => (Going::Queued, i.t("helper-waits")),
            true => {
                let file = place.code.as_ref().map(|c| c.path.clone());
                let now = place.doing.clone().or(file);
                (Going::Running, now.unwrap_or_else(|| i.t("worker-working")))
            }
            false if place.failed => (Going::Failed, i.t("status-failed")),
            false => (Going::Done, i.t("helper-done")),
        };
        let since = place.turn_started.filter(|_| works);
        let minutes = since.map_or(0, |at| (crate::tree::unix_now() - at) / 60);
        let now = match minutes {
            ..=0 => now,
            m => format!("{now} · {}", i.ta("worker-minutes", &[("m", m.into())])),
        };
        let (id, to) = (info.session_id.clone(), info.session_id.clone());
        let follow = works.then(|| {
            small(
                k,
                &format!("helper-follow-{id}"),
                i.t("code-follow-any"),
                |b| {
                    b.variant(ButtonVariant::GhostMuted).on_press(
                        move |s: &mut State, tx: &mut Tx| {
                            crate::code::go_with(s, tx.clock(), &to);
                        },
                    )
                },
            )
        });
        let said = [parts(&info.title).0.to_string(), task.to_string(), now];
        let line = look::helper(k, &format!("helper-{id}"), is, said);
        let line = match super::super::contract::in_short(t.s, info) {
            Some(said) => line.help(said),
            None => line,
        };
        let line = opens(line, id);
        Some(row().w_full().items_center().child(line).children(follow))
    };
    tools.iter().filter_map(one).collect()
}

/// One step in a row of its own.
pub(super) fn alone(t: Talk<'_>, at: usize, tool: &Tool) -> El {
    let apart = chat_look(t.k).apart;
    if let Some(shown) = apart.then(|| boxes::step(t, at, tool)).flatten() {
        return shown;
    }
    let line = step(t, at, tool);
    match helpers(t, &[(at, tool)]) {
        none if none.is_empty() => line,
        all => col().w_full().child(line).children(all),
    }
}

/// Several tools in a row: what they did together, or the one that runs; open, each has its line.
pub(super) fn group(t: Talk<'_>, from: usize, to: usize) -> El {
    let (k, all) = (t.k, t.c.window());
    let tools: Vec<(usize, &Tool)> = (from..to)
        .filter_map(|at| match all.get(at) {
            Some(Item::Tool(tool)) => Some((at, tool)),
            _ => None,
        })
        .collect();
    debug_assert_eq!(tools.len(), to - from, "a group has only tools");
    let only: Vec<&Tool> = tools.iter().map(|(_, t)| *t).collect();
    let mut after = all.range(to..t.c.end());
    let ended = after
        .by_ref()
        .take_while(|i| !matches!(i, Item::User { .. }))
        .find_map(|i| match i {
            Item::TurnEnd { secs, .. } => Some(*secs),
            _ => None,
        });
    let mut time = None;
    let words = match only.last() {
        Some(last) if t.is_live(to) && ended.is_none() => {
            time =
                t.s.model
                    .turn_said()
                    .map(|s| Word::Quiet(say::secs_text(s)));
            label(t, last)
        }
        _ => {
            let parts = said::steps_summary_parts(t.i(), &only);
            let last = parts.len().saturating_sub(1);
            let mut words = Vec::new();
            for (n, part) in parts.into_iter().enumerate() {
                match part.name {
                    Some(name) => {
                        words.push((format!("{} ", part.text), false));
                        words.push((name, true));
                    }
                    None => words.push((part.text, false)),
                }
                if n < last {
                    words.push((", ".into(), false));
                }
            }
            if let Some(secs) = ended.filter(|s| *s >= 60) {
                words.push((format!(" · {}", say::secs_text(secs)), false));
            }
            Word::Mixed(words)
        }
    };
    let mark = Mark::Group(from);
    let open = t.is_open(mark, None);
    let thumbs = (!open)
        .then(|| thumbs(t, &said::group_images(&only)))
        .flatten();
    let line = look::pilled(k, |k| {
        look::line(
            k,
            format!("steps-{from}"),
            Some(open),
            None,
            [words].into_iter().chain(time),
            thumbs,
        )
        .on_press(turn(mark))
    });
    let list = open.then(|| {
        let steps = tools.iter().map(|(at, tool)| step(t, *at, tool));
        look::steps_under(k, col().w_full().gap(SP_1).children(steps))
    });
    let helpers = helpers(t, &tools);
    col().w_full().child(line).children(helpers).children(list)
}

/// One tool: its line or its card and, open, what went in and what came out.
pub(super) fn step(t: Talk<'_>, at: usize, tool: &Tool) -> El {
    let mark = Mark::Item(at);
    let open = t.is_open(mark, None) != as_script(t, tool);
    let run = run_of(tool).and_then(|run| {
        let tasks = t.of().tasks().shown();
        card_for(t.i(), &run, tasks, || t.c.end_of(at, &run))
    });
    let head = if let Some(run) = run {
        run_card(t, at, open, run)
    } else if let Some(card) = card_in(t, tool) {
        moe_card(t, at.to_string(), mark, open, card)
    } else {
        tool_line(t, at, open, tool)
    };
    let body = open.then(|| inside(t, at, tool));
    col().w_full().child(head).children(body)
}

fn tool_line(t: Talk<'_>, at: usize, open: bool, tool: &Tool) -> El {
    let mut words = vec![label(t, tool)];
    if tool.failed() {
        words.push(Word::Failed(t.i().t("status-failed")));
    }
    words.extend(said::step_activity(t.i(), tool).map(Word::Quiet));
    let stats = tool.diffs.iter().map(Diff::stats);
    let (gone, come) = stats.fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    if gone + come > 0 {
        words.extend([Word::Added(come), Word::Removed(gone)]);
    }
    let images: Vec<&Img> = tool.images.iter().collect();
    let thumbs = (!open).then(|| thumbs(t, &images)).flatten();
    look::pilled(t.k, |k| {
        look::line(k, format!("tool-{at}"), Some(open), None, words, thumbs)
            .on_press(turn(Mark::Item(at)))
    })
}

/// All that went in and all that came out, as the transcript keeps it: the name of each, the words and their language.
fn in_full(i: &I18n, tool: &Tool) -> Vec<(String, String, String)> {
    let input = said::input_text(tool).map(|said| ("tool-input", said, true));
    let output = (!tool.output.is_empty()).then(|| ("tool-output", tool.output.clone(), false));
    let both = input.into_iter().chain(output);
    both.map(|(name, words, goes_in)| {
        let is = said::lang_for(tool, &words, goes_in);
        (i.t(name), words, is)
    })
    .collect()
}

/// The name of a part, and with `whole` the button that shows all of the step.
fn part_head(t: Talk<'_>, name: String, whole: Option<usize>) -> El {
    let button = whole.map(|at| {
        let tip = t.i().t("tool-expand");
        let open = IconButton::new(&icons::ARROWS_OUT)
            .label(tip.clone())
            .on_press(move |s: &mut State| s.surface = Some(Surface::Step(at)));
        quiet_icon(t.k, &format!("whole-{at}"), open)
            .size(SP_5, SP_5)
            .help(tip)
    });
    let head = row().w_full().justify_between().items_center();
    head.child(look::part_name(t.k, name)).children(button)
}

/// A step of the open conversation with the room for all of it.
pub(in crate::view) fn whole(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let tool = match s.surface {
        Some(Surface::Step(at)) => {
            let open = s.model.conversation();
            let c = open.and_then(|(_, f)| f.load.shown());
            match c.and_then(|c| c.window().get(at)) {
                Some(Item::Tool(tool)) => Some((at, tool)),
                _ => None,
            }
        }
        _ => None,
    };
    let folder = || {
        let info = s.model.open.as_deref().and_then(|key| s.model.session(key));
        info.map(|i| format!("{}/", i.cwd)).unwrap_or_default()
    };
    let title = tool.map(|(_, t)| one_line(&t.title.replace(&folder(), "")));
    let title = title.unwrap_or_default();
    dialog(k, layer, window, "step", &title, tool.is_some(), |d| {
        let shut = |s: &mut State| s.surface = None;
        let parts = tool.into_iter().flat_map(|(at, tool)| {
            let parts = in_full(&s.i18n, tool).into_iter().enumerate();
            parts.map(move |(n, (name, words, is))| {
                let key = format!("whole-copy-{at}-{n}");
                let copy = copy_words(&s.i18n, k, &key, "act-copy-content", words.as_str().into());
                let fenced = said::fence(&strip_ansi(&words), &is);
                look::whole_part(k, format!("whole-part-{at}-{n}"), name, copy, &fenced)
            })
        });
        d.width(WHOLE_W.min(window.0 - SP_6 - SP_6))
            .body_padded(true)
            .body_scrollable(true)
            .child(col().w_full().gap(SP_3).children(parts))
            .close_label(s.i18n.t("act-close"))
            .on_close(shut)
    });
}

/// It is a script, and the scripts are what the person chose to see: open, with all of its code.
fn as_script(t: Talk<'_>, tool: &Tool) -> bool {
    t.s.model.view == TranscriptView::Scripts && tool.is_script()
}

/// Under an open step.
pub(super) fn inside(t: Talk<'_>, at: usize, tool: &Tool) -> El {
    let (k, i, base) = (t.k, t.i(), t.folder());
    // In the first of the two that is there.
    let mut whole = (!in_full(t.i(), tool).is_empty()).then_some(at);
    let mut parts = Vec::new();
    if !tool.subagent_steps.is_empty() {
        let count = tool.subagent_steps.len();
        parts.push(look::part_name(
            k,
            i.ta("subagent-steps", &[("n", count.into())]),
        ));
        let steps = tool.subagent_steps.iter().map(|s| {
            let is = match (s.done, s.failed) {
                (false, _) if tool.cut => Going::Stopped,
                (false, _) => Going::Running,
                (true, true) => Going::Failed,
                (true, false) => Going::Done,
            };
            let detail = s.detail.as_ref().map(|d| d.replace(&base, ""));
            look::sub_step(k, is, s.name.clone(), detail)
        });
        let steps = col().w_full().gap(SP_1).children(steps);
        parts.push(look::scroll_box(
            k,
            format!("sub-steps-{at}"),
            STEPS_H,
            steps,
        ));
    }
    if let Some(input) = said::input_text(tool) {
        let (shown, _) = said::compact(&input, said::INPUT_LINES);
        let shown = match (&tool.command, t.info) {
            (Some(_), Some(s)) if !tool.is_script() => {
                format!("~/…/{} $ {shown}", crate::tree::folder(&s.cwd))
            }
            _ => shown,
        };
        parts.push(part_head(t, i.t("tool-input"), whole.take()));
        let is = said::lang_for(tool, &input, true);
        parts.push(if as_script(t, tool) {
            let code = look::code(k, &said::fence(&input, &is));
            look::scroll_box(k, format!("input-{at}"), OUTPUT_H, code)
        } else {
            look::input_box(k, &said::fence(&shown, &is))
        });
    }
    parts.push(part_head(t, i.t("tool-output"), whole.take()));
    let output = strip_ansi(&said::output_tail(tool));
    let nothing = output.is_empty() && tool.diffs.is_empty() && tool.images.is_empty();
    if nothing {
        let live = tool.status.is_live();
        let why = i.t(if live {
            "tool-waiting"
        } else {
            "tool-no-output"
        });
        parts.push(text(why).font(k.ty.text_small).color(k.c.text_faint));
    }
    if !output.is_empty() && tool.diffs.is_empty() {
        let code = look::code(
            k,
            &said::fence(&output, &said::lang_for(tool, &output, false)),
        );
        // In the style that shows a command run, the open one goes on showing its end.
        let follows = chat_look(k).apart && tool.command.is_some() && tool.status.is_live();
        let shown = if follows {
            look::log_box
        } else {
            look::scroll_box
        };
        parts.push(shown(k, format!("output-{at}"), OUTPUT_H, code));
    }
    // What changed and the pictures share a box.
    let mut last = None;
    let mut brought: Vec<El> = Vec::new();
    for d in &tool.diffs {
        let line = |(is, number, l)| {
            let is = match is {
                Kind::Add => Sort::Added,
                Kind::Del => Sort::Removed,
                _ => Sort::Other,
            };
            (is, number, l)
        };
        let lines: Vec<_> = d.lines().into_iter().map(line).collect();
        // The places of one file are under its name.
        let named = last.replace(&d.path) != Some(&d.path);
        brought.push(look::diff(k, d.path.replace(&base, ""), named, &lines));
    }
    let pictures = pictures(t, format!("pictures-{at}"), &named(t, &tool.images));
    brought.extend(pictures.map(|p| col().w_full().padding(SP_3).child(p)));
    if !brought.is_empty() {
        parts.push(look::brought(k, brought));
    }
    look::opened(col().w_full().min_w(0.0).pt(SP_2).gap(SP_2).children(parts))
}

pub(super) fn card_code(t: Talk<'_>, n: i64) -> String {
    let card = t.known.cards.get(&n);
    card.map_or_else(|| code::write(None, n), |c| c.code.clone())
}

fn card_in(t: Talk<'_>, tool: &Tool) -> Option<MoeCard> {
    let sessions = t.s.model.listed();
    let look = Lookup {
        card_title: &|n| t.known.cards.get(&n).map(|c| c.title.clone()),
        card_code: &|n| card_code(t, n),
        // A session's number is its place in the list: only the press reads it, from the same list.
        session: &|v| {
            let at = sessions
                .iter()
                .position(|s| v.as_str() == Some(&s.session_id))?;
            let s = &sessions[at];
            let card = s.place.as_ref().and_then(|p| p.card);
            Some((u64::try_from(at).ok()?, card, s.title.clone()))
        },
    };
    card_of(tool, &look)
}

/// Something done to a card or a session. `mark` is what its arrow opens.
pub(super) fn moe_card(t: Talk<'_>, key: String, mark: Mark, open: bool, c: MoeCard) -> El {
    let (k, i) = (t.k, t.i());
    let lane = |lane: &String| {
        let ink = match lane.as_str() {
            "building" | "validating" => k.c.text_accent,
            "needs_you" => k.c.warning.fg,
            "ready" | "done" => k.c.success.fg,
            _ => k.c.text_faint,
        };
        look::chip(k, i.t(&format!("lane-{lane}")), ink)
    };
    let lanes = c.lane.iter().flat_map(|(from, to)| [from, to]);
    let chips = lanes.filter(|l| !l.is_empty()).map(lane).collect();
    let goes = match c.target {
        Some(Target::Card(n)) => t.known.cards.contains_key(&n).then_some(Goes::Card(n)),
        Some(Target::Session(at)) => {
            let at = usize::try_from(at).ok();
            let s = at.and_then(|at| t.s.model.listed().get(at));
            s.map(|s| Goes::Session(s.session_id.clone()))
        }
        None => None,
    };
    let ink = if c.failed {
        k.c.danger.fg
    } else {
        k.c.text_muted
    };
    let line = look::done_line(
        k,
        format!("card-{key}"),
        look::Done {
            icon: look::ink_icon(icons::at(c.icon), ink),
            headline: c.headline(i),
            live: c.live,
            failed: c.failed,
            title: c.title,
            chips,
            leads: goes.is_some(),
        },
    );
    let line = match goes {
        Some(Goes::Session(id)) => opens(line, id),
        Some(goes) => line.on_press(move |s: &mut State, tx: &mut Tx| goes.go(s, tx)),
        None => line,
    };
    let fold = look::fold(k, format!("fold-{key}"), open, i.t("tool-expand"));
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(line)
        .child(fold.on_press(turn(mark)));
    let detail = c
        .detail
        .map(|d| look::card_note(k, d, (!open).then_some(2)));
    if chat_look(k).apart {
        let is = match (c.live, c.failed) {
            (true, _) => Going::Running,
            (_, true) => Going::Failed,
            _ => Going::Done,
        };
        return look::step::card(k, is, head, detail);
    }
    look::card_box(k).child(head).children(detail)
}

#[derive(Clone)]
pub(super) enum Goes {
    Card(i64),
    Session(String),
}

impl Goes {
    pub(super) fn go(&self, s: &mut State, tx: &Tx) {
        match self {
            Goes::Card(n) => s.surface = Some(Surface::Card(*n)),
            Goes::Session(id) => {
                s.send(tx.clock(), Event::Open(id.clone()));
            }
        }
    }
}

/// A line that stands for a conversation: a press goes to it, with Cmd or Ctrl it opens beside this one, and its menu has the same.
fn opens(line: El, id: String) -> El {
    let (beside, asked) = (id.clone(), id.clone());
    line.on_press_with(Mods::CMD, move |s: &mut State, tx: &mut Tx| {
        if s.phone.get() {
            s.send(tx.clock(), Event::Open(beside.clone()));
        } else {
            crate::columns::beside(s, tx, beside.clone());
        }
    })
    .on_secondary_press(move |s: &mut State, at, _: &mut Tx| {
        crate::session::ask(s, &asked, (at.x, at.y));
    })
    .on_press(move |s: &mut State, tx: &mut Tx| {
        s.send(tx.clock(), Event::Open(id.clone()));
    })
}

/// A run of `run_task`: how it goes, why it waits or how it ended.
fn run_card(t: Talk<'_>, at: usize, open: bool, run: TaskCard) -> El {
    let fold = look::fold(t.k, format!("fold-{at}"), open, t.i().t("tool-expand"));
    let mut ends = acts::of_run(t, at, &run.id, run.cancel);
    ends.push(fold.on_press(turn(Mark::Item(at))));
    run_body(t.k, t.i(), format!("run-{at}"), run, ends)
}

/// How a queue is taken, one square for each place.
pub(in crate::view) fn slots_of(k: &Kit, s: &Slots) -> Option<El> {
    let all = s.squares()?.into_iter().map(|one| match one {
        Square::Mine => Place::Mine,
        Square::Others => Place::Others,
        Square::Free => Place::Free,
    });
    Some(look::places(k, &all.collect::<Vec<_>>(), s.waiting))
}

/// The card of a run, in the conversation and in the pane of the tasks. `ends` is what can be done to it.
pub(in crate::view) fn run_body(
    k: &Kit,
    i: &I18n,
    key: String,
    run: TaskCard,
    ends: Vec<El>,
) -> El {
    let is = match &run.body {
        Body::Running { .. } => Going::Running,
        Body::Queued { .. } => Going::Queued,
        Body::Done { .. } => Going::Done,
        Body::Failed { .. } => Going::Failed,
        Body::Cancelled => Going::Stopped,
    };
    // One that ended well is one line: what matters is that it did, and what came of it.
    let (result, ended) = match &run.body {
        Body::Done { result } => (result.as_ref().map(|r| in_words(i, r)), true),
        Body::Cancelled => (Some(i.t("tasks-cancelled")), true),
        _ => (None, false),
    };
    let time = [result, run.time].into_iter().flatten();
    let time = Some(time.collect::<Vec<_>>().join(" · ")).filter(|t| !t.is_empty());
    let head = look::run_head(k, is, run.name, run.args, time).children(ends);
    let queue = |s: Option<Slots>| slots_of(k, &s?);
    let body = match run.body {
        Body::Running {
            phase,
            count,
            fraction,
        } => Some(look::run_progress(k, in_words(i, &phase), count, fraction)),
        Body::Queued {
            why,
            queue: own,
            machine,
        } => {
            let queues = [queue(own), queue(machine)].into_iter().flatten();
            Some(look::run_waits(k, why, queues.collect()))
        }
        Body::Done { .. } | Body::Cancelled => None,
        Body::Failed { errors, more } => (!errors.is_empty()).then(|| {
            let more = (more > 0).then(|| i.ta("task-card-more", &[("n", more.into())]));
            look::run_errors(k, errors, more)
        }),
    };
    if chat_look(k).apart {
        return look::step::card(k, is, head, body).key(key);
    }
    if ended {
        return look::run_line().key(key).child(head);
    }
    look::card_box(k).key(key).child(head).children(body)
}
