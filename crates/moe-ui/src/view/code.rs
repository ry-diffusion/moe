//! The page of the code, laid out as people know it from an editor (MOE-1505): the files at the left, the ones that are open over the text, a
//! conversation at the right and one line under it all.

use std::borrow::Cow;
use std::cell::RefCell;

use moe_core::merge::Keep;
use moe_i18n::{I18n, Lang};
use moe_kit::beside::banner;
use moe_kit::board::{chip, notice};
use moe_kit::button::{button, quiet, quiet_icon, turn_icon};
use moe_kit::code::{self as look, Mark, Somebody, There, foot, small};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::controls::{Tone, search};
use moe_kit::nav::Room;
use moe_kit::{
    CODE_BOTH_W, CODE_SIDE_W, CODE_TALK_W, IC_SM, ISSUE_WORDS, ROW_LIST, SP_1, SP_2, SP_3, SP_4,
    SP_5, Width, bar_h, icons, panel, width,
};
use moe_proto::{FileMark, ProjectFiles, Worktree};
use rune::{El, GrowthSpec, Key, KeyEvent, ScrollSpec, Tx, col, row, text};
use rune_kit::diff::{DiffLabel, LineKind};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use super::conversation::{Float, aside, bar_of, framed};
use super::project::of_read;
use super::session::{Ask, question};
use super::sidebar::opens;
use crate::app::{State, Surface};
use crate::cards::Card;
use crate::code::{self, AT, Follows, SCROLL, Who};
use crate::columns::Place;
use crate::files::{self, Line, Shelf};
use crate::model::Read;
use crate::project;
use crate::tabs;

pub(super) fn page(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    of: &str,
    float: Float,
    window: (f32, f32),
) -> El {
    let i = &s.i18n;
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let phone = width(k) == Width::Compact;
    let path = s.files.path.as_deref();
    let mut said = vec![
        words(project::name(s, of), k.c.text_muted).shrink(),
        words("/".into(), k.c.text_faint),
        words(i.t("shelf-source"), k.c.text_base),
    ];
    if let Some(path) = path.filter(|_| phone) {
        said.push(words("/".into(), k.c.text_faint));
        said.push(words(files::title(path), k.c.text_base).shrink());
    }
    let talks = i.t(if s.code.talk {
        "code-talk-close"
    } else {
        "code-talk"
    });
    let talk = IconButton::new(&icons::CHAT_CIRCLE)
        .label(talks.clone())
        .on_press(|s: &mut State, tx: &mut Tx| code::talk(s, tx.clock()));
    let talk = quiet_icon(k, "code-talk", talk).help(talks);
    let shut = i.t("act-close");
    let close = IconButton::new(&icons::X)
        .label(shut.clone())
        .on_press(|s: &mut State| s.files = files::Files::default());
    let close = quiet_icon(k, "files-close", close).help(shut);
    // In a tab the X is the one of the tab, and an arrow goes back.
    let close = (!phone && !tabs::has_tabs(s)).then_some(close);
    let ends = std::iter::once(talk).chain(close);
    let bar = bar_of(s, k, layer, said, ends.collect());

    let room = crate::panel::area(s, window).0;
    let least = ISSUE_WORDS + ISSUE_WORDS;
    let has = |wide: f32| room >= wide;
    let (all, file, beside) = match (phone, s.code.talk) {
        // One at a time: a press goes to the next one, and the way back is the arrow.
        (true, true) => (false, false, true),
        (true, false) => (path.is_none(), path.is_some(), false),
        (false, true) => {
            let three = has(CODE_SIDE_W + least + CODE_TALK_W);
            (three, has(least + CODE_TALK_W), true)
        }
        (false, false) if has(CODE_SIDE_W + least) => (true, true, false),
        (false, false) => (path.is_none(), path.is_some(), false),
    };
    let mut wide = room;
    for (_, w) in [(all, CODE_SIDE_W), (beside, CODE_TALK_W)]
        .into_iter()
        .filter(|p| p.0)
    {
        wide -= w;
    }
    s.code.wide.set(wide >= CODE_BOTH_W);
    let alone = [all, file, beside].into_iter().filter(|is| *is).count() == 1;
    let sized = |e: El, wide: f32| if alone { e.grow(1.0) } else { e.w(wide) };
    let all = all.then(|| sized(side(s, k, of), CODE_SIDE_W));
    let file = file.then(|| middle(s, k, of));
    let beside = beside.then(|| {
        let mut k = k.clone();
        k.set_ext(Room(if alone { room } else { CODE_TALK_W }));
        sized(aside(s, &k, layer, float), CODE_TALK_W)
    });
    let columns = row().w_full().grow(1.0).min_h(0.0);
    let beside = beside.map(|e| if alone { e } else { look::beside(k, e) });
    let columns = columns.children(all).children(file).children(beside);
    let inside = col().w_full().grow(1.0).min_h(0.0).child(columns);
    let inside = inside.children((!phone).then(|| under(s, k, of)));
    framed(s, k, "files", bar, inside)
}

