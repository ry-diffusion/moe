//! The changes of a conversation's folder: the branch, the commit, the files and the lines of the open one. What a press does is in
//! [`crate::changes`].

use std::borrow::Cow;

use moe_core::blast_radius::{BlastReport, RiskFlag, RiskLevel, Touched, User};
use moe_core::diff::{Comment, DLine, Kind};
use moe_kit::board::chip;
use moe_kit::button::{quiet_icon, small};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::controls::Tone;
use moe_kit::diff::{self as look, Inked, Sort};
use moe_kit::{DECISION_LINES, IC_MD, LEAD_SM, LIST_DETAIL_W, SP_3, bar_h, icons};
use moe_proto::{ChangedFile, Changes, Command};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col};
use rune_kit::{ButtonVariant, IconButton, Kit, TextArea};

use super::{act, lacks};
use crate::actions;
use crate::app::{State, Surface};
use crate::changes::{self as does, NOTE_FIELD};
use crate::files::{self, Shelf};
use crate::model::Read;
use crate::panes::Ask;
use crate::view::session::{Ask as Question, question};

/// The question before a commit goes to a base branch.
pub(super) fn ask(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let branch = does::shown(s).map_or("", |c| c.branch.as_str());
    let of = [("branch", branch.into())];
    let ask = Question {
        surface: Surface::CommitBase,
        key: "commit-base",
        title: s.i18n.ta("ask-commit-base", &of),
        lost: s.i18n.t("ask-commit-base-lost"),
        yes: s.i18n.t("changes-commit"),
        act: does::commit_on_base,
        danger: false,
    };
    question(s, k, layer, window, ask, true, "changes-commit".into());
}

pub(super) fn body(s: &State, k: &Kit, key: &str) -> El {
    look::body(format!("changes-{key}"), all(s, k, key, false))
}

/// The whole page: with the room for it, the lines of the open file are beside the list.
pub(super) fn page(s: &State, k: &Kit, key: &str, wide: f32) -> El {
    let some = s.model.panes.changes.shown();
    if wide < LIST_DETAIL_W || some.is_none_or(|c| c.files.is_empty()) {
        return body(s, k, key).pt(bar_h(k));
    }
    let list = look::body(format!("changes-{key}"), all(s, k, key, true)).pt(bar_h(k));
    let detail = match &s.model.panes.file {
        Some(path) => {
            let count = 1 + s.model.panes.lines.len();
            let lines = rows(k, format!("diff-{path}"), count, |_, _, n| {
                n.checked_sub(1).map_or(Row::Head(true), Row::Line)
            });
            look::body("detail-lines".into(), vec![lines])
        }
        None => {
            let said = s.i18n.t("changes-pick");
            empty(k, "changes-pick", &icons::FILE_TEXT, said, None)
        }
    };
    look::list_and_detail(k, list, detail, bar_h(k))
}

/// What is over the files and the files. `beside`: the lines of the open one are not under it.
fn all(s: &State, k: &Kit, key: &str, beside: bool) -> Vec<El> {
    let i = &s.i18n;
    let panes = &s.model.panes;
    let read = Read::Panel(Ask::Changes(key.to_string()));
    let trouble = lacks(
        s,
        k,
        &panes.changes,
        ("changes-failed", "changes-wait"),
        read,
    );
    let mut all: Vec<El> = trouble.into_iter().collect();
    let Some(c) = panes.changes.shown() else {
        return all;
    };
    all.push(head(s, k, c));
    all.extend(missing(s, k));
    if panes.blast_open {
        all.push(touched(s, k, key, c));
    }
    if c.files.is_empty() {
        let said = i.t("changes-none");
        all.push(empty(k, "changes-none", &icons::CHECK_CIRCLE, said, None));
        return all;
    }
    all.push(commit(s, k));
    let many = i.ta("changes-many", &[("n", c.files.len().into())]);
    let mark = act(s, k, "changes-stage-all", false).into_iter();
    all.push(look::part(k, many, mark.chain(review(s, k)).collect()));
    let count = if beside || panes.file.is_none() {
        c.files.len()
    } else {
        c.files.len() + 1 + panes.lines.len()
    };
    let under = format!("change-rows-{key}");
    all.push(if beside {
        rows(k, under, count, |_, _, n| Row::File(n))
    } else {
        rows(k, under, count, at)
    });
    if c.truncated {
        all.push(look::hint(k, i.t("changes-cut"), false));
    }
    all
}

