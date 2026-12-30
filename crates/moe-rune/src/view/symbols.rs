//! The map of the symbols of a project: how it is, the names in it and, of the one that is open, who uses it.
//!
//! The first question is "what breaks if I change this": who uses it comes first, for sure and then maybe, and what it uses comes last.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};

use moe_core::text::cut_chars;
use moe_kit::beside::pick;
use moe_kit::board::{chip, part};
use moe_kit::button::{button, quiet, quiet_icon};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::controls::{Tone, search};
use moe_kit::diff::hint;
use moe_kit::feedback::{progress, share};
use moe_kit::talk::code;
use moe_kit::{IC_SM, ROW_TWO, SP_1, SP_2, SP_4, Width, icons, width};
use moe_proto::{
    CodeMap, CodeSymbol, Command, MapFailure, MapState, SymbolKind, SymbolUse, SymbolUses,
};
use rune::{Align, El, GrowthSpec, Icon, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use super::project::of_read;
use crate::app::State;
use crate::files;
use crate::model::{Event, Read};

/// Of who uses a symbol, this many are there before the rest is asked for.
const FIRST: usize = 25;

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

/// Where it is, short enough for a narrow list: the folder says which of two files with one name.
fn place(path: &str, line: u32) -> String {
    let from = path.rmatch_indices('/').nth(1).map_or(0, |(n, _)| n + 1);
    format!("{}:{line}", &path[from..])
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
    // In one line: more than fit scroll sideways.
    let kinds = row()
        .key("symbols-kinds")
        .w_full()
        .scroll_x()
        .child(row().gap(SP_1).children(kinds));
    let looks = !s.files.query.text.trim().is_empty() || s.files.kind.is_some();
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
    let cut = map.more.then(|| {
        let n = [("n", map.symbols.len().into())];
        hint(k, i.ta("symbols-cut", &n), false)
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
        .children(cut)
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
    let (maybe, sure): (Vec<_>, Vec<_>) = all.used_by.iter().partition(|u| u.maybe);
    let (tests, sure): (Vec<_>, Vec<_>) = sure.into_iter().partition(|u| u.test);
    let nobody = sure.is_empty().then(|| {
        let id = match (tests.is_empty(), maybe.is_empty()) {
            (false, _) => "symbol-only-tests",
            (true, false) => "symbol-only-maybe",
            (true, true) => "symbol-nobody",
        };
        hint(k, i.t(id), false)
    });
    let uses: Vec<_> = all.uses.iter().collect();
    // `first` comes before the rows. `theirs`: these are who uses it.
    let group = |key: &'static str, first: Option<El>, some: Vec<&SymbolUse>, theirs: bool| {
        let count = some.len();
        let shown = if s.files.whole { count } else { FIRST };
        let rows = some.iter().take(shown).map(|u| end(s, k, key, u, theirs));
        let mut body = Vec::from_iter(first);
        body.push(col().w_full().children(rows));
        if count > shown {
            let name = i.ta("symbol-rest", &[("n", (count - shown).into())]);
            let look = Button::new(name).on_press(|s: &mut State| s.files.whole = true);
            body.push(row().child(quiet(k, &format!("{key}-rest"), look)));
        }
        part(k, key, i.ta(key, &[("n", count.into())]), body)
    };
    let used = group("symbol-used", nobody, sure, true);
    let maybe = (!maybe.is_empty()).then(|| {
        let why = hint(k, i.t("symbol-maybe-why"), false);
        group("symbol-maybe", Some(why), maybe, true)
    });
    let tests = (!tests.is_empty()).then(|| group("symbol-tests", None, tests, true));
    let uses = (!uses.is_empty()).then(|| group("symbol-uses", None, uses, false));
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
        .child(used)
        .children(maybe)
        .children(tests)
        .children(uses)
        .children(more)
        .child(hint(k, i.t("map-limits"), false))
}

/// The longest words of a source over the ones that use it.
const ABOUT_MAX: usize = 400;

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
        detail: Some(at.clone()),
        ..ListRow::default()
    };
    let key = format!("{group}-{}", to.id);
    let (id, path) = (to.id.clone(), to.path.clone());
    let source = move |s: &mut State, tx: &mut Tx| {
        files::source(s, tx.clock(), path.clone(), line);
    };
    let row_of = list_row(k, group, &key, look).help(at.clone());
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