/// The copy that is looked at, as `ListWorktrees` has it.
fn copy_of(s: &State) -> Option<&Worktree> {
    let mut all = s.model.sheets.trees.shown()?.worktrees.iter();
    all.find(|t| match &s.code.copy {
        Some(name) => t.name == *name,
        None => t.main,
    })
}

/// The issue whose branch this copy is on.
fn card_of<'a>(s: &'a State, of: &str, t: &Worktree) -> Option<&'a Card> {
    let mut all = s.model.cards.shown()?.values();
    all.find(|c| c.project == of && c.branch.is_some() && c.branch == t.branch)
}

/// Who is at work and in which file: a press goes there and stays with them, and another lets them go.
fn people(s: &State, k: &Kit, all: &[Who]) -> Option<El> {
    let i = &s.i18n;
    let one = |w: &Who| {
        let on = s.code.follows == Follows::One(w.id.clone());
        let name = w.at.path.rsplit('/').next().unwrap_or(&w.at.path);
        let place = match w.at.from {
            0 => name.to_string(),
            line => format!("{name}:{line}"),
        };
        let help = if on {
            "code-follow-stop"
        } else {
            "code-follow"
        };
        let help = i.ta(help, &[("name", w.name.as_str().into())]);
        let who = w.clone();
        look::person(k, &somebody(w), place, on)
            .help(format!("{help} · {}", w.at.path))
            .on_press(move |s: &mut State, tx: &mut Tx| match on {
                true => s.code.follows = Follows::Nobody,
                false => code::go(s, tx.clock(), who.clone()),
            })
    };
    // The words for who is followed. Of nobody in particular, it is the last edit of all.
    let name = match &s.code.follows {
        Follows::Nobody => i.t("code-follow-everyone"),
        Follows::Everybody => i.t("code-following-all"),
        Follows::One(id) => {
            let name = all.iter().find(|w| w.id == *id).map(|w| w.name.as_str());
            i.ta(
                "code-following",
                &[("name", name.unwrap_or_default().into())],
            )
        }
    };
    let on = s.code.follows != Follows::Nobody;
    let turn = moe_kit::button::small(k, "code-follow", name, |b| {
        let b = if on {
            b
        } else {
            b.variant(ButtonVariant::GhostMuted)
        };
        b.on_press(move |s: &mut State, tx: &mut Tx| match on {
            true => s.code.follows = Follows::Nobody,
            false => code::go_with_all(s, tx.clock()),
        })
    });
    let turn = turn.a11y_selected(on);
    let there = on || !all.is_empty();
    there.then(|| {
        let all = std::iter::once(turn).chain(all.iter().map(one)).collect();
        look::people(i.t("code-people"), all)
    })
}

fn somebody(w: &Who) -> Somebody {
    Somebody {
        key: w.id.clone(),
        n: w.n,
        name: w.name.clone(),
    }
}