/// The comments that were written, on their way to the agent.
fn review(s: &State, k: &Kit) -> Option<El> {
    let written = does::draft(s).map_or(0, |d| d.comments.len());
    let said = s.i18n.ta("changes-send-review", &[("n", written.into())]);
    let off = s
        .model
        .is_leaving(|c| matches!(c, Command::ReviewChanges { .. }));
    let send = small(k, "changes-review", said, |b| {
        let b = b.variant(ButtonVariant::Submit).disabled(off);
        b.on_press(does::review)
    });
    (written > 0).then_some(send)
}

/// What the last commit lacks.
fn missing(s: &State, k: &Kit) -> Option<El> {
    let why = s.changes.missing?;
    Some(look::hint(k, s.i18n.t(why), true))
}

fn head(s: &State, k: &Kit, c: &Changes) -> El {
    let branch =
        (!c.branch.is_empty()).then(|| look::branch(k, c.branch.clone(), c.ahead, c.behind));
    let acts = ["changes-blast", "changes-push", "changes-pr"];
    let acts = acts.into_iter().filter_map(|id| act(s, k, id, false));
    look::line_of(
        branch
            .into_iter()
            .chain([look::gap()])
            .chain(acts)
            .collect(),
    )
}

fn commit(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let blank = rune::TextEdit::default();
    let edit = does::draft(s).map_or(&blank, |d| &d.message);
    let area = TextArea::new(edit)
        .label(i.t("changes-message"))
        .placeholder(i.t("changes-message"))
        .auto_grow(1, DECISION_LINES)
        .width(None)
        .on_edit(|s: &mut State| &mut does::draft_mut(s).message)
        .on_submit(does::commit);
    let ends = [
        act(s, k, "changes-suggest", false),
        act(s, k, "changes-commit", true),
    ];
    let ends = std::iter::once(look::gap()).chain(ends.into_iter().flatten());
    let area = area.plain().build(k).key("changes-message").w_full();
    look::boxed(k, vec![area, look::line_of(ends.collect())])
}

enum Row {
    File(usize),
    /// What is done to all of the lines of the open file, with its name when the file is not right over it.
    Head(bool),
    Line(usize),
}

/// The ones of the tab that this is drawn in.
fn files_of<'a>(s: &'a State, k: &Kit) -> &'a [ChangedFile] {
    let all = s.tab(k).panes.changes.shown();
    all.map_or(&[], |c| &c.files)
}

/// The files, and right under the open one its lines.
fn at(s: &State, k: &Kit, n: usize) -> Row {
    let panes = s.tab(k).panes;
    let open = panes.file.as_ref();
    let open = open.and_then(|p| files_of(s, k).iter().position(|f| f.path == *p));
    let lines = 1 + panes.lines.len();
    match open {
        Some(open) if n > open + lines => Row::File(n - lines),
        Some(open) if n == open + 1 => Row::Head(false),
        Some(open) if n > open => Row::Line(n - open - 2),
        _ => Row::File(n),
    }
}

/// Only what is in sight is drawn: a diff may have thousands of lines.
fn rows(k: &Kit, key: String, count: usize, at: fn(&State, &Kit, usize) -> Row) -> El {
    let (kit, named) = (k.clone(), k.clone());
    col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            LEAD_SM,
            move |s: &State, n| {
                Cow::Owned(match at(s, &named, n) {
                    Row::File(n) => match files_of(s, &named).get(n) {
                        Some(f) => format!("change-{}", f.path),
                        None => format!("change-{n}"),
                    },
                    Row::Head(_) => "diff-head".into(),
                    Row::Line(n) => format!("diff-row-{n}"),
                })
            },
            move |s: &State, n| match at(s, &kit, n) {
                Row::File(n) => files_of(s, &kit)
                    .get(n)
                    .map_or_else(col, |f| file(s, &kit, f)),
                Row::Head(named) => diff_head(s, &kit, named),
                Row::Line(n) => line(s, &kit, n),
            },
        )
        .key(key)
}

