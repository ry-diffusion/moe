//! A shelf of the project's files: the folder that is walked, and the file that is open beside it.

use std::borrow::Cow;

use moe_core::McpServer;
use moe_kit::board::{chip, notice};
use moe_kit::button::{quiet, quiet_icon};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::controls::{Tone, search};
use moe_kit::feedback::loading;
use moe_kit::talk::said;
use moe_kit::{
    IC_SM, ISSUE_SIDE, ISSUE_WORDS, ROW_LIST, SP_2, SP_4, SP_5, TALK_W, Width, bar_h, icons, width,
};
use moe_proto::ProjectFiles;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, IconButton, Kit, Markdown, TextInput};

use super::conversation::{bar_of, framed};
use super::failure;
use super::project::of_read;
use crate::app::State;
use crate::files::{self, Line, Shelf};
use crate::model::{Event, Read};
use crate::project;
use crate::tabs;

/// More lines than this of one file are not drawn.
const LINES: usize = 2_000;

pub(super) fn page(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    (of, shelf): (&str, Shelf),
    window: (f32, f32),
) -> El {
    let i = &s.i18n;
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let name = i.t(&format!("shelf-{}", shelf.slug()));
    let mut said = vec![
        words(project::name(s, of), k.c.text_muted).shrink(),
        words("/".into(), k.c.text_faint),
        words(name, k.c.text_base),
    ];
    if let Some(path) = &s.files.path {
        let open = match shelf {
            Shelf::Symbols => super::symbols::title(s, path),
            _ => files::title(path),
        };
        said.push(words("/".into(), k.c.text_faint));
        said.push(words(open, k.c.text_base).shrink());
    }
    let shut = i.t("act-close");
    let close = IconButton::new(&icons::X)
        .label(shut.clone())
        .on_press(|s: &mut State| {
            // It closes what is open, however the person came to it: the way back is another button.
            s.files.from = None;
            files::leave(s);
        });
    let close = quiet_icon(k, "files-close", close).help(shut);
    // In a tab the X is the one of the tab, and an arrow goes back.
    let close = (width(k) != Width::Compact && !tabs::has_tabs(s)).then_some(close);
    let bar = bar_of(s, k, layer, said, close.into_iter().collect());
    let alone = match shelf {
        Shelf::Servers => Some(servers(s, k, of)),
        Shelf::Symbols => super::symbols::before(s, k, of),
        Shelf::Overview => Some(super::overview::page(s, k, of)),
        _ => None,
    };
    if let Some(all) = alone {
        let column = col().w_full().max_w(TALK_W).child(all);
        let page = col()
            .w_full()
            .px(SP_5)
            .pt(bar_h(k) + SP_2)
            .scroll_margin(bar_h(k))
            .pb(SP_4)
            .items_center()
            .child(column);
        let page = page.grow(1.0).min_h(0.0).scroll(ScrollSpec::default());
        return framed(s, k, "files", bar, tabs::scrolls(s, "files-alone", page));
    }
    let names = shelf == Shelf::Symbols;
    let both = crate::panel::area(s, window).0 >= ISSUE_SIDE + ISSUE_WORDS + ISSUE_WORDS;
    // The diary is beside what it is looked for by, or under it.
    let told = shelf == Shelf::Logbook && s.files.path.is_none();
    let asked = Some(&s.model.sheets.files);
    let read = Read::Files(of.into(), None);
    let list = if names {
        super::symbols::list(s, k, of)
    } else if shelf == Shelf::Logbook {
        let days = (told && !both).then(|| super::diary::days(s, k, of));
        let all = col()
            .w_full()
            .gap(SP_4)
            .child(super::diary::filters(s, k, of));
        all.children(days)
    } else {
        of_read(s, k, asked, ("files-failed", "files-wait"), read, |all| {
            list(s, k, shelf, all)
        })
    };
    let scrolls = |key: &str, e: El| {
        let e = e.h_full().min_h(0.0).scroll(ScrollSpec::default());
        tabs::scrolls(s, key, e)
    };
    let list = scrolls(
        "files-list",
        col()
            .px(SP_2)
            .pt(bar_h(k) + SP_2)
            .scroll_margin(bar_h(k))
            .pb(SP_2)
            .child(list),
    );
    let file = s.files.path.as_deref().map(|path| match names {
        true => super::symbols::symbol(s, k, of, path),
        false => file(s, k, of, path),
    });
    let file = file.or_else(|| (told && both).then(|| super::diary::days(s, k, of)));
    let file = file.map(|e| {
        let back = super::symbols::back(s, k);
        let column = col().w_full().max_w(TALK_W).gap(SP_2);
        let column = column.children(back).child(e);
        let page = col().grow(1.0).shrink().min_w(0.0).px(SP_5);
        let page = page.pt(bar_h(k) + SP_2).scroll_margin(bar_h(k)).pb(SP_4);
        // Who uses a symbol is read beside the names, and not in the middle of a wide window.
        let page = if names {
            page.items_start()
        } else {
            page.items_center()
        };
        scrolls("files-file", page.child(column))
    });
    let inside = match (both, file) {
        (true, file) => {
            let list = list.w(ISSUE_SIDE);
            let none = || {
                if names {
                    let pick = super::symbols::nothing(s, k);
                    return col().grow(1.0).h_full().justify_center().child(pick);
                }
                let all = asked.and_then(|f| f.load.shown());
                let there = all.is_none_or(|all| {
                    let mut all = all.files.iter();
                    all.any(|f| f.starts_with(shelf.folder()))
                });
                let why = i.t(&format!("shelf-{}-about", shelf.slug()));
                let why = text(why).font(k.ty.small).color(k.c.text_faint);
                let why = why.wrap().align(rune::Align::Center);
                let pick = empty(
                    k,
                    "files-pick",
                    &icons::FILE_TEXT,
                    i.t(if there { "files-pick" } else { "files-nothing" }),
                    Some(why),
                );
                col().grow(1.0).h_full().justify_center().child(pick)
            };
            row().child(list).child(file.unwrap_or_else(none))
        }
        (false, Some(file)) => row().child(file),
        (false, None) => row().child(list.grow(1.0)),
    };
    framed(s, k, "files", bar, inside.w_full().grow(1.0).min_h(0.0))
}