/// Whose copy it is: the one who works on it by name, with the issue.
fn name_of(s: &State, of: &str, t: &Worktree) -> String {
    if t.main {
        return s.i18n.t("code-copy-own");
    }
    let Some(c) = card_of(s, of, t) else {
        return t.branch.clone().unwrap_or_else(|| t.name.clone());
    };
    let who = c.persona.as_ref().map(|p| format!("{} · ", p.name));
    format!("{}{} · {}", who.unwrap_or_default(), c.code, c.title)
}

/// The files, or the copies while one is chosen.
fn side(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let name = copy_of(s).map_or_else(|| i.t("code-copy-own"), |t| name_of(s, of, t));
    let turn = if s.code.picks {
        &icons::CARET_DOWN
    } else {
        &icons::CARET_RIGHT
    };
    // The list may have no room for all of it.
    let help = format!("{name} · {}", i.t("code-copy-pick"));
    let copy = ListRow {
        title: name,
        icon: Some(turn),
        ..ListRow::default()
    };
    let copy = list_row(k, "copies", "code-copy", copy)
        .expanded(s.code.picks)
        .help(help)
        .on_press(|s: &mut State| s.code.picks = !s.code.picks);
    let inside = if s.code.picks {
        let words = ("trees-failed", "files-wait");
        let asked = Some(&s.model.sheets.trees);
        of_read(s, k, asked, words, Read::Trees(of.into()), |all| {
            // The project's own is the way back from any of them.
            let (own, others): (Vec<_>, Vec<_>) = all.worktrees.iter().partition(|t| t.main);
            let all = own.into_iter().chain(others);
            let all = all.map(|t| copy_line(s, k, of, t));
            col().w_full().gap(SP_2).children(all)
        })
    } else {
        let words = ("files-failed", "files-wait");
        let read = Read::Files(of.into(), s.code.copy.clone());
        let asked = Some(&s.model.sheets.files);
        of_read(s, k, asked, words, read, |all| list(s, k, all))
    };
    let page = col()
        .h_full()
        .min_h(0.0)
        .px(SP_2)
        .pt(bar_h(k) + SP_2)
        .scroll_margin(bar_h(k))
        .pb(SP_2)
        .gap(SP_2)
        .scroll(ScrollSpec::default())
        .child(copy)
        // Beside the file they are over it; with one at a time, here.
        .children(
            (width(k) == Width::Compact)
                .then(|| people(s, k, &code::who(s)))
                .flatten(),
        )
        .child(inside);
    tabs::scrolls(s, "files-list", page)
}

/// A copy of the project with what was done there last.
fn copy_line(s: &State, k: &Kit, of: &str, t: &Worktree) -> El {
    let i = &s.i18n;
    let last = format!("{} · {}", super::project::ago(s, t.at), t.said);
    let what = match card_of(s, of, t) {
        Some(c) => (super::board::lane_name(s, c.lane), Tone::Accent),
        None if t.main => (i.t("tree-main"), Tone::Success),
        None => (i.t("tree-loose"), Tone::Neutral),
    };
    let to = (!t.main).then(|| t.name.clone());
    let (key, end) = (format!("tree-{}", t.name), chip(k, None, what.0, what.1));
    notice(k, &key, name_of(s, of, t), last, end)
        .a11y_selected(to == s.code.copy)
        .on_press(move |s: &mut State, tx: &mut Tx| code::choose(s, tx.clock(), to.clone()))
}