fn file(s: &State, k: &Kit, f: &ChangedFile) -> El {
    let i = &s.i18n;
    let on = s.tab(k).panes.file.as_ref() == Some(&f.path);
    let staged = does::staged(s, f);
    let (path, of) = (f.path.clone(), [("path", f.path.as_str().into())]);
    let check = look::check(
        k,
        &format!("stage-{path}"),
        i.ta("changes-stage", &of),
        staged,
    );
    let check = check.on_press(move |s: &mut State, tx: &mut Tx| {
        does::stage(s, tx.clock(), vec![path.clone()], !staged);
    });
    let end = if f.untracked {
        look::untracked(k, i.t("changes-untracked"))
    } else {
        look::counts(k, f.added, f.removed)
    };
    let path = f.path.clone();
    let row = look::changed(
        k,
        &format!("change-{path}"),
        path.clone(),
        on,
        Some(check),
        end,
    );
    row.on_press(move |s: &mut State| does::open_file(s, (!on).then(|| path.clone())))
}

fn diff_head(s: &State, k: &Kit, named: bool) -> El {
    let here = s.tab(k);
    let panes = here.panes;
    let session = here.open.unwrap_or_default().to_string();
    let path = panes.file.clone().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default().to_string();
    let read = Read::Panel(Ask::Diff(session, path));
    let words = ("changes-diff-failed", "changes-diff-wait");
    let trouble = lacks(s, k, &panes.diff, words, read);
    let cut = panes.diff.shown().is_some_and(|d| d.truncated);
    let cut = cut.then(|| look::hint(k, s.i18n.t("changes-diff-cut"), false));
    let acts = ["changes-select", "changes-copy"];
    let acts = acts.into_iter().filter_map(|id| act(s, k, id, false));
    let head = if named {
        look::part(k, name, acts.collect())
    } else {
        look::line_of(std::iter::once(look::gap()).chain(acts).collect())
    };
    col().w_full().children(trouble).child(head).children(cut)
}

/// How many lines are coloured at once: only the ones in sight are drawn, and each asks for its block, which is kept.
/// shortcut: a comment or a text that crosses two blocks loses its colour in the second, colour the file when it comes if that shows.
const INKED: usize = 64;

/// A line, with the box or the comment under it.
fn line(s: &State, k: &Kit, n: usize) -> El {
    let panes = s.tab(k).panes;
    let (Some(l), Some(file)) = (panes.lines.get(n), &panes.file) else {
        return col();
    };
    // The name of the file is over them already.
    if l.kind == Kind::Header {
        return col();
    }
    let is = match l.kind {
        Kind::Add => Sort::Added,
        Kind::Del => Sort::Removed,
        Kind::Hunk => Sort::Place,
        Kind::Header | Kind::Ctx => Sort::Other,
    };
    let can = l.commentable() && !s.changes.plain;
    let add = can.then(|| {
        let (file, l) = (file.clone(), l.clone());
        let name = s.i18n.t("changes-comment");
        let b = IconButton::new(&icons::PLUS).label(name.clone()).on_press(
            move |s: &mut State, tx: &mut Tx| does::edit_comment(s, tx, file.clone(), l.clone()),
        );
        moe_kit::talk::on_hover(quiet_icon(k, &format!("comment-{n}"), b).help(name))
    });
    let place = (l.kind == Kind::Hunk)
        .then(|| does::place(&l.text))
        .flatten();
    let place = place.map(|(line, of)| {
        let said = s.i18n.ta("changes-line", &[("n", line.into())]);
        if of.is_empty() {
            said
        } else {
            format!("{said} · {of}")
        }
    });
    let words = place.as_deref().unwrap_or(&l.text);
    let inked = l.commentable().then(|| {
        let near = panes.lines[n - n % INKED..].iter().take(INKED);
        let code = |l: &'_ DLine| {
            if l.commentable() {
                l.text.get(1..).unwrap_or_default().to_string()
            } else {
                String::new()
            }
        };
        let near: Vec<String> = near.map(code).collect();
        Inked::new(k, file, near.iter().map(String::as_str))
    });
    let inked = inked.as_ref().map(|all| (all, n % INKED));
    let drawn = look::line(k, format!("diff-line-{n}"), is, words, inked, add);
    let under = can.then(|| written(s, k, n, file, l)).flatten();
    col().w_full().child(drawn).children(under.map(look::under))
}

