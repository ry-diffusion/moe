//! The map of the symbols of a project: how it is, the names in it and, of the one that is open, who uses it.
//!
//! The first question is "what breaks if I change this": how far it reaches comes first, all counted, then who uses it by file, for sure and
//! then maybe, and what it uses comes last.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use moe_core::text::cut_chars;
use moe_kit::beside::pick;
use moe_kit::board::{chip, part};
use moe_kit::button::{button, quiet, quiet_icon};
use moe_kit::containers::{ListRow, card, empty, list_row};
use moe_kit::controls::{Tone, search};
use moe_kit::diff::hint;
use moe_kit::feedback::{progress, share};
use moe_kit::talk::code;
use moe_kit::{IC_SM, ROW_TWO, SP_1, SP_2, SP_3, SP_4, Width, icons, width};
use moe_proto::{
    CodeMap, CodeSymbol, Command, MapFailure, MapState, SymbolKind, SymbolUse, SymbolUses,
};
use rune::{Align, El, GrowthSpec, Icon, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use super::project::of_read;
use crate::app::State;
use crate::files;
use crate::model::{Event, Read};

/// Of who uses a symbol, this many are there at first, and then this many more each time they are asked for.
const FIRST: usize = 25;
const MORE: usize = 100;

/// The name of the open symbol, for the bar over the page. Before it comes there is none.
pub(super) fn title(s: &State, id: &str) -> String {
    let open = s.model.sheets.symbols.get(id).and_then(|f| f.shown());
    open.map(|u| u.symbol.name.clone()).unwrap_or_default()
}

/// The map as it is, before it has names to list. `None`: it has them.
pub(super) fn before(s: &State, k: &Kit, of: &str) -> Option<El> {
    let asked = &s.model.sheets.map;
    let there = |m: &CodeMap| matches!(m.state, MapState::Ready { .. });
    if asked.shown().is_some_and(there) {
        return None;
    }
    let words = ("map-failed", "map-wait");
    Some(of_read(s, k, Some(asked), words, now(s, of), |map| {
        state(s, k, of, &map.state)
    }))
}

fn now(s: &State, of: &str) -> Read {
    let words = s.files.query.text.trim().to_string();
    Read::CodeMap(of.into(), words, s.files.kind)
}

fn state(s: &State, k: &Kit, of: &str, is: &MapState) -> El {
    let i = &s.i18n;
    let turns = |key: &'static str, name: &str, on: bool| {
        let asked = |p: &crate::writes::Pending| matches!(p.command, Command::SetCodeMap { .. });
        let to = of.to_string();
        let look = Button::new(i.t(name))
            .disabled(s.model.pending.iter().any(asked))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let project = to.clone();
                s.send(
                    tx.clock(),
                    Event::Write(Command::SetCodeMap { project, on }),
                );
            });
        if on {
            button(k, key, look.variant(ButtonVariant::Submit))
        } else {
            quiet(k, key, look)
        }
    };
    let make = |name| Some(turns("map-make", name, true));
    let stop = || Some(turns("map-stop", "act-cancel", false));
    let mb = |bytes: u64| bytes / 1_000_000;
    let warns: &Icon = &icons::WARNING_CIRCLE;
    let (icon, title, goes, about, act) = match is {
        MapState::Off => (
            &icons::GRAPH,
            "map-off",
            None,
            vec!["map-off-why", "map-off-cost"],
            make("map-make"),
        ),
        MapState::Getting { done, of } => {
            let said = [("done", mb(*done).into()), ("total", mb(*of).into())];
            let bar = progress(k, &i.ta("map-getting", &said), Some(share(*done, *of)));
            let about = vec!["map-getting-about"];
            (
                &icons::DOWNLOAD_SIMPLE,
                "map-making",
                Some(bar),
                about,
                stop(),
            )
        }
        MapState::Reading => {
            let bar = progress(k, &i.t("map-reading"), None);
            let about = vec!["map-reading-about"];
            (&icons::GRAPH, "map-making", Some(bar), about, stop())
        }
        MapState::Failed { why } => {
            let why = match why {
                MapFailure::Download => "map-why-download",
                MapFailure::Changed => "map-why-changed",
                MapFailure::Disk => "map-why-disk",
                MapFailure::Reading => "map-why-reading",
            };
            (warns, "map-not-made", None, vec![why], make("map-again"))
        }
        MapState::Unavailable => (warns, "map-none", None, vec!["map-none-about"], None),
        MapState::Ready { .. } => return col(),
    };
    let line = |id: &str| {
        let said = text(i.t(id)).font(k.ty.small).color(k.c.text_faint);
        said.wrap().align(Align::Center).w_full()
    };
    let under = col()
        .w_full()
        .gap(SP_4)
        .items_center()
        .children(goes)
        .child(
            col()
                .w_full()
                .gap(SP_2)
                .children(about.into_iter().map(line)),
        )
        .children(act);
    empty(k, "map-state", icon, i.t(title), Some(under))
}