fn list(s: &State, k: &Kit, all: &ProjectFiles) -> El {
    let i = &s.i18n;
    let find = TextInput::new(&s.files.query).on_edit(|s: &mut State| &mut s.files.query);
    let find = search(k, "files-search", i.t("files-search"), find);
    let words = &s.files.query.text;
    let looks = !words.trim().is_empty();
    let lines = if looks {
        let found = files::lines(&all.files, Shelf::Source, "", words).into_iter();
        found.map(|l| (0, l)).collect()
    } else {
        code::tree(&all.files, &s.code.folders)
    };
    let none = lines.is_empty().then(|| {
        let id = if looks { "files-none" } else { "files-nothing" };
        let said = text(i.t(id)).font(k.ty.small).color(k.c.text_faint);
        row().key("files-none").px(SP_2).child(said.wrap())
    });
    let mut who = code::who(s);
    who.retain(|w| w.at.copy == s.code.copy);
    let at: Vec<_> = who.iter().map(|w| (w.n, w.at.path.clone())).collect();
    let version = (
        (words.clone(), s.files.path.clone(), s.code.copy.clone(), at),
        (lines.len(), all.changed.len(), s.code.folders.len()),
    );
    let (keys, kit, count) = (lines.clone(), k.clone(), lines.len());
    let rows = col()
        .role("tree")
        .label(i.t("shelf-source"))
        .focus_group()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_LIST,
            move |_: &State, n| Cow::Owned(key(&keys[n].1)),
            move |s: &State, n| line(s, &kit, &lines[n], looks, &who),
        )
        .virtual_rows_version(version);
    let page = col().w_full().gap(SP_2).child(find);
    page.children(none).child(rows)
}

fn key(l: &Line) -> String {
    match l {
        Line::Folder(path, _) => format!("folder-in-{path}"),
        Line::File(path) => format!("file-in-{path}"),
    }
}

fn mark(is: FileMark) -> (Mark, &'static str) {
    match is {
        FileMark::New => (Mark::New, "code-new"),
        FileMark::Changed => (Mark::Changed, "code-changed"),
        FileMark::Gone => (Mark::Gone, "code-gone"),
    }
}

/// What happened to it, or to something in it: they are in order, so what is in a folder is together.
fn mark_of(s: &State, k: &Kit, l: &Line) -> Option<FileMark> {
    let all = &s.tab(k).sheets.files.shown()?.changed;
    match l {
        Line::File(path) => {
            let at = all.binary_search_by(|c| c.0.as_str().cmp(path)).ok()?;
            Some(all[at].1)
        }
        Line::Folder(path, _) => {
            let inside = format!("{path}/");
            let at = all.partition_point(|c| c.0 < inside);
            let there = all.get(at).is_some_and(|c| c.0.starts_with(&inside));
            there.then_some(FileMark::Changed)
        }
    }
}

/// `whole`: among the ones that were found, a file says where it is.
fn line(s: &State, k: &Kit, (deep, l): &(u8, Line), whole: bool, who: &[Who]) -> El {
    let (is, here) = (mark_of(s, k, l).map(mark), s.tab(k));
    let dot = is.map(|m| m.0.ink(k));
    let (path, row) = match l {
        Line::Folder(path, _) => {
            let open = here.code.folders.contains(path);
            let look = ListRow {
                title: path.rsplit('/').next().unwrap_or(path).to_string(),
                icon: Some(if open {
                    &icons::CARET_DOWN
                } else {
                    &icons::CARET_RIGHT
                }),
                dot,
                ..ListRow::default()
            };
            let to = path.clone();
            let row = list_row(k, "files", &key(l), look).expanded(open);
            let row = row.on_press(move |s: &mut State| {
                if !s.code.folders.remove(&to) {
                    s.code.folders.insert(to.clone());
                }
            });
            (path, row)
        }
        Line::File(path) => {
            let look = ListRow {
                title: path.rsplit('/').next().unwrap_or(path).to_string(),
                detail: whole.then(|| path.clone()),
                icon: Some(&icons::FILE_TEXT),
                selected: here.files.path.as_ref() == Some(path),
                dot,
                ..ListRow::default()
            };
            let to = path.clone();
            let row = list_row(k, "files", &key(l), look);
            let row = row.on_press(move |s: &mut State, tx: &mut Tx| {
                files::read(s, tx.clock(), to.clone());
            });
            let of = here.of.map(String::from);
            let row = of.into_iter().fold(row, |row, of| {
                opens(row, Place::File(Shelf::Source, path.clone(), of), key(l))
            });
            (path, row)
        }
    };
    let help = match is {
        Some((_, what)) => format!("{path} · {}", s.i18n.t(what)),
        None => path.clone(),
    };
    // A folder says who is in it while it is closed: open, their file does.
    let inside = |w: &&Who| match l {
        Line::File(path) => w.at.path == *path,
        Line::Folder(path, _) => {
            let under = w.at.path.strip_prefix(path.as_str());
            under.is_some_and(|p| p.starts_with('/')) && !here.code.folders.contains(path)
        }
    };
    let there: Vec<_> = who.iter().filter(inside).collect();
    let names = there.iter().map(|w| format!(" · {}", w.name));
    let help = std::iter::once(help).chain(names).collect::<String>();
    let dots = look::dots(there.iter().map(|w| w.n));
    look::inside(row.child(dots), *deep).help(help)
}

