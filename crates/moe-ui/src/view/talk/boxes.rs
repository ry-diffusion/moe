//! A step in the style that has each one in sight (`moe_kit::ChatLook::apart`): its line, and under it the code it wrote or the last lines of its
//! command. What it says comes from `moe_core::steps`, and a press opens the same as in the other styles.

use moe_core::diff::Kind;
use moe_core::steps::{self as said, StepLabel};
use moe_core::tasks::card::run_of;
use moe_core::tiles::Pane;
use moe_core::{Diff, Img, Tool, ToolStatus, say};
use moe_kit::button::quiet_icon;
use moe_kit::diff::Sort;
use moe_kit::talk::step::{self as look, Came, Head, How};
use moe_kit::{SP_2, SP_5, Width, icons, width};
use moe_proto::{Item, SessionStatus};
use rune::{El, Icon, col, memo};
use rune_kit::IconButton;

use super::{Talk, plain, steps, turn};
use crate::app::State;
use crate::talk::{Mark, own_card};

/// The lines of a command that are in sight while it runs, after it ended well and rested, and when it failed: there the reason is.
const ROWS: usize = 5;
const ROWS_AFTER: usize = 3;
const ROWS_FAILED: usize = 9;
/// The lines of code under a step, and the ones after a press. Past these the panel of the changes is the place to read.
const CODE: usize = 12;
const CODE_OPEN: usize = 400;
/// The lines that say why a step that is no command failed.
const WHY: usize = 3;
/// It has a part of its own that every style draws: an agent, a run, a card, and the script whose steps come after it.
fn has_own_part(item: &Item, tool: &Tool) -> bool {
    own_card(item)
        || run_of(tool).is_some()
        || tool.is_script()
        || tool.title.starts_with("Agent: ")
        || !tool.subagent_steps.is_empty()
}

fn how(t: Talk<'_>, at: usize, tool: &Tool) -> How {
    // Nobody saw its end: it is drawn as a lost one, with its own words.
    if tool.cut {
        return How::Lost;
    }
    match tool.status {
        ToolStatus::Done => How::Done,
        ToolStatus::Failed => How::Failed,
        ToolStatus::Pending | ToolStatus::Running => {
            // What was running when the agent or the computer went away is not running for sure, and did not end for sure.
            let works = t.info.is_some_and(|i| i.status == SessionStatus::Running);
            if !works || t.s.model.cut_off() {
                return How::Lost;
            }
            let mut after = t.c.window().range(at + 1..t.c.end());
            let asks = |i: &Item| matches!(i, Item::Permission(p) if p.answer.is_none());
            let waits = after
                .find(|i| asks(i) || matches!(i, Item::Tool(t) if t.status.is_live()))
                .is_some_and(asks);
            if waits { How::Waits } else { How::Live }
        }
    }
}

/// What it is about is a path.
fn is_place(tool: &Tool) -> bool {
    tool.server.is_none() && matches!(tool.kind.as_str(), "read" | "edit")
}

fn icon_of(tool: &Tool) -> &'static Icon {
    match tool.kind.as_str() {
        _ if said::is_typed(tool) => &icons::TERMINAL_WINDOW,
        _ if tool.server.is_some() => &icons::WRENCH,
        "read" => &icons::FILE_TEXT,
        "search" => &icons::MAGNIFYING_GLASS,
        "edit" => &icons::PENCIL_SIMPLE,
        "execute" => &icons::TERMINAL_WINDOW,
        "fetch" => &icons::GLOBE_SIMPLE,
        _ => &icons::CODE,
    }
}

/// A place a step changed: its file, and its lines with their numbers.
type Place<'a> = (&'a str, Vec<(Sort, Option<u32>, &'a str)>);

fn place(d: &Diff) -> Place<'_> {
    let lines = d.lines().into_iter().zip(1_u32..);
    let lines = lines.map(|((is, number, line), n)| match is {
        // All of a new file came: saying it of each line says nothing.
        _ if d.old.is_none() => (Sort::Other, Some(n), line),
        Kind::Add => (Sort::Added, number, line),
        Kind::Del => (Sort::Removed, number, line),
        _ => (Sort::Other, number, line),
    });
    (d.path.as_str(), lines.collect())
}