fn kind_name(s: &State, kind: SymbolKind) -> String {
    s.i18n.t(&format!("symbol-{}", kind_slug(kind)))
}

fn kind_slug(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::Function => "function",
        SymbolKind::Method => "method",
        SymbolKind::Struct => "struct",
        SymbolKind::Class => "class",
        SymbolKind::Enum => "enum",
        SymbolKind::Trait => "trait",
        SymbolKind::Interface => "interface",
        SymbolKind::Type => "type",
        SymbolKind::Constant => "value",
        SymbolKind::File => "file",
    }
}

/// Where it is, short enough for a narrow list: `crates/moe-rune/src/view/app.rs` is `moe-rune/…/view/app.rs`.
fn place(path: &str, line: u32) -> String {
    let all: Vec<&str> = path.split('/').collect();
    match all[..] {
        [_, part, folder, file] => format!("{part}/{folder}/{file}:{line}"),
        [_, part, _, .., folder, file] => format!("{part}/…/{folder}/{file}:{line}"),
        _ => format!("{path}:{line}"),
    }
}

/// The part of the project a file is in: its first two folders. One that is in no folder has none.
fn part_of(path: &str) -> &str {
    let folder = path.rsplit_once('/').map_or("", |p| p.0);
    let end = folder.match_indices('/').nth(1);
    end.map_or(folder, |(n, _)| &folder[..n])
}

/// The names, with what is looked for over them.
pub(super) fn list(s: &State, k: &Kit, of: &str) -> El {
    let asked = Some(&s.model.sheets.map);
    let words = ("map-failed", "map-wait");
    of_read(s, k, asked, words, now(s, of), |map| names(s, k, of, map))
}

fn names(s: &State, k: &Kit, of: &str, map: &CodeMap) -> El {
    let i = &s.i18n;
    let find = TextInput::new(&s.files.query)
        .on_edit(|s: &mut State| &mut s.files.query)
        .on_change(files::look);
    let find = search(k, "symbols-search", i.t("symbols-search"), find);
    let all: u32 = map.kinds.iter().map(|(_, n)| n).sum();
    let one = |kind: Option<SymbolKind>, n: u32| {
        let key = format!("symbols-of-{}", kind.map_or("all", kind_slug));
        let name = format!("{} {}", i.t(&key), i.ta("symbols-n", &[("n", n.into())]));
        pick(k, key, name, s.files.kind == kind).on_press(move |s: &mut State, tx: &mut Tx| {
            s.files.kind = kind;
            files::look(s, tx);
        })
    };
    // The one that is on stays, though nothing of it has these words.
    let lost = s
        .files
        .kind
        .filter(|on| map.kinds.iter().all(|k| k.0 != *on));
    let kinds = map.kinds.iter().copied().chain(lost.map(|k| (k, 0)));
    let kinds = kinds.map(|(kind, n)| one(Some(kind), n));
    let kinds: Vec<_> = std::iter::once(one(None, all)).chain(kinds).collect();
    let kinds = row()
        .key("symbols-kinds")
        .w_full()
        .gap(SP_1)
        .flex_wrap()
        .children(kinds);
    let finds = !s.files.query.text.trim().is_empty();
    let looks = finds || s.files.kind.is_some();
    let none = map.symbols.is_empty().then(|| {
        let id = if looks {
            "symbols-none"
        } else {
            "symbols-empty"
        };
        hint(k, i.t(id), false)
    });
    let old = matches!(map.state, MapState::Ready { old: true });
    let old = old.then(|| hint(k, i.t("map-old"), false));
    let order = (!map.symbols.is_empty()).then(|| {
        let mut said = i.t(if finds {
            "symbols-order-words"
        } else {
            "symbols-order-used"
        });
        if map.more {
            let n = [("n", map.symbols.len().into())];
            said = format!("{said} {}", i.ta("symbols-cut", &n));
        }
        hint(k, said, false)
    });
    let to = of.to_string();
    let away = Button::new(i.t("map-remove"))
        .leading(rune::icon(&icons::TRASH, IC_SM).color(k.c.icon_muted))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let (project, on) = (to.clone(), false);
            s.files.path = None;
            s.send(
                tx.clock(),
                Event::Write(Command::SetCodeMap { project, on }),
            );
        });
    let mut version = DefaultHasher::new();
    for one in &map.symbols {
        (&one.id, one.users, one.line).hash(&mut version);
    }
    let (kit, keys) = (k.clone(), map.symbols.clone());
    let (rows, count) = (map.symbols.clone(), map.symbols.len());
    let rows = col()
        .role("list")
        .label(i.t("shelf-symbols"))
        .focus_group()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_TWO,
            move |_: &State, n| Cow::Owned(format!("symbol-{}", keys[n].id)),
            move |s: &State, n| name(s, &kit, &rows[n]),
        )
        .virtual_rows_version((version.finish(), s.files.path.clone()));
    col()
        .w_full()
        .gap(SP_2)
        .child(find)
        .child(kinds)
        .children(old)
        .children(order)
        .children(none)
        .child(rows)
        .child(row().child(quiet(k, "map-remove", away)))
}