/// The files that are open, and the one on the screen.
fn middle(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let path = s.files.path.as_deref();
    let tab = |open: &String| {
        let on = path == Some(open);
        let name = open.rsplit('/').next().unwrap_or(open).to_string();
        let to = open.clone();
        // A dot as in any editor, and in words where there is room for them.
        let (shown, help) = if code::is_unsaved(s, open) {
            let help = format!("{open} · {}", i.t("code-unsaved"));
            (format!("{name} •"), help)
        } else {
            (name.clone(), open.clone())
        };
        let tab = panel::tab(k, &format!("code-tab-{open}"), None, shown, on);
        let tab = tab.help(help);
        let tab = tab.on_press(move |s: &mut State, tx: &mut Tx| {
            files::read(s, tx.clock(), to.clone());
        });
        // The others are closed from the screen too, one press later.
        let close = on.then(|| {
            let (to, name) = (
                open.clone(),
                i.ta("code-tab-close", &[("name", name.into())]),
            );
            let look = IconButton::new(&icons::X).label(name.clone());
            let look = look.on_press(move |s: &mut State, tx: &mut Tx| {
                code::leave(s, tx.clock(), &to);
            });
            quiet_icon(k, "code-tab-close", look).help(name)
        });
        row().items_center().child(tab).children(close)
    };
    let tabs = (width(k) != Width::Compact && !s.code.tabs.is_empty()).then(|| {
        let all = s.code.tabs.iter().map(tab).collect();
        panel::tabs("code-tabs", i.t("code-tabs"), all).px(SP_2)
    });
    let phone = width(k) == Width::Compact;
    let who = (!phone).then(|| people(s, k, &code::who(s))).flatten();
    let way = (path.is_some() || who.is_some()).then(|| {
        let said = path.unwrap_or_default().replace('/', " › ");
        let said = look::way(k, said);
        let line = row().key("code-way").w_full().px(SP_3).py(SP_1).gap(SP_3);
        let find = code::has_text(s).then(|| {
            let name = i.t("code-find");
            let look = IconButton::new(&icons::MAGNIFYING_GLASS).label(name.clone());
            quiet_icon(k, "code-find", look.on_press(code::find)).help(name)
        });
        let compare = code::can_compare(s).then(|| {
            let (on, name) = (code::compares(s), i.t("code-compare"));
            let look = IconButton::new(&icons::COLUMNS).label(name.clone());
            let look = look.on_press(|s: &mut State| s.code.compare = !s.code.compare);
            turn_icon(k, "code-compare", look, on).help(name)
        });
        let raw = path
            .filter(|p| p.ends_with(".md") && s.code.has(p))
            .map(|_| {
                let (on, name) = (s.code.raw, i.t("code-raw"));
                let look = IconButton::new(&icons::PENCIL_SIMPLE).label(name.clone());
                let look = look.on_press(|s: &mut State| s.code.raw = !s.code.raw);
                turn_icon(k, "code-raw", look, on).help(name)
            });
        let save = code::can_save(s).then(|| {
            moe_kit::button::small(k, "code-save", i.t("act-code-save"), |b| {
                b.on_press(|s: &mut State, tx: &mut Tx| code::save(s, tx.clock()))
            })
        });
        // There is no line under the page there.
        let ask = phone.then(|| ask(s, k)).flatten();
        let ends = [who, ask, save, raw, compare, find].into_iter().flatten();
        line.items_center().child(said).children(ends)
    });
    let body = path.map_or_else(
        || {
            let waits = s.code.follows == Follows::Everybody;
            let (name, why) = match waits {
                true => ("code-following-all", "code-following-waits"),
                false => ("files-pick", "shelf-source-about"),
            };
            let why = text(i.t(why)).font(k.ty.small);
            let why = why.color(k.c.text_faint).wrap().align(rune::Align::Center);
            let follow = (!waits).then(|| {
                let look = Button::new(i.t("code-follow-all"))
                    .on_press(|s: &mut State, tx: &mut Tx| code::go_with_all(s, tx.clock()));
                button(k, "code-follow-all", look)
            });
            let under = col().items_center().gap(SP_4).child(why).children(follow);
            let icon = &icons::FILE_TEXT;
            let pick = empty(k, "files-pick", icon, i.t(name), Some(under));
            col().grow(1.0).justify_center().child(pick)
        },
        |path| shown(s, k, of, path),
    );
    col()
        .key("files-file")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .pt(bar_h(k) + SP_1)
        .children(tabs)
        .children(super::symbols::back(s, k).map(|b| b.px(SP_2)))
        .children(way)
        .child(body)
}