fn written(s: &State, k: &Kit, n: usize, file: &str, l: &DLine) -> Option<El> {
    let editing = s.changes.editing.as_ref();
    if editing.is_some_and(|c| c.at(file, l)) {
        return Some(editor(s, k));
    }
    let draft = s.changes.of.get(s.tab(k).open?)?;
    let c: Comment = draft.comments.iter().find(|c| c.at(file, l))?.clone();
    let (gone, of) = (c.clone(), (file.to_string(), l.clone()));
    let name = s.i18n.t("changes-comment-remove");
    let b = IconButton::new(&icons::X)
        .label(name.clone())
        .on_press(move |s: &mut State| does::remove_comment(s, &gone));
    let remove = quiet_icon(k, &format!("uncomment-{n}"), b).help(name);
    let edit = |words: El| {
        let words = words
            .key(format!("comment-edit-{n}"))
            .role("button")
            .focusable(true)
            .press_on_return();
        words.on_press(move |s: &mut State, tx: &mut Tx| {
            does::edit_comment(s, tx, of.0.clone(), of.1.clone());
        })
    };
    Some(look::comment(k, c.body, edit, remove))
}

fn editor(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let area = TextArea::new(&s.changes.words)
        .label(i.t("changes-comment"))
        .placeholder(i.t("changes-comment-placeholder"))
        .auto_grow(1, DECISION_LINES)
        .width(None)
        .on_edit(|s: &mut State| &mut s.changes.words)
        .on_submit(|s: &mut State, _: &mut Tx| does::keep_comment(s));
    let save = small(k, "comment-save", i.t("changes-comment-save"), |b| {
        b.variant(ButtonVariant::Submit)
            .on_press(does::keep_comment)
    });
    let cancel = small(k, "comment-cancel", i.t("changes-comment-cancel"), |b| {
        b.variant(ButtonVariant::GhostMuted)
            .on_press(|s: &mut State| s.changes.editing = None)
    });
    let area = area.plain().build(k).key(NOTE_FIELD).w_full();
    let ends = look::line_of(vec![look::gap(), cancel, save]);
    look::boxed(k, vec![area, ends])
}

/// What else the changes touch, or the way to turn that on.
fn touched(s: &State, k: &Kit, key: &str, c: &Changes) -> El {
    let i = &s.i18n;
    let title = look::part(k, i.t("br-title"), vec![]);
    if !c.blast_radius {
        let on = act(s, k, "changes-blast-on", true);
        let why = actions::find("changes-blast-on").and_then(|a| a.blocked(s));
        let said = look::hint(k, i.t("br-off"), false);
        let why = why.map(|w| look::hint(k, w, false));
        let all = [title, said].into_iter().chain(on).chain(why);
        return look::boxed(k, all.collect());
    }
    let read = Read::Panel(Ask::Blast(key.to_string()));
    let fetch = &s.model.panes.blast;
    let trouble = lacks(s, k, fetch, ("br-failed", "br-wait"), read);
    let mut all = vec![title];
    all.extend(trouble);
    if let Some(r) = fetch.shown() {
        all.extend(report(s, k, r));
    }
    look::boxed(k, all)
}