fn name(s: &State, k: &Kit, of: &CodeSymbol) -> El {
    let users = s.i18n.ta("symbol-users", &[("n", of.users.into())]);
    let kind = kind_name(s, of.kind);
    let look = ListRow {
        title: of.name.clone(),
        detail: Some(format!("{kind} · {users} · {}", place(&of.path, of.line))),
        selected: s.files.path.as_ref() == Some(&of.id),
        ..ListRow::default()
    };
    let id = of.id.clone();
    list_row(k, "symbols", &format!("symbol-{id}"), look)
        .help(format!("{}:{}", of.path, of.line))
        .on_press(move |s: &mut State, tx: &mut Tx| files::read(s, tx.clock(), id.clone()))
}

/// Nothing is open: what this is for.
pub(super) fn nothing(s: &State, k: &Kit) -> El {
    let why = text(s.i18n.t("shelf-symbols-about")).font(k.ty.small);
    let why = why.color(k.c.text_faint).wrap().align(Align::Center);
    empty(
        k,
        "symbols-pick",
        &icons::GRAPH,
        s.i18n.t("symbols-pick"),
        Some(why),
    )
}

pub(super) fn symbol(s: &State, k: &Kit, of: &str, id: &str) -> El {
    let asked = s.model.sheets.symbols.get(id);
    let read = Read::Symbol(of.into(), id.into());
    let words = ("symbol-failed", "symbol-wait");
    of_read(s, k, asked, words, read, |all| told(s, k, all))
}

/// The way back to the symbol that was followed to what is open. On a phone it is over the page.
pub(super) fn back(s: &State, k: &Kit) -> Option<El> {
    let from = s
        .files
        .from
        .as_ref()
        .filter(|_| width(k) != Width::Compact)?;
    let look = Button::new(title(s, from.path.as_deref()?))
        .leading(rune::icon(&icons::CARET_LEFT, IC_SM).color(k.c.icon_muted))
        .on_press(|s: &mut State| _ = files::leave(s));
    Some(row().child(quiet(k, "symbol-back", look)))
}