/// What the comparison says, in our words. What it can say of several files is not here: there is one.
fn diff_words(lang: Lang, l: DiffLabel<'_>) -> Option<String> {
    thread_local! {
        // The comparison asks for its words with no state in the hand, and one of these is read from a file.
        static WORDS: RefCell<Option<I18n>> = const { RefCell::new(None) };
    }
    WORDS.with_borrow_mut(|i| {
        let i = match i.take_if(|i| i.lang == lang) {
            Some(same) => i.insert(same),
            None => i.insert(I18n::new(lang)),
        };
        diff_word(i, l)
    })
}

fn diff_word(i: &I18n, l: DiffLabel<'_>) -> Option<String> {
    let n = |key: &str, n: u32| Some(i.ta(key, &[("n", n.into())]));
    match l {
        DiffLabel::List => Some(i.t("code-compare")),
        DiffLabel::Line { kind, number, text } => {
            let key = match kind {
                LineKind::Added => "code-diff-added",
                LineKind::Removed => "code-diff-gone",
                LineKind::Context => "code-diff-same",
            };
            Some(i.ta(key, &[("n", number.into()), ("text", text.into())]))
        }
        DiffLabel::NoNewlineAtEndOfFile => Some(i.t("code-diff-no-end")),
        DiffLabel::UnchangedLines(all) | DiffLabel::UnmodifiedLines(all) => {
            n("code-diff-equal", all)
        }
        DiffLabel::ShowHiddenLines(all)
        | DiffLabel::ShowMoreLinesAbove(all)
        | DiffLabel::ShowMoreLinesBelow(all)
        | DiffLabel::ShowAllLines(all) => n("code-diff-show", all),
        _ => None,
    }
}

/// The search in the file, over its text.
fn find_bar(s: &State, k: &Kit) -> Option<El> {
    let find = s.code.find.as_ref().filter(|_| code::has_text(s))?;
    let i = &s.i18n;
    let words = i.t("code-find");
    let field = TextInput::new(&find.words)
        .label(words.clone())
        .placeholder(words)
        .plain()
        .width(None)
        .on_edit(|s: &mut State| &mut s.code.find.get_or_insert_default().words)
        .on_change(code::look)
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            match ev.key {
                Key::Enter => code::step(s, tx, !ev.mods.shift),
                Key::Escape => code::shut_find(s, tx),
                _ => return false,
            }
            true
        })
        .build(k)
        .w_full();
    let end = |key: &str, name: &str, drawn, press: fn(&mut State, &mut Tx)| {
        let name = i.t(name);
        let b = IconButton::new(drawn).label(name.clone()).on_press(press);
        quiet_icon(k, key, b).size(SP_5, SP_5).help(name)
    };
    let ends = vec![
        end(
            "code-find-before",
            "find-before",
            &icons::ARROW_UP,
            |s, tx| code::step(s, tx, false),
        ),
        end(
            "code-find-next",
            "find-next",
            &icons::ARROW_DOWN,
            |s, tx| code::step(s, tx, true),
        ),
        end("code-find-close", "act-close", &icons::X, code::shut_find),
    ];
    let n = find.all.len();
    let place = if n > 0 { find.at + 1 } else { 0 };
    let field = row().key(code::FIND).w_full().child(field);
    let count = format!("{place} / {n}");
    Some(look::find_line(k, field, count, ends))
}

