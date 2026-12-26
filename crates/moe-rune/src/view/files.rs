//! A shelf of the project's files: the folder that is walked, and the file that is open beside it.

use std::borrow::Cow;

use moe_kit::button::{quiet, quiet_icon};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::talk::said;
use moe_kit::{
    IC_SM, ISSUE_SIDE, ISSUE_WORDS, ROW_LIST, SP_2, SP_4, SP_5, TALK_W, Width, icons, width,
};
use moe_proto::ProjectFiles;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, IconButton, Kit, Markdown, TextInput};

use super::conversation::bar_of;
use super::project::of_read;
use crate::app::State;
use crate::files::{self, Line, Shelf};
use crate::model::Read;
use crate::project;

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
        said.push(words("/".into(), k.c.text_faint));
        said.push(words(files::title(path), k.c.text_base).shrink());
    }
    let shut = i.t("act-close");
    let close = IconButton::new(&icons::X)
        .label(shut.clone())
        .on_press(|s: &mut State| _ = files::leave(s));
    let close = quiet_icon(k, "files-close", close).help(shut);
    let close = (width(k) != Width::Compact).then_some(close);
    let bar = bar_of(s, k, layer, said, close.into_iter().collect());
    let asked = Some(&s.model.sheets.files);
    let read = Read::Files(of.into());
    let list = of_read(s, k, asked, ("files-failed", "files-wait"), read, |all| {
        list(s, k, shelf, all)
    });
    let scrolls = |key: &str, e: El| {
        let e = e.key(key.to_string()).h_full().min_h(0.0);
        e.scroll(ScrollSpec::default())
    };
    let both = crate::panel::area(s, window).0 >= ISSUE_SIDE + ISSUE_WORDS + ISSUE_WORDS;
    let list = scrolls("files-list", col().padding(SP_2).child(list));
    let file = s.files.path.as_deref().map(|path| file(s, k, of, path));
    let file = file.map(|e| {
        let column = col().w_full().max_w(TALK_W).child(e);
        let page = col().grow(1.0).shrink().min_w(0.0).px(SP_5).py(SP_4);
        scrolls("files-file", page.items_center().child(column))
    });
    let inside = match (both, file) {
        (true, file) => {
            let list = list.w(ISSUE_SIDE);
            let none = || {
                let why = i.t(&format!("shelf-{}-about", shelf.slug()));
                let why = text(why).font(k.ty.small).color(k.c.text_faint);
                let why = why.wrap().align(rune::Align::Center);
                let pick = empty(
                    k,
                    "files-pick",
                    &icons::FILE_TEXT,
                    i.t("files-pick"),
                    Some(why),
                );
                col().grow(1.0).h_full().justify_center().child(pick)
            };
            row().child(list).child(file.unwrap_or_else(none))
        }
        (false, Some(file)) => row().child(file),
        (false, None) => row().child(list.grow(1.0)),
    };
    col()
        .key("files")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(bar)
        .child(inside.w_full().grow(1.0).min_h(0.0))
}

fn list(s: &State, k: &Kit, shelf: Shelf, all: &ProjectFiles) -> El {
    let i = &s.i18n;
    let label = i.t("files-search");
    let find = TextInput::new(&s.files.query)
        .label(label.clone())
        .placeholder(label)
        .width(None)
        .on_edit(|s: &mut State| &mut s.files.query)
        .build(k)
        .key("files-search")
        .w_full();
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
            let to = format!("{}{name}/", s.files.folder);
            list_row(k, "files", &key(l), look)
                .on_press(move |s: &mut State| files::enter(s, to.clone()))
        }
        Line::File(path) => {
            let look = ListRow {
                title: files::title(path),
                detail: whole.then(|| path.clone()),
                icon: Some(&icons::FILE_TEXT),
                selected: s.files.path.as_ref() == Some(path),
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
    let asked = s.model.sheets.file.as_ref().filter(|f| f.0 == path);
    let read = Read::Source(of.into(), path.into());
    let words = ("file-failed", "file-wait");
    of_read(s, k, asked.map(|f| &f.1), words, read, |all| {
        if path.ends_with(".md") {
            return said(k, Markdown::new(all.clone()), false);
        }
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
