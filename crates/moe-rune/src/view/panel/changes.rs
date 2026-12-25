//! The changes of a conversation's folder: the branch, the commit, the files and the lines of the open one. What a press does is in
//! [`crate::changes`].

use std::borrow::Cow;

use moe_core::blast_radius::{BlastReport, RiskFlag, RiskLevel};
use moe_core::diff::{Comment, DLine, Kind};
use moe_kit::board::chip;
use moe_kit::button::{quiet_icon, small};
use moe_kit::containers::empty;
use moe_kit::controls::Tone;
use moe_kit::diff::{self as look, Sort};
use moe_kit::{DECISION_LINES, LEAD_SM, icons};
use moe_proto::{ChangedFile, Changes, Command};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col};
use rune_kit::{ButtonVariant, IconButton, Kit, TextArea};

use super::{act, lacks};
use crate::actions;
use crate::app::{State, Surface};
use crate::changes::{self as does, NOTE_FIELD};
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
        return look::body(format!("changes-{key}"), all);
    };
    all.push(head(s, k, c));
    all.extend(missing(s, k));
    if panes.blast_open {
        all.push(touched(s, k, key, c));
    }
    if c.files.is_empty() {
        let said = i.t("changes-none");
        all.push(empty(k, "changes-none", &icons::CHECK_CIRCLE, said, None));
        return look::body(format!("changes-{key}"), all);
    }
    all.push(commit(s, k));
    let sent = does::draft(s).map_or(0, |d| d.comments.len());
    if sent > 0 {
        let said = i.ta("changes-send-review", &[("n", sent.into())]);
        let off = s
            .model
            .is_leaving(|c| matches!(c, Command::ReviewChanges { .. }));
        let send = small(k, "changes-review", said, |b| {
            let b = b.variant(ButtonVariant::Submit).disabled(off);
            b.on_press(does::review)
        });
        all.push(look::line_of(vec![send]));
    }
    all.push(rows(
        k,
        key,
        c.files.len(),
        panes.lines.len(),
        panes.file.is_some(),
    ));
    if c.truncated {
        all.push(look::hint(k, i.t("changes-cut"), false));
    }
    look::body(format!("changes-{key}"), all)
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
        act(s, k, "changes-commit", true),
        act(s, k, "changes-suggest", false),
        Some(look::gap()),
        act(s, k, "changes-stage-all", false),
    ];
    let ends = look::line_of(ends.into_iter().flatten().collect());
    look::boxed(k, vec![area.build(k).key("changes-message").w_full(), ends])
}

/// The files, and under the open one its lines. Only what is in sight is drawn: a diff may have thousands of lines.
fn rows(k: &Kit, key: &str, files: usize, lines: usize, open: bool) -> El {
    let kit = k.clone();
    // After the files, one for the name of the open one and what is done to all of its lines.
    let count = files + if open { 1 + lines } else { 0 };
    col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            LEAD_SM,
            move |s: &State, n| {
                let file = does::files(s).get(n);
                Cow::Owned(match file {
                    Some(f) => format!("change-{}", f.path),
                    None if n == files => "diff-head".into(),
                    None => format!("diff-row-{}", n - files),
                })
            },
            move |s: &State, n| match does::files(s).get(n) {
                Some(f) => file(s, &kit, f),
                None if n == files => diff_head(s, &kit),
                None => line(s, &kit, n - files - 1),
            },
        )
        .key(format!("change-rows-{key}"))
}

fn file(s: &State, k: &Kit, f: &ChangedFile) -> El {
    let i = &s.i18n;
    let on = s.model.panes.file.as_ref() == Some(&f.path);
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
    let row = look::file(
        k,
        &format!("change-{path}"),
        path.clone(),
        on,
        Some(check),
        end,
    );
    row.on_press(move |s: &mut State| does::open_file(s, (!on).then(|| path.clone())))
}

fn diff_head(s: &State, k: &Kit) -> El {
    let panes = &s.model.panes;
    let session = s.model.open.clone().unwrap_or_default();
    let path = panes.file.clone().unwrap_or_default();
    let read = Read::Panel(Ask::Diff(session, path));
    let words = ("changes-diff-failed", "changes-diff-wait");
    let trouble = lacks(s, k, &panes.diff, words, read);
    let cut = panes.diff.shown().is_some_and(|d| d.truncated);
    let cut = cut.then(|| look::hint(k, s.i18n.t("changes-diff-cut"), false));
    let acts = ["changes-select", "changes-copy"];
    let acts = acts.into_iter().filter_map(|id| act(s, k, id, false));
    let head = look::line_of(std::iter::once(look::gap()).chain(acts).collect());
    col().w_full().children(trouble).child(head).children(cut)
}

/// A line, with the box or the comment under it.
fn line(s: &State, k: &Kit, n: usize) -> El {
    let panes = &s.model.panes;
    let (Some(l), Some(file)) = (panes.lines.get(n), &panes.file) else {
        return col();
    };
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
    let drawn = look::line(k, format!("diff-line-{n}"), is, &l.text, add);
    let under = can.then(|| written(s, k, n, file, l)).flatten();
    col().w_full().child(drawn).children(under.map(look::under))
}

fn written(s: &State, k: &Kit, n: usize, file: &str, l: &DLine) -> Option<El> {
    let editing = s.changes.editing.as_ref();
    if editing.is_some_and(|c| c.at(file, l)) {
        return Some(editor(s, k));
    }
    let c: Comment = does::comment_at(s, file, l)?.clone();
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
    let area = area.build(k).key(NOTE_FIELD).w_full();
    look::boxed(k, vec![area, look::line_of(vec![save, cancel])])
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
    let callers = if r.total_callers == 0 {
        i.t("br-no-callers")
    } else {
        i.ta("br-callers", &[("n", r.total_callers.into())])
    };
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
        list,
    ];
    all.extend(act(s, k, "changes-audit", false));
    all
}