fn shown(s: &State, k: &Kit, of: &str, path: &str) -> El {
    let place = (s.code.copy.clone(), path.to_string());
    let asked = s.model.sheets.file.as_ref().filter(|f| f.0 == place);
    let read = Read::Source(of.into(), s.code.copy.clone(), path.into());
    let words = ("file-failed", "file-wait");
    let page = of_read(s, k, asked.map(|f| &f.1), words, read, |all| {
        let compared = || {
            let (lang, kit) = (s.i18n.lang, k.clone());
            let words = move |l: DiffLabel<'_>| diff_words(lang, l);
            look::compare(
                k,
                s,
                words,
                move |s: &State| &s.tab(&kit).code.diff,
                |s: &mut State| &mut s.code.diff,
            )
        };
        if s.code.has(path) && s.code.clash.is_some() {
            return compared();
        }
        // A document is read as its words, as on the pages of the documents.
        if path.ends_with(".md") && !(s.code.raw && s.code.has(path)) {
            // With what the person wrote in it, also before it is saved.
            let here = s.code.has(path).then_some(&s.code.text.text);
            let said = super::files::document(k, path, here.unwrap_or(&all.text));
            let page = col().w_full().grow(1.0).min_h(0.0);
            let page = page.px(SP_5).pb(SP_4).scroll(ScrollSpec::default());
            return tabs::scrolls(s, &format!("code-page-{path}"), page.child(said));
        }
        if !s.code.has(path) {
            return col();
        }
        if code::compares(s) {
            return compared();
        }
        let line = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
        let marks = all.changed.iter();
        let marks = marks.map(|(from, to, is)| (line(*from), line(*to), mark(*is).0));
        let key = (format!("code-of-{path}"), files::title(path));
        let who = code::who(s).into_iter();
        // In the project's own file they are all seen, wherever each one works.
        // shortcut: at the number the line has in that copy, until the two texts are put side by side for it.
        let own = s.code.copy.is_none();
        let who = who.filter(|w| w.at.path == path && w.at.from > 0);
        let who = who.filter(|w| own || w.at.copy == s.code.copy);
        let away = s.i18n.t("code-away");
        let who = who.map(|w| There {
            away: w.at.copy != s.code.copy,
            who: if w.at.copy == s.code.copy {
                somebody(&w)
            } else {
                Somebody {
                    name: format!("{} · {away}", w.name),
                    ..somebody(&w)
                }
            },
            lines: (line(w.at.from), line(w.at.to)),
            wrote: w.at.wrote,
        });
        let find = s.code.find.as_ref();
        let found = find.into_iter().flat_map(|f| {
            let long = f.words.text.len();
            let one = move |(n, at): (usize, &usize)| (*at, at + long, n == f.at);
            f.all.iter().enumerate().map(one)
        });
        let scrolls = tabs::part(s, SCROLL);
        let page = look::file(
            k,
            (&key.0, &scrolls, AT),
            (key.1, path),
            (&s.code.text, &s.code.folds, found),
            marks,
            &who.collect::<Vec<_>>(),
            (|s: &mut State| &mut s.code.text, code::fold, code::typed),
        );
        // Who scrolls looks at something else.
        tabs::scrolls(s, SCROLL, page).on_wheel(|s: &mut State, _, _| {
            s.code.follows = Follows::Nobody;
            false
        })
    });
    let page = page.grow(1.0).min_h(0.0);
    let all = col().w_full().grow(1.0).min_h(0.0);
    all.children(find_bar(s, k))
        .children(clash(s, k))
        .child(page)
}

