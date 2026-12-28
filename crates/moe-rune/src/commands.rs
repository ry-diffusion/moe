//! What draws the registry of [`actions`](crate::actions): its buttons, its menus, the search and the help.

use moe_kit::button::{quiet, quiet_icon, small};
use moe_kit::check::CUT;
use moe_kit::commands::{Command, Line, command_list, described, section};
use moe_kit::dialog::{dialog, from_the_middle};
use moe_kit::home as look;
use moe_kit::menu::{Anchor, Choice, lead, pick_one, pick_under};
use moe_kit::tree::face;
use moe_kit::{
    FACE, FACE_LG, FOOTER_ROW_H, GLYPH_MD, IC_SM, MENU_NEW_W, MENU_SESSION_W, PALETTE_H, PALETTE_W,
    SP_2, SP_3, icons,
};
use moe_proto::{AccountOf, SessionInfo};
use rune::{El, Icon, Key, KeyEvent, KeyPlatform, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use crate::actions::{self, ACTIONS, Action, Group};
use crate::app::{State, Surface};
use crate::load::{Load, LoadError};
use crate::model::{Event, Patience, Read};
use crate::session;
use crate::talk::Picture;
use crate::tree::{
    Mark, archived, hidden, mark, project_key, project_name, project_of, session_key,
};
use crate::view::state_of;

/// The button of an action that is always on screen, keyed as its path says. The name and the shortcut show when the pointer rests on it.
pub(crate) fn action_button(s: &State, k: &Kit, id: &str, i: &'static Icon) -> Option<El> {
    let a = actions::find(id)?;
    let name = a.name(&s.i18n);
    let look = IconButton::new(i)
        .label(name.clone())
        .disabled(a.blocked(s).is_some())
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press(s, tx);
        });
    let button = quiet_icon(k, a.path.last()?, look).help(name);
    Some(button.help_keys(a.keycaps(KeyPlatform::current())))
}

/// The menu of the actions that say `trigger` in their path, opened by `button`. What does not fit what is on screen is left out: the search and
/// the help have it, and why not. What fits and cannot be done now is dimmed, with the reason.
pub(crate) fn action_menu(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    surface: Surface,
    trigger: &str,
    button: El,
) -> El {
    let wide = match surface {
        Surface::Talk | Surface::More => MENU_SESSION_W,
        Surface::New => MENU_NEW_W,
        _ => 0.0,
    };
    let key = format!("{trigger}-menu");
    let from = Anchor::Trigger(button);
    menu_of(
        s,
        k,
        layer,
        surface,
        &key,
        from,
        wide,
        actions::menu(trigger),
    )
}

/// The menu of the row that was right-clicked: what the menu of the open conversation does to a session.
pub(crate) fn row_menu(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(id) = s.about.first() else { return };
    let mut entries = actions::menu("talk-more");
    entries.retain(|a| a.group == Group::Session);
    let from = Anchor::Point(s.menu_at, s.at_row.clone().unwrap_or(session_key(id)));
    let _ = menu_of(s, k, layer, Surface::Row, "row-menu", from, 0.0, entries);
}

/// The menu of the actions that say `trigger` in their path, for a row that is drawn in the list.
pub(crate) fn menu_at(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    surface: Surface,
    trigger: &str,
    from: Anchor,
) {
    let (key, all) = (format!("{trigger}-menu"), actions::menu(trigger));
    let _ = menu_of(s, k, layer, surface, &key, from, 0.0, all);
}