/// Each server with how it is, the ones that need something first. A press goes to the conversation that says so.
fn servers(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let none = |name: &str| {
        let why = text(i.t("shelf-mcp-about")).font(k.ty.small);
        let why = why.color(k.c.text_faint).wrap();
        let why = Some(why.align(rune::Align::Center));
        empty(k, "servers-none", &icons::WRENCH, i.t(name), why)
    };
    let Some(talk) = files::last_talk(s, of) else {
        return none("servers-none");
    };
    let read = s.model.digests.get(&talk.session_id);
    if let Some(why) = read.and_then(|r| r.error()) {
        let read = Read::Digest(talk.session_id.clone());
        return failure(s, k, "sheet-failed", "servers-failed", why, read);
    }
    let Some(told) = read.and_then(|r| r.shown()) else {
        return loading(k).key("sheet-loading");
    };
    let mut all: Vec<_> = told.connectors.iter().collect();
    if all.is_empty() {
        return none("servers-none");
    }
    let state = |m: &McpServer| match m.status.as_str() {
        "needs-auth" => (0, "mcp-needs-auth", Tone::Warning),
        "failed" => (1, "mcp-failed", Tone::Danger),
        "connected" => (3, "mcp-connected", Tone::Success),
        "disabled" => (4, "mcp-disabled", Tone::Neutral),
        _ => (2, "mcp-pending", Tone::Neutral),
    };
    all.sort_by_key(|m| state(m).0);
    let line = |m: &McpServer| {
        // "plugin:linear:linear" is "linear" for people.
        let name = m.name.rsplit(':').next().unwrap_or(&m.name).to_string();
        let (_, said, tone) = state(m);
        let why = m.error.clone().unwrap_or_default();
        let (key, to) = (format!("server-{}", m.name), talk.session_id.clone());
        let look = notice(k, &key, name, why, chip(k, None, i.t(said), tone));
        look.on_press(move |s: &mut State, tx: &mut Tx| {
            s.files.shelf = None;
            s.send(tx.clock(), Event::Open(to.clone()));
        })
    };
    let from = i.ta("servers-from", &[("title", talk.title.as_str().into())]);
    let from = text(from).font(k.ty.small).color(k.c.text_faint);
    let lines = col().w_full().gap(SP_2).children(all.into_iter().map(line));
    lines.child(from.wrap().w_full())
}