/// Somebody else changed the lines the person was changing: whose stay.
fn clash(s: &State, k: &Kit) -> Option<El> {
    let i = &s.i18n;
    s.code.clash.as_ref()?;
    let one = |key: &str, keep| {
        moe_kit::button::small(k, key, i.t(key), |b| {
            b.on_press(move |s: &mut State, tx: &mut Tx| code::settle(s, tx.clock(), keep))
        })
    };
    let ends = vec![
        one("code-keep-mine", Keep::Mine),
        one("code-keep-theirs", Keep::Theirs),
        one("code-keep-both", Keep::Both),
    ];
    let why = Some(i.t("code-clash-why"));
    let said = banner(k, i.t("code-clash"), why, k.c.warning.fg, ends);
    Some(row().w_full().px(SP_3).py(SP_1).child(said))
}

/// Before a tab closes with something in it that was not saved.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let path = s.code.shutting.as_deref();
    let name = path.and_then(|p| p.rsplit('/').next()).unwrap_or_default();
    let ask = Ask {
        surface: Surface::CodeShut,
        key: "code-shut",
        title: i.ta("ask-code-shut", &[("name", name.into())]),
        lost: i.t("ask-code-shut-lost"),
        yes: i.t("ask-code-shut-yes"),
        act: |s, tx| code::drop_it(s, tx.clock()),
        danger: true,
    };
    let back = "code-tab-close".into();
    question(s, k, layer, window, ask, path.is_some(), back);
}

/// Asks about the lines that are selected, while some are.
fn ask(s: &State, k: &Kit) -> Option<El> {
    let (from, to) = code::selected(s)?;
    let of = copy_of(s).filter(|t| !t.main);
    let of = of.and_then(|t| t.branch.clone());
    let args = [
        ("n", (to - from + 1).into()),
        ("from", from.into()),
        ("to", to.into()),
    ];
    let words = s.i18n.ta("code-ask", &args);
    Some(moe_kit::button::small(k, "code-ask", words, |b| {
        b.on_press(move |s: &mut State, tx: &mut Tx| {
            code::ask(s, tx.clock(), of.as_deref());
            super::composer::focus_box(s, tx);
        })
    }))
}

/// One line under it all: the branch, the issue, how many files changed, who is at work and where the caret is.
fn under(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let copy = copy_of(s);
    let branch = copy.and_then(|t| t.branch.clone());
    let branch = branch.map(|b| {
        let mark = rune::icon(&icons::GIT_BRANCH, IC_SM).color(k.c.icon_muted);
        row()
            .min_w(0.0)
            .shrink()
            .gap(SP_1)
            .items_center()
            .child(mark)
            .child(small(k, b))
    });
    let card = copy.and_then(|t| card_of(s, of, t)).map(|c| {
        let id = c.id;
        let look = Button::new(c.code.clone())
            .on_press(move |s: &mut State| s.surface = Some(Surface::Card(id)));
        quiet(k, "code-card", look).help(c.title.clone())
    });
    let changed = s.model.sheets.files.shown().map_or(0, |f| f.changed.len());
    let changed = (changed > 0).then(|| small(k, i.ta("code-files", &[("n", changed.into())])));
    let grouped = s.model.grouped();
    let here = s.model.listed().iter();
    let works =
        here.filter(|t| crate::tree::running(t) && crate::tree::project_of(t, grouped) == of);
    let works = small(k, i.ta("code-works", &[("n", works.count().into())]));
    let path = s.files.path.as_deref();
    let caret = path
        .filter(|_| code::has_text(s) && !code::compares(s))
        .map(|_| {
            let (line, letter) = code::caret(&s.code.text);
            small(
                k,
                i.ta(
                    "code-caret",
                    &[("line", line.into()), ("letter", letter.into())],
                ),
            )
        });
    let start = [branch, card, changed].into_iter().flatten();
    let gap = row().grow(1.0);
    let end = [ask(s, k), Some(works), caret].into_iter().flatten();
    let all = start.chain([gap]).chain(end).collect();
    foot(i.t("code-foot"), all)
}