#[expect(
    clippy::too_many_arguments,
    reason = "one private function behind the three above"
)]
fn menu_of(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    surface: Surface,
    key: &str,
    from: Anchor,
    wide: f32,
    mut entries: Vec<&'static Action>,
) -> El {
    entries.retain(|a| a.is_listed(s));
    // The Hub is one and stays: nothing that renames, archives or deletes a conversation.
    if surface == Surface::Talk && crate::hub::is_open(s) {
        entries.retain(|a| a.group != Group::Session);
    }
    // The person's card has the way to the page of the account, or into one.
    let card = (surface == Surface::More).then(|| card_of(s, k));
    if card.is_some() {
        entries.retain(|a| !IN_CARD.contains(&a.id));
    }
    let many = session::ids(s).len();
    let choices = entries
        .iter()
        .map(|a| Choice {
            key: a.path[1].into(),
            lead: a.icon().map(|i| lead(k, i)),
            label: match a.name(&s.i18n) {
                name if many > 1 && a.group == Group::Session => format!("{name} ({many})"),
                name => name,
            },
            on: a.on.map(|on| on(s)),
            keys: a.keycaps(KeyPlatform::current()),
            off: a.blocked(s),
            part: a.part,
            ..Choice::default()
        })
        .collect();
    pick_under(
        k,
        layer,
        key,
        from,
        wide,
        s.surface == Some(surface),
        card,
        choices,
        move |s: &mut State, i, tx: &mut Tx| {
            s.from_keys = false;
            entries[i].press(s, tx);
        },
        // What was picked may have opened something else.
        move |s: &mut State| {
            s.surface.take_if(|open| *open == surface);
        },
    )
}

/// The button of the menu keyed `trigger`, called `name`: what has no button of its own. `None` while there is nothing in it.
#[expect(
    clippy::too_many_arguments,
    reason = "what a button is, and the menu it opens"
)]
pub(crate) fn menu_button(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    surface: Surface,
    trigger: &str,
    name: &str,
    i: &'static Icon,
) -> Option<El> {
    let any = actions::menu(trigger).iter().any(|a| a.is_listed(s));
    let look = IconButton::new(i)
        .label(s.i18n.t(name))
        .on_press(move |s: &mut State| s.toggle(surface));
    let button = quiet_icon(k, trigger, look).help(s.i18n.t(name));
    any.then(|| action_menu(s, k, layer, surface, trigger, button))
}

/// The actions that are a button of the person's card, and no line of the menu under it.
const IN_CARD: [&str; 2] = ["account-page", "account-join"];

/// Whose account the Host's computer is in. `Err`: nobody knows yet.
fn whose(s: &State) -> Result<Option<&AccountOf>, ()> {
    s.model.grouped().map(|p| p.account.as_ref()).ok_or(())
}

/// The name a person is called by.
pub(crate) fn first_of(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// Their photo, or what is there without one.
fn face_of(s: &State, k: &Kit, of: Option<&AccountOf>, size: f32) -> El {
    face(k, of.map(|a| a.name.as_str()), photo_of(s, of), size)
}

fn photo_of<'a>(s: &'a State, of: Option<&AccountOf>) -> Option<&'a rune::Image> {
    let photo = of?.photo.clone().map(Picture::Content)?;
    s.images.get(&photo)
}

/// The photo of the person of this window.
pub(crate) fn own_photo(s: &State) -> Option<rune::Image> {
    photo_of(s, whose(s).ok().flatten()).cloned()
}

/// The names the person of this window is called by: all of it, and the first.
pub(crate) fn own_names(s: &State) -> Vec<String> {
    let projects = s.model.grouped();
    let whole = projects.and_then(|p| p.account.as_ref()).map(|a| &a.name);
    let whole = whole.or(projects.and_then(|p| p.person.as_ref()));
    let mut all: Vec<String> = whole
        .map(|n| vec![n.clone(), first_of(n).to_string()])
        .unwrap_or_default();
    all.dedup();
    all
}

/// The person of this window. Their name may be a change ahead of what the Host knows.
pub(crate) fn own_face(s: &State, k: &Kit, name: &str, size: f32) -> El {
    face(k, Some(name), photo_of(s, whose(s).ok().flatten()), size)
}

/// The account, over the menu of its person: who they are, where, and the way to its page. With none, the way into one.
fn card_of(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let of = whose(s).ok().flatten();
    let (hello, under) = match of {
        Some(a) => (
            i.ta("account-hello", &[("name", first_of(&a.name).into())]),
            None,
        ),
        // From far there is nothing to press: it is said at that computer.
        None => {
            let why = if s.model.local {
                "account-guest-why"
            } else {
                "account-guest-far"
            };
            (i.t("account-guest"), Some(i.t(why)))
        }
    };
    let act = actions::find(IN_CARD[usize::from(of.is_none())]);
    let act = act.filter(|a| a.is_listed(s)).map(|a| {
        small(k, a.path[1], a.name(i), |b| {
            let look = if of.is_some() {
                ButtonVariant::Outline
            } else {
                ButtonVariant::Submit
            };
            b.variant(look).on_press(|s: &mut State, tx: &mut Tx| {
                s.surface = None;
                a.press(s, tx);
            })
        })
    });
    look::account(k, face_of(s, k, of, FACE_LG), hello, under, act)
}