/// How many lines [`place`] gives for all of a step, without the work of finding what changed line by line twice.
fn lines_of(tool: &Tool) -> usize {
    let one = |d: &Diff| d.new.lines().count() + d.stats().0;
    tool.diffs.iter().map(one).sum()
}

/// The code of a step: its first lines, and the way to the rest.
fn code(t: Talk<'_>, at: usize, tool: &Tool, open: bool) -> El {
    let (k, i, base) = (t.k, t.i(), t.folder());
    let sizes = tool.diffs.iter().map(|d| {
        let old = d.old.as_ref().map(String::len);
        (d.path.as_str(), old, d.new.len(), d.at)
    });
    let version = (&tool.id, sizes.collect::<Vec<_>>(), open);
    // Reading what changed and colouring it is the dear part of this row, and every letter in the box below draws the row again.
    memo(
        format!("code-memo-{at}"),
        (version, k.dark, i.lang.code()),
        || {
            let places: Vec<_> = tool.diffs.iter().map(place).collect();
            let all: usize = places.iter().map(|(_, l)| l.len()).sum();
            let many = places.iter().any(|(p, _)| *p != places[0].0);
            let mut room = if open { CODE_OPEN } else { CODE };
            // A press for one line more is not worth it.
            if all <= room + 1 {
                room = all;
            }
            let left = all - room.min(all);
            let mut last = None;
            let mut shown = Vec::new();
            for (path, lines) in &places {
                let lines = &lines[..lines.len().min(room)];
                if lines.is_empty() {
                    continue;
                }
                room -= lines.len();
                let named = many && last.replace(*path) != Some(*path);
                let path = path.replace(&base, "");
                shown.push(moe_kit::talk::diff_lines(k, path, named, lines));
            }
            let rest = match (open, left) {
                (false, 0) => None,
                (true, _) if all <= CODE + 1 => None,
                (false, left) => Some(i.ta("step-more-lines", &[("n", left.into())])),
                (true, 0) => Some(i.t("show-less")),
                (true, left) => Some(format!("{} · … +{left}", i.t("show-less"))),
            };
            let rest = rest.map(|said| {
                look::rest(k, format!("more-{at}"), said).on_press(turn(Mark::Item(at)))
            });
            col()
                .w_full()
                .child(look::code_places(shown))
                .children(rest)
        },
    )
}

fn terminal(t: Talk<'_>, at: usize, tool: &Tool, how: How) -> Option<El> {
    let runs = matches!(how, How::Live | How::Waits);
    // While it runs, and for a while after, the room is the same whatever came.
    let keeps = runs || t.c.is_resting(at);
    let most = match how {
        How::Done if !keeps => ROWS_AFTER,
        How::Failed => ROWS_FAILED,
        _ => ROWS,
    };
    let lines = said::last_lines(tool, most);
    if lines.is_empty() && !keeps {
        return None;
    }
    let waits = t.i().t(if runs {
        "tool-waiting"
    } else {
        "tool-no-output"
    });
    let rows = if keeps { ROWS } else { 0 };
    Some(look::terminal(t.k, &lines, rows, Some(waits), runs))
}

/// What is in the tab a step typed in: the last rows, as they are there now, or all of them once it is open.
fn tab(t: Talk<'_>, at: usize, open: bool) -> Option<El> {
    let screen = t.s.model.beside.tab(&t.c.tab_at(at)?)?;
    let (most, room) = if open { (usize::MAX, 0) } else { (ROWS, ROWS) };
    let rows = crate::term::last_rows(screen, most);
    Some(look::terminal(t.k, &rows, room, None, true))
}

/// The way from a step to the tab it typed in, where the person may type too.
fn to_tab(t: Talk<'_>, at: usize) -> Option<El> {
    let tab = t.c.tab_at(at)?;
    t.s.model.beside.tab(&tab)?;
    let session = t.key.to_string();
    let open = IconButton::new(&icons::ARROW_SQUARE_OUT)
        .label(t.i().t("term-open-tab"))
        .on_press(move |s: &mut State| {
            crate::panel::show(s, Pane::Terminal);
            s.model.panes.pick(session.clone(), tab.clone());
        });
    Some(quiet_icon(t.k, &format!("term-open-{at}"), open).size(SP_5, SP_5))
}