fn told(s: &State, k: &Kit, all: &SymbolUses) -> El {
    let i = &s.i18n;
    let of = &all.symbol;
    let name = moe_kit::board::title(k, of.name.clone());
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .flex_wrap()
        .child(name.wrap())
        .child(chip(k, None, kind_name(s, of.kind), Tone::Neutral));
    let (path, line) = (of.path.clone(), of.line);
    let opens = Button::new(format!("{path}:{line}"))
        .leading(rune::icon(&icons::CODE, IC_SM).color(k.c.icon_muted))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            files::source(s, tx.clock(), path.clone(), line);
        });
    let opens = quiet(k, "symbol-source", opens).help(i.t("symbol-source"));
    let signature = all.signature.as_deref().map(|said| {
        let own = of.name.rsplit("::").next().unwrap_or(&of.name);
        let said = if said.starts_with('(') {
            format!("{own}{said}")
        } else {
            said.to_string()
        };
        code(k, &format!("````\n{said}\n````"))
    });
    let about = all.about.as_deref().map(|said| {
        let said = text(cut_chars(said, ABOUT_MAX)).font(k.ty.ui);
        said.color(k.c.text_muted).wrap().w_full()
    });
    let part_on = s.files.part.as_deref();
    let here = |u: &&SymbolUse| part_on.is_none_or(|p| part_of(&u.symbol.path) == p);
    let (maybe, sure): (Vec<_>, Vec<_>) = all.used_by.iter().filter(here).partition(|u| u.maybe);
    let (tests, sure): (Vec<_>, Vec<_>) = sure.into_iter().partition(|u| u.test);
    // `first` comes before the rows. `theirs`: these are who uses it.
    let group = |key: &'static str, first: Option<El>, some: Vec<&SymbolUse>, theirs: bool| {
        let count = some.len();
        let mut room = FIRST + s.files.pages * MORE;
        let rest = count.saturating_sub(room);
        let files = some.chunk_by(|a, b| a.symbol.path == b.symbol.path);
        let files = files.map_while(|all| {
            let few = &all[..all.len().min(room)];
            room -= few.len();
            (!few.is_empty()).then(|| in_file(s, k, key, all.len(), few, theirs))
        });
        let files = col().w_full().gap(SP_2).children(files);
        let mut body: Vec<El> = first.into_iter().chain([files]).collect();
        if rest > 0 {
            let name = i.ta("symbol-rest", &[("n", rest.min(MORE).into())]);
            let look = Button::new(name).on_press(|s: &mut State| s.files.pages += 1);
            body.push(row().child(quiet(k, &format!("{key}-rest"), look)));
        }
        (count > 0).then(|| part(k, key, i.ta(key, &[("n", count.into())]), body))
    };
    let used = group("symbol-used", None, sure, true);
    let why = hint(k, i.t("symbol-maybe-why"), false);
    let maybe = group("symbol-maybe", Some(why), maybe, true);
    let tests = group("symbol-tests", None, tests, true);
    let uses = group("symbol-uses", None, all.uses.iter().collect(), false);
    let more = all.more.then(|| hint(k, i.t("symbol-cut"), false));
    col()
        .w_full()
        .gap(SP_4)
        .child(
            col()
                .w_full()
                .gap(SP_1)
                .child(head)
                .child(row().w_full().child(opens.shrink().min_w(0.0))),
        )
        .children(signature)
        .children(about)
        .child(reach(s, k, all))
        .children(used)
        .children(tests)
        .children(maybe)
        .children(uses)
        .children(more)
        .child(hint(k, i.t("map-limits"), false))
}

/// How far a change of it goes: how many use it, in how many files, and the parts of the project they are in, to see one alone.
fn reach(s: &State, k: &Kit, all: &SymbolUses) -> El {
    let i = &s.i18n;
    let certain = || all.used_by.iter().filter(|u| !u.maybe);
    let tests = certain().filter(|u| u.test).count();
    let maybe = all.used_by.len() - certain().count();
    // When not all of them came, the map still knows how many there are.
    let count = certain().count();
    let count = if all.more {
        count.max(all.symbol.users as usize)
    } else {
        count
    };
    let files: HashSet<&str> = certain().map(|u| u.symbol.path.as_str()).collect();
    let said = match (count - tests, tests, maybe) {
        (0, 0, 0) => i.t("symbol-nobody"),
        (0, 0, _) => i.t("symbol-only-maybe"),
        (0, ..) => i.t("symbol-only-tests"),
        _ => {
            let n = [("n", count.into()), ("files", files.len().into())];
            i.ta("symbol-reach", &n)
        }
    };
    let also = |id: &str, n: usize| (n > 0).then(|| i.ta(id, &[("n", n.into())]));
    let also: Vec<String> = also("symbol-reach-tests", tests)
        .into_iter()
        .chain(also("symbol-reach-maybe", maybe))
        .collect();
    let also = (!also.is_empty()).then(|| {
        let said = text(also.join(" · ")).font(k.ty.small);
        said.color(k.c.text_muted).wrap()
    });
    let mut parts: BTreeMap<&str, usize> = BTreeMap::new();
    for u in certain() {
        *parts.entry(part_of(&u.symbol.path)).or_default() += 1;
    }
    let mut parts: Vec<_> = parts.into_iter().collect();
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    let one = |part: Option<&str>, n: usize| {
        let name = match part {
            None => i.t("symbols-of-all"),
            Some("") => i.t("symbol-part-root"),
            Some(part) => part.to_string(),
        };
        let name = format!("{name} {}", i.ta("symbols-n", &[("n", n.into())]));
        let key = format!("symbol-part-{}", part.unwrap_or("all"));
        let to = part.map(String::from);
        pick(k, key, name, s.files.part.as_deref() == part).on_press(move |s: &mut State| {
            (s.files.part, s.files.pages) = (to.clone(), 0);
        })
    };
    // One part alone is no choice.
    let choice = (parts.len() > 1).then(|| {
        let all = one(None, count);
        let parts = parts.iter().map(|(part, n)| one(Some(part), *n));
        row()
            .key("symbol-parts")
            .w_full()
            .gap(SP_1)
            .flex_wrap()
            .children(std::iter::once(all).chain(parts))
    });
    let head = text(i.t("symbol-reach-head")).font(k.ty.small);
    let said = moe_kit::board::title(k, said);
    let body = col()
        .w_full()
        .gap(SP_2)
        .child(head.color(k.c.text_faint))
        .child(said.wrap())
        .children(also)
        .children(choice);
    card(k, body).key("symbol-reach")
}