/// The menu at the foot of the sidebar, opened by the person's face and name: their account, or a guest when the computer is in none.
pub(crate) fn account(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let i = &s.i18n;
    let name = match whose(s) {
        Ok(Some(a)) => a.name.clone(),
        Ok(None) => i.t("account-guest"),
        Err(()) => String::new(),
    };
    let who = whose(s).ok().map(|of| face_of(s, k, of, FACE));
    let kit = k.clone();
    // The name can be longer than the sidebar: it ends in an ellipsis, and the tip says it whole.
    let tip = format!("{}: {name}", i.t("act-more"));
    let look = Button::new(i.t("act-more"))
        .label_with(move |font, _| {
            let name = text(name.clone()).font(font).color(kit.c.text_base);
            let name = name.truncate().grow(1.0).shrink().min_w(0.0);
            let name = row().grow(1.0).min_w(0.0).trace_name(CUT).child(name);
            let up = icon(&icons::CARET_UP, IC_SM).color(kit.c.text_faint);
            // The button of the computers lies over this.
            let place = el().size(GLYPH_MD, GLYPH_MD);
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(SP_2)
                .items_center()
                .children(who.clone())
                .child(name)
                .child(place)
                .child(up.a11y_hidden())
        })
        .on_press(|s: &mut State| s.toggle(Surface::More));
    let button = quiet(k, "more", look).w_full().h(FOOTER_ROW_H).px(SP_2);
    let person = action_menu(s, k, layer, Surface::More, "more", button.help(tip)).w_full();
    let end = SP_2 + IC_SM + SP_2;
    let computers = computers(s, k, layer);
    let computers = row()
        .pin(None, Some(0.0), Some(end), Some(0.0))
        .items_center()
        .child(computers);
    row().w_full().child(person).child(computers)
}

/// The computers this window opens, and the way to set them up, beside the person's name.
fn computers(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let i = &s.i18n;
    let name = i.t("act-connection-pick");
    let look = IconButton::new(&icons::LAPTOP)
        .label(name.clone())
        .on_press(|s: &mut State| s.toggle(Surface::Computers));
    let button = quiet_icon(k, "computers", look).help(name);
    let on = s.model.connection;
    let mut all: Vec<Choice> = crate::connection::names(s)
        .into_iter()
        .enumerate()
        .map(|(n, label)| Choice {
            key: format!("connection-{n}"),
            label,
            lead: Some(lead(k, crate::connection::mark(s, n))),
            on: Some(n == on),
            off: crate::connection::away(s, n).then(|| i.t("machine-disconnected")),
            ..Choice::default()
        })
        .collect();
    let many = all.len();
    all.push(Choice {
        key: "computers-set".into(),
        label: i.t("computers-set"),
        lead: Some(lead(k, &icons::GEAR_SIX)),
        part: 1,
        ..Choice::default()
    });
    pick_one(
        k,
        layer,
        "computers-menu",
        Anchor::Trigger(button),
        0.0,
        s.surface == Some(Surface::Computers),
        all,
        move |s: &mut State, n, tx: &mut Tx| {
            s.surface = None;
            if n < many {
                s.send(tx.clock(), Event::Connect(n));
            } else {
                crate::settings::form::open(s, tx.clock(), Some(crate::settings::Page::Devices));
            }
        },
        |s: &mut State| {
            s.surface.take_if(|open| *open == Surface::Computers);
        },
    )
}