fn list(s: &State, k: &Kit, shelf: Shelf, all: &ProjectFiles) -> El {
    let i = &s.i18n;
    let label = i.t("files-search");
    let find = TextInput::new(&s.files.query).on_edit(|s: &mut State| &mut s.files.query);
    let find = search(k, "files-search", label, find);
    let folder = &s.files.folder;
    let up = folder.len() > shelf.folder().len();
    let up = up.then(|| {
        let trimmed = folder.trim_end_matches('/');
        let to = trimmed.rfind('/').map_or(0, |at| at + 1);
        let (to, name) = (trimmed[..to].to_string(), trimmed[to..].to_string());
        let look = Button::new(name)
            .leading(rune::icon(&icons::CARET_LEFT, IC_SM).color(k.c.icon_muted))
            .on_press(move |s: &mut State| files::enter(s, to.clone()));
        row().child(quiet(k, "files-up", look))
    });
    let lines = files::lines(&all.files, shelf, folder, &s.files.query.text);
    let none = lines.is_empty().then(|| {
        let looks = !s.files.query.text.trim().is_empty();
        let id = if looks { "files-none" } else { "files-empty" };
        let said = i.ta(id, &[("folder", folder.as_str().into())]);
        let said = text(said).font(k.ty.small).color(k.c.text_faint);
        row()
            .key("files-none")
            .w_full()
            .px(SP_2)
            .child(said.wrap().w_full())
    });
    let (keys, kit, whole) = (
        lines.clone(),
        k.clone(),
        !s.files.query.text.trim().is_empty(),
    );
    let count = lines.len();
    let version = (
        folder.clone(),
        s.files.query.text.clone(),
        s.files.path.clone(),
        count,
    );
    let rows = col()
        .role("list")
        .label(i.t(&format!("shelf-{}", shelf.slug())))
        .focus_group()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_LIST,
            move |_: &State, n| Cow::Owned(key(&keys[n])),
            move |s: &State, n| line(s, &kit, &lines[n], whole),
        )
        .virtual_rows_version(version);
    col()
        .w_full()
        .gap(SP_2)
        .child(find)
        .children(up)
        .children(none)
        .child(rows)
}

fn key(l: &Line) -> String {
    match l {
        Line::Folder(name, _) => format!("folder-in-{name}"),
        Line::File(path) => format!("file-in-{path}"),
    }
}

/// `whole`: among the ones that were found, a file says where it is.
fn line(s: &State, k: &Kit, l: &Line, whole: bool) -> El {
    match l {
        Line::Folder(name, n) => {
            let look = ListRow {
                title: format!("{name} · {n}"),
                icon: Some(&icons::FOLDER_SIMPLE),
                ..ListRow::default()
            };
            let to = format!("{}{name}/", s.tab(k).files.folder);
            list_row(k, "files", &key(l), look)
                .on_press(move |s: &mut State| files::enter(s, to.clone()))
        }
        Line::File(path) => {
            let look = ListRow {
                title: files::title(path),
                detail: whole.then(|| path.clone()),
                icon: Some(&icons::FILE_TEXT),
                selected: s.tab(k).files.path.as_ref() == Some(path),
                ..ListRow::default()
            };
            let path = path.clone();
            list_row(k, "files", &key(l), look)
                .help(path.clone())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    files::read(s, tx.clock(), path.clone())
                })
        }
    }
}

fn file(s: &State, k: &Kit, of: &str, path: &str) -> El {
    let asked = s.model.sheets.file.as_ref();
    let asked = asked.filter(|((copy, at), _)| copy.is_none() && at == path);
    let read = Read::Source(of.into(), None, path.into());
    let words = ("file-failed", "file-wait");
    of_read(s, k, asked.map(|f| &f.1), words, read, |all| {
        if path.ends_with(".md") {
            return document(k, path, &all.text);
        }
        let all = &all.text;
        let cut = all.lines().count() > LINES;
        let shown = if cut {
            all.lines().take(LINES).collect::<Vec<_>>().join("\n")
        } else {
            all.clone()
        };
        let kind = path.rsplit_once('.').map_or("", |p| p.1);
        // A file may have a fence of its own: this one is longer than any.
        let fence = "`".repeat(12);
        let code = format!("{fence}{kind}\n{shown}\n{fence}");
        let more = cut.then(|| {
            let n = s.i18n.ta("file-cut", &[("n", LINES.into())]);
            text(n).font(k.ty.small).color(k.c.text_faint)
        });
        col()
            .w_full()
            .gap(SP_2)
            .child(said(k, Markdown::new(code), false))
            .children(more)
    })
}

/// A document as it is read: its words, and its states as a diagram.
pub(super) fn document(k: &Kit, path: &str, all: &str) -> El {
    let all = if path.contains("docs/state-machines/") {
        moe_core::docs::with_diagram(all)
    } else {
        all.into()
    };
    said(k, Markdown::new(all.into_owned()), false)
}