/// The longest words of a source over the ones that use it.
const ABOUT_MAX: usize = 400;

/// The ends that are in one file, under its name. `count`: how many there are, these or more.
fn in_file(s: &State, k: &Kit, group: &str, count: usize, few: &[&SymbolUse], theirs: bool) -> El {
    let path = &few[0].symbol.path;
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let faint = |said: String| text(said).font(k.ty.small).color(k.c.text_faint);
    let head = row()
        .w_full()
        .px(SP_3)
        .gap(SP_2)
        .items_center()
        .child(
            text(name.to_string())
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            faint(folder.into())
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(faint(count.to_string()));
    let ends = few.iter().map(|u| end(s, k, group, u, theirs));
    col()
        .key(format!("{group}-in-{path}"))
        .w_full()
        .child(head)
        .children(ends)
}

/// One end of a use: a press goes to it, and the button beside it to the line. `theirs`: it is who uses, so the line is of its file.
fn end(s: &State, k: &Kit, group: &str, of: &SymbolUse, theirs: bool) -> El {
    let to = &of.symbol;
    let line = if theirs { of.line } else { to.line }.max(1);
    let at = format!("{}:{line}", to.path);
    let is_file = to.kind == SymbolKind::File;
    let title = if is_file {
        s.i18n.t("symbol-of-file")
    } else {
        to.name.clone()
    };
    let look = ListRow {
        title,
        ..ListRow::default()
    };
    let key = format!("{group}-{}", to.id);
    let (id, path) = (to.id.clone(), to.path.clone());
    let source = move |s: &mut State, tx: &mut Tx| {
        files::source(s, tx.clock(), path.clone(), line);
    };
    let number = text(s.i18n.ta("changes-line", &[("n", line.into())]));
    let number = number.font(k.ty.small).color(k.c.text_faint);
    let row_of = list_row(k, group, &key, look)
        .child(number)
        .help(at.clone());
    if is_file {
        return row_of.on_press(source);
    }
    let name = s.i18n.ta("symbol-line", &[("at", at.as_str().into())]);
    let look = IconButton::new(&icons::CODE)
        .label(name.clone())
        .on_press(source);
    let row_of =
        row_of.on_press(move |s: &mut State, tx: &mut Tx| files::follow(s, tx.clock(), id.clone()));
    row()
        .w_full()
        .gap(SP_1)
        .items_center()
        .child(row().grow(1.0).shrink().min_w(0.0).child(row_of))
        .child(quiet_icon(k, &format!("{key}-line"), look).help(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_says_its_part_of_the_project() {
        let said = [
            (
                "crates/moe-rune/src/view/talk/steps.rs",
                "crates/moe-rune",
                "moe-rune/…/talk/steps.rs:7",
            ),
            (
                "crates/moe-rune/src/app.rs",
                "crates/moe-rune",
                "moe-rune/src/app.rs:7",
            ),
            ("src/loja/item.rs", "src/loja", "src/loja/item.rs:7"),
            ("src/main.rs", "src", "src/main.rs:7"),
            ("build.rs", "", "build.rs:7"),
        ];
        for (path, part, short) in said {
            assert_eq!((part_of(path), place(path, 7).as_str()), (part, short));
        }
    }
}