pub(crate) fn dialogs(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let (searching, helping) = (
        s.surface == Some(Surface::Search),
        s.surface == Some(Surface::Help),
    );
    if s.from_keys && (searching || helping) {
        from_the_middle();
    }
    let title = |id: &str| actions::find(id).map_or_else(String::new, |a| a.name(&s.i18n));
    let search = title("search");
    dialog(k, layer, window, "search", &search, searching, |d| {
        d.header(false)
            .width(PALETTE_W)
            .height(PALETTE_H)
            .child(palette(s, k, &search))
            .on_close(|s: &mut State| s.surface = None)
    });
    dialog(k, layer, window, "help", &title("help"), helping, |d| {
        let groups = Group::ALL.map(|g| {
            let rows = ACTIONS.iter().filter(|a| a.group == g).map(|a| {
                let keys = a.keycaps(KeyPlatform::current());
                let key = format!("help-{}", a.id);
                described(k, &key, a.name(&s.i18n), a.help(&s.i18n), &keys)
            });
            section(k, g.name(&s.i18n), rows)
        });
        d.width(PALETTE_W)
            .body_padded(true)
            .body_scrollable(true)
            .close_label(s.i18n.t("act-close"))
            .child(col().w_full().gap(SP_3).children(groups))
            .on_close(|s: &mut State| s.surface = None)
    });
}

/// How many sessions are shown for what was typed. shortcut: more words find the rest; a list that builds only what is on screen ends this.
const FOUND: usize = 20;
/// How many of each kind the search starts with, before anything is typed.
const USEFUL: usize = 5;
const SESSION: &str = "session:";
const PROJECT: &str = "project:";
const RETRY: &str = "retry";
/// Then its path, a `:` and its line.
const SYMBOL: &str = "symbol:";
/// The declarations that are listed.
const SYMBOLS: usize = 12;

/// What the search shows: sessions, projects, actions and then the conversations with those words.
fn lines(s: &State) -> Vec<Line> {
    let i = &s.i18n;
    let words = s.query.text.trim();
    let mut out = Vec::new();
    let mut add = |name: &str, found: Vec<Command>| {
        if !found.is_empty() {
            out.push(Line::Header(i.t(name)));
            out.extend(found.into_iter().map(Line::Command));
        }
    };
    let sessions = sessions(s, words);
    let named: Vec<&str> = sessions.iter().map(|i| i.session_id.as_str()).collect();
    let listed: Vec<_> = sessions.iter().map(|i| session_line(s, i, None)).collect();
    let has = actions::has_words(words);
    let mut projects = Vec::new();
    if !words.is_empty() {
        let of = s.model.grouped();
        let all = of.map(|p| p.projects.as_slice()).unwrap_or_default();
        let found = all.iter().filter_map(|path| {
            let name = project_name(path, of);
            has(&name).then(|| Command {
                key: format!("{PROJECT}{path}"),
                title: name,
                detail: path.clone(),
                keys: Vec::new(),
                off: false,
            })
        });
        projects.extend(found);
    }
    // The name of a project finds the project before all that is in it.
    if sessions.iter().any(|i| has(&i.title)) {
        add("rune-sessions", listed);
        add("rune-projects", projects);
    } else {
        add("rune-projects", projects);
        add("rune-sessions", listed);
    }
    if !s.only_sessions || !words.is_empty() {
        let mut found = actions::search(i, words);
        // What cannot be done now is last, with the reason.
        found.sort_by_key(|a| a.blocked(s).is_some());
        add(
            "rune-actions",
            found.into_iter().map(|a| action_line(s, a)).collect(),
        );
    }
    add("rune-symbols", symbols(s));
    add("rune-in-talks", in_talks(s, &named));
    out
}

/// What the source of the project declares with those letters.
fn symbols(s: &State) -> Vec<Command> {
    let code = s.model.search.as_ref().and_then(|f| f.code.as_ref());
    let found = code.and_then(|c| c.1.shown());
    let found = found.into_iter().flat_map(|f| &f.symbols).take(SYMBOLS);
    let line = |at: &moe_proto::SymbolAt| Command {
        key: format!("{SYMBOL}{}:{}", at.path, at.line),
        title: at.text.trim_end_matches([' ', '{', '(']).to_string(),
        detail: format!("{}:{}", at.path, at.line),
        keys: Vec::new(),
        off: false,
    };
    found.map(line).collect()
}