fn report(s: &State, k: &Kit, r: &BlastReport) -> Vec<El> {
    let i = &s.i18n;
    let (risk, tone) = match r.risk_level {
        RiskLevel::Low => ("br-risk-low", Tone::Success),
        RiskLevel::Medium => ("br-risk-med", Tone::Warning),
        RiskLevel::High => ("br-risk-high", Tone::Danger),
    };
    let flag = |f: &RiskFlag| {
        let name = match f {
            RiskFlag::DependencyChanged => "br-flag-dep",
            RiskFlag::MigrationOrSchema => "br-flag-schema",
            RiskFlag::AuthOrSecurity => "br-flag-auth",
            RiskFlag::EnvOrConfig => "br-flag-env",
            RiskFlag::TestsWeakened => "br-flag-tests",
        };
        chip(k, None, i.t(name), Tone::Neutral)
    };
    let risk = chip(k, None, i.t(risk), tone);
    let flags = std::iter::once(risk).chain(r.summary_flags.iter().map(flag));
    let callers = match (r.total_callers, r.mapped) {
        (0, true) => i.t("br-no-users"),
        (0, false) => i.t("br-no-callers"),
        (n, true) => i.ta("br-users", &[("n", n.into())]),
        (n, false) => i.ta("br-callers", &[("n", n.into())]),
    };
    // Without a map it is only the words that are the same: that is said, with the way to know.
    let guess = (!r.mapped).then(|| {
        let make = small(k, "touched-map", i.t("br-map"), |b| {
            b.on_press(|s: &mut State, tx: &mut Tx| {
                files::open_here(s, tx.clock(), Shelf::Symbols);
            })
        });
        [
            look::hint(k, i.t("br-words"), false),
            look::line_of(vec![make]),
        ]
    });
    let node = |n: &moe_core::blast_radius::ImpactNode| {
        let path = n.path.clone();
        let row = look::file(
            k,
            &format!("touched-{path}"),
            path.clone(),
            false,
            None,
            look::counts(k, n.added, n.removed),
        );
        let row = row.on_press(move |s: &mut State| does::open_file(s, Some(path.clone())));
        if r.mapped {
            return col().w_full().child(row).children(mapped(s, k, &n.touched));
        }
        let names = (!n.symbols.is_empty()).then(|| look::hint(k, n.symbols.join(", "), false));
        let calls = (!n.callers.is_empty()).then(|| look::hint(k, n.callers.join(", "), false));
        col().w_full().child(row).children(names).children(calls)
    };
    let list = col()
        .key("touched")
        .w_full()
        .max_h(moe_kit::STEPS_H)
        .scroll(ScrollSpec::default())
        .children(r.nodes.iter().map(node));
    let mut all = vec![
        look::line_of(flags.collect()),
        look::hint(k, callers, false),
    ];
    all.extend(guess.into_iter().flatten());
    all.push(list);
    all.extend(act(s, k, "changes-audit", false));
    all
}

/// Each name that was changed in a file, with who uses it and was not changed. The ones nobody else uses are in one line.
fn mapped(s: &State, k: &Kit, all: &[Touched]) -> Vec<El> {
    let i = &s.i18n;
    let (used, free): (Vec<_>, Vec<_>) = all.iter().partition(|t| !t.users.is_empty());
    let one = |t: &Touched| {
        let sure = |u: &&User| !u.maybe && !u.test;
        let shown: Vec<_> = t.users.iter().filter(sure).take(USERS).collect();
        let rest = t.users.len() - shown.len() + t.more as usize;
        let name = i.ta("br-used", &[("name", t.name.as_str().into())]);
        let id = t.id.clone();
        let title = ListRow {
            title: name,
            icon: Some(&icons::GRAPH),
            ..ListRow::default()
        };
        let title = list_row(k, "touched", &format!("touched-{id}"), title);
        let title = title.on_press(move |s: &mut State, tx: &mut Tx| {
            files::open_here(s, tx.clock(), Shelf::Symbols);
            files::read(s, tx.clock(), id.clone());
        });
        let user = |u: &&User| {
            let at = format!("{}:{}", u.path, u.line);
            // What a file does outside of all it has with a name has the name of the file.
            let name = if u.name == u.path {
                i.t("symbol-of-file")
            } else {
                u.name.clone()
            };
            let look = ListRow {
                title: name,
                detail: Some(at.clone()),
                ..ListRow::default()
            };
            let (path, line) = (u.path.clone(), u.line.max(1));
            let row = list_row(k, "touched", &format!("touched-{}-{at}", t.id), look);
            row.help(at).on_press(move |s: &mut State, tx: &mut Tx| {
                files::source(s, tx.clock(), path.clone(), line);
            })
        };
        let rest = (rest > 0).then(|| {
            let tests = t.users.iter().filter(|u| u.test && !u.maybe).count();
            let maybe = t.users.iter().filter(|u| u.maybe).count();
            let n = [
                ("n", rest.into()),
                ("tests", tests.into()),
                ("maybe", maybe.into()),
            ];
            look::hint(k, i.ta("br-rest", &n), false)
        });
        col()
            .w_full()
            .child(title)
            // Under the name, past its icon.
            .child(
                col()
                    .w_full()
                    .pl(IC_MD + SP_3)
                    .children(shown.iter().map(user))
                    .children(rest),
            )
    };
    let free: Vec<_> = free.iter().map(|t| t.name.as_str()).collect();
    let free = (!free.is_empty()).then(|| {
        look::hint(
            k,
            i.ta("br-free", &[("names", free.join(", ").into())]),
            false,
        )
    });
    used.into_iter().map(one).chain(free).collect()
}

/// Of who uses one name, this many are here. The page of the name has them all.
const USERS: usize = 5;