/// What came of it, in words.
fn came(t: Talk<'_>, at: usize, tool: &Tool, how: How) -> Option<Came> {
    let i = t.i();
    let (gone, come) =
        (tool.diffs.iter().map(Diff::stats)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    match how {
        // Its verb says already why nobody knows how it ended.
        How::Lost if tool.cut => (gone + come > 0).then_some(Came::Changed(come, gone)),
        How::Lost => Some(Came::Said(i.t("step-lost"))),
        How::Waits => Some(Came::Said(i.t("step-waits"))),
        _ if gone + come > 0 => Some(Came::Changed(come, gone)),
        How::Live if at + 1 == t.c.end() && width(t.k) != Width::Compact => {
            let secs = t.s.model.turn_said()?;
            let time = [("time", say::secs_text(secs).into())];
            Some(Came::Said(i.ta("step-turn", &time)))
        }
        _ => said::came_of(i, tool).map(Came::Said),
    }
}

/// The step at `at`, or `None` when it has a part of its own.
pub(super) fn step(t: Talk<'_>, at: usize, tool: &Tool) -> Option<El> {
    if has_own_part(t.c.window().get(at)?, tool) {
        return None;
    }
    let (k, i) = (t.k, t.i());
    let (how, open) = (how(t, at, tool), t.is_open(Mark::Item(at), None));
    let StepLabel { verb, what } = said::step_line(i, tool, &t.folder());
    let verb = match how {
        // "Running" would be said of what may have ended long ago.
        How::Lost if !tool.cut => Some(i.t("step-began")),
        _ => verb,
    };
    let came = came(t, at, tool, how);
    let (is_command, writes) = (tool.command.is_some(), !tool.diffs.is_empty());
    // What its agent was told is no output: the tab has it.
    let typed = said::is_typed(tool) && how != How::Failed;
    let purpose = said::purpose(tool);
    let told = came.as_ref().map(|c| match c {
        Came::Said(said) => said.clone(),
        Came::Changed(come, gone) => format!("+{come} −{gone}"),
    });
    let named = [verb.clone(), Some(what.clone())].into_iter().flatten();
    let named = named.collect::<Vec<_>>().join(" ");
    let all = [Some(named), purpose.map(Into::into), told];
    let all: Vec<String> = all.into_iter().flatten().collect();
    let images: Vec<&Img> = tool.images.iter().collect();
    // Code that is all in sight already has nothing to open.
    let opens = !writes || lines_of(tool) > CODE + 1;
    let head = look::head(
        k,
        Head {
            key: format!("tool-{at}"),
            icon: icon_of(tool),
            how,
            verb,
            what,
            place: is_place(tool),
            came,
            more: to_tab(t, at).or_else(|| (!open).then(|| steps::thumbs(t, &images)).flatten()),
            open: opens.then_some(open),
            said: all.join(", "),
        },
    );
    let head = match opens {
        true => head.on_press(turn(Mark::Item(at))),
        false => head,
    };
    let help = match how {
        How::Lost if !tool.cut || tool.status == ToolStatus::Done => Some(i.t("step-lost-hint")),
        _ => purpose.map(Into::into),
    };
    let head = match help {
        Some(help) => head.help(help),
        None => head,
    };
    let why = || {
        let why = said::last_lines(tool, WHY);
        (!why.is_empty()).then(|| look::terminal(k, &why, 0, None, false))
    };
    let body = if writes {
        let why = (how == How::Failed).then(why).flatten();
        Some(col().w_full().children(why).child(code(t, at, tool, open)))
    } else if let Some(tab) = tab(t, at, open) {
        Some(tab)
    } else if open {
        let purpose = purpose.map(|p| plain(k, p).pt(SP_2));
        let inside = col().w_full().min_w(0.0).children(purpose);
        Some(look::inside(inside.child(steps::inside(t, at, tool))))
    } else if is_command && !typed {
        terminal(t, at, tool, how)
    } else if how == How::Failed {
        why()
    } else {
        None
    };
    Some(look::framed(k, how, is_command, head, body))
}

/// It is drawn in a box, for the room between two of them.
pub(super) fn is_box(item: &Item) -> bool {
    matches!(item, Item::Tool(tool) if !has_own_part(item, tool) || own_card(item) || run_of(tool).is_some())
}