/// By name, the ones with the words in the name itself first. Before anything is typed: what waits for the person, then where they were.
fn sessions<'a>(s: &'a State, words: &str) -> Vec<&'a SessionInfo> {
    let all = || s.model.listed().iter().filter(|i| !hidden(i));
    let now = || all().filter(|i| !archived(i));
    if words.is_empty() {
        let cards = s.model.cards.shown();
        let waits = |i: &&SessionInfo| mark(i, cards, &s.model.finished) == Mark::Waiting;
        let waiting = now().filter(waits).take(USEFUL);
        let recent = s.model.recent().into_iter();
        let recent = recent.filter_map(|id| s.model.session(id)).take(USEFUL);
        let rest = now().take(if s.only_sessions { FOUND } else { 0 });
        let mut out: Vec<&SessionInfo> = Vec::new();
        for i in waiting.chain(recent).chain(rest) {
            if !out.iter().any(|o| o.session_id == i.session_id) {
                out.push(i);
            }
        }
        return out;
    }
    let has = actions::has_words(words);
    let of = s.model.grouped();
    let place = |i: &SessionInfo| project_name(&project_of(i, of), of);
    let mut found: Vec<_> = all()
        .filter(|i| has(&i.title) || has(&format!("{} {}", i.title, place(i))))
        .collect();
    found.sort_by_key(|i| (archived(i), !has(&i.title)));
    found.truncate(FOUND);
    found
}

fn session_line(s: &State, info: &SessionInfo, said: Option<String>) -> Command {
    let of = s.model.grouped();
    let mut detail = vec![project_name(&project_of(info, of), of)];
    if archived(info) {
        detail.push(s.i18n.t("rune-archived"));
    }
    detail.push(said.unwrap_or_else(|| state_of(s, info)));
    Command {
        key: format!("{SESSION}{}", info.session_id),
        title: info.title.clone(),
        detail: detail.join(" · "),
        keys: Vec::new(),
        off: false,
    }
}

fn action_line(s: &State, a: &Action) -> Command {
    let off = a.blocked(s);
    Command {
        key: a.id.into(),
        title: a.name(&s.i18n),
        off: off.is_some(),
        detail: off.unwrap_or_else(|| a.help(&s.i18n)),
        keys: a.keycaps(KeyPlatform::current()),
    }
}

/// The conversations with the words, without the sessions already `named` above; or what is being waited for, or why there are none.
fn in_talks(s: &State, named: &[&str]) -> Vec<Command> {
    let Some(search) = &s.model.search else {
        return Vec::new();
    };
    let i = &s.i18n;
    let says = |key: &str, title: String, detail: String, off| {
        vec![Command {
            key: key.into(),
            title,
            detail,
            keys: Vec::new(),
            off,
        }]
    };
    match &search.hits.load {
        Load::Idle | Load::Loading { .. } | Load::Refreshing { .. } => {
            if search.hits.patience == Patience::Slow {
                says(RETRY, i.t("u-retry"), i.t("rune-search-slow"), false)
            } else {
                says("busy", i.t("rune-search-busy"), String::new(), true)
            }
        }
        // It comes by itself with the connection.
        Load::Failed {
            error: LoadError::Offline,
            ..
        } => says("busy", i.t("rune-search-offline"), String::new(), true),
        Load::Failed { error, .. } => {
            let why = crate::connection::why(s, error);
            says(RETRY, i.t("rune-search-failed"), why, false)
        }
        Load::Ready(hits) => hits
            .iter()
            .filter(|h| !named.contains(&h.session_id.as_str()))
            .filter_map(|h| {
                Some(session_line(
                    s,
                    s.model.session(&h.session_id)?,
                    h.snippet.clone(),
                ))
            })
            .collect(),
    }
}

/// The lines, and which one Return does: the one pointed at, or else the first that can be done.
fn found(s: &State) -> (Vec<Line>, Option<usize>) {
    let lines = lines(s);
    let first = |is: &dyn Fn(&str) -> bool| lines.iter().position(|l| free(l).is_some_and(is));
    let pointed = s.pointed.as_deref();
    let at = first(&|key| Some(key) == pointed).or_else(|| first(&|_| true));
    (lines, at)
}

/// The key of a line that can be chosen.
fn free(line: &Line) -> Option<&str> {
    match line {
        Line::Command(c) if !c.off => Some(&c.key),
        _ => None,
    }
}

fn palette(s: &State, k: &Kit, label: &str) -> El {
    let (lines, at) = found(s);
    let lit = at.and_then(|at| free(&lines[at]));
    let line = TextInput::new(&s.query)
        .label(label)
        .placeholder(s.i18n.t("act-search-placeholder"))
        .width(None)
        .autofocus()
        .active_descendant(lit.map(|key| format!("commands-option-{key}")))
        .on_edit(|s: &mut State| &mut s.query)
        .on_change(changed)
        .on_key_preview(typed)
        .build(k)
        .w_full();
    let list = command_list(
        k,
        "commands",
        s.i18n.t("act-search-none"),
        lines,
        at,
        |s: &mut State, key| s.pointed = Some(key.to_string()),
        |s: &mut State, key, tx| choose(s, key, tx),
    );
    col()
        .w_full()
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .padding(SP_3)
        .gap(SP_2)
        .child(row().key("query").w_full().child(line))
        .child(list)
}

/// Other words were typed.
pub(crate) fn changed(s: &mut State, tx: &mut Tx) {
    s.pointed = None;
    let words = s.query.text.clone();
    s.send(tx.clock(), Event::Find(words));
}

/// The keys of what the search has, from the top, without what is off; and the one Return does.
pub(crate) fn offered(s: &State) -> (Vec<String>, Option<String>) {
    let (lines, at) = found(s);
    let keys = lines.iter().filter_map(free).map(String::from).collect();
    (keys, at.and_then(|at| free(&lines[at])).map(String::from))
}

fn choose(s: &mut State, key: &str, tx: &mut Tx) {
    // The search is over the whole window: what it opens does not come from the button pressed before it.
    s.from_keys = true;
    let now = tx.clock();
    if let Some(id) = key.strip_prefix(SESSION) {
        s.surface = None;
        s.send(now, Event::Reveal(id.into()));
        s.send(now, Event::Open(id.into()));
        tx.scroll_into_view(session_key(id));
    } else if let Some(path) = key.strip_prefix(PROJECT) {
        s.surface = None;
        (s.sidebar_hidden, s.side_in_hub) = (false, true);
        s.send(now, Event::RevealProject(path.into()));
        tx.scroll_into_view(project_key(path));
        tx.focus(project_key(path), true);
    } else if let Some((path, line)) = key.strip_prefix(SYMBOL).and_then(|k| k.rsplit_once(':')) {
        let code = s.model.search.as_ref().and_then(|f| f.code.as_ref());
        let of = code.map(|c| c.0.clone());
        s.surface = None;
        if s.model.focused() != of.as_deref() {
            s.send(now, Event::Focus(of));
        }
        crate::files::open(s, now, crate::files::Shelf::Source);
        crate::files::read(s, now, path.into());
        s.files.line = line.parse().ok();
    } else if key == RETRY {
        if let Some(words) = s.model.search.as_ref().map(|f| f.words.clone()) {
            s.send(now, Event::Again(Read::Search(words)));
        }
    } else if let Some(a) = actions::find(key) {
        a.press(s, tx);
    }
}

/// The keys of the list, while the words stay in the line above it.
pub(crate) fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let up = match ev.key {
        Key::Up => true,
        Key::Down | Key::Enter => false,
        _ => return false,
    };
    let (lines, at) = found(s);
    let Some(at) = at else { return true };
    let keys: Vec<&str> = lines.iter().filter_map(free).collect();
    let is = free(&lines[at]).and_then(|key| keys.iter().position(|k| *k == key));
    let is = is.unwrap_or_default();
    if ev.key == Key::Enter {
        let key = keys[is].to_string();
        choose(s, &key, tx);
        return true;
    }
    let step = if up { keys.len() - 1 } else { 1 };
    s.pointed = Some(keys[(is + step) % keys.len()].to_string());
    true
}

/// The shortcuts, for the keys nothing in focus wanted.
pub(crate) fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(a) = ACTIONS.iter().find(|a| a.keybind().matches_tx(ev, tx)) else {
        return false;
    };
    s.from_keys = true;
    a.press(s, tx);
    true
}
