//! The settings: the menu of the pages in the place of the sidebar, and the page that is open. Each page is a file here; what its fields do is
//! in [`crate::settings::form`].

use moe_kit::button::{button, danger, quiet, quiet_icon};
use moe_kit::controls::{field, switch};
use moe_kit::dialog::dialog;
use moe_kit::feedback::loading;
use moe_kit::menu::{Anchor, Choice, pick_one};
use moe_kit::motion::still;
use moe_kit::settings::{self as look, line};
use moe_kit::{BAR_PROJECT_W, SET_MENU_W, SET_NUMBER_W, SP_1, SP_2, SP_3, Width, icons, width};
use moe_proto::Command;
use rune::{El, Icon, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, Switch, TextInput};

use super::conversation::{bar_of, framed};
use super::session::{Ask as Question, question as asks_first};
use super::{failure, waiting};
use crate::actions::has_words;
use crate::app::{State, Surface};
use crate::load::{Load, LoadError};
use crate::model::{Event, Fetch, Patience, Read};
use crate::settings::form::{self, asks, close, open, save, sure, write};
use crate::settings::{Ask, Page};
use crate::tree::folder;

mod account;
mod advanced;
mod bots;
mod connections;
mod devices;
mod engines;
pub(in crate::view) mod general;
pub(in crate::view) mod machines;
mod permissions;
mod plugins;
mod remote;
mod rules;
mod work;

pub(super) use machines::of_project;

/// Whether the window is dark: the system decides unless the person did.
pub(super) fn dark(s: &State, system: bool) -> bool {
    // The settings of another computer say nothing of this window.
    let own = s.model.own();
    match own.as_ref().map(|p| p.appearance.as_str()) {
        Some("light") => false,
        Some("dark") => true,
        _ => system,
    }
}

pub(super) fn settings(s: &State, k: &Kit, layer: &mut Vec<El>, page: Page, window_w: f32) -> El {
    let body = match page {
        Page::General => general::page(s, k, layer),
        Page::Work => work::page(s, k, layer),
        Page::Engines => engines::page(s, k, layer, window_w),
        Page::Bots => bots::page(s, k),
        Page::Rules => rules::page(s, k, layer),
        Page::Plugins => plugins::page(s, k),
        Page::Devices => devices::page(s, k),
        Page::Connections => connections::page(s, k),
        Page::Permissions => permissions::page(s, k),
        Page::Advanced => advanced::page(s, k),
        Page::Account => account::page(s, k),
    };
    // What is off is off for one reason, said once.
    let far = !s.model.local && page != Page::Account;
    let only_here = far.then(|| {
        let why = look::said(k, s.i18n.t("act-only-here"), k.c.text_muted);
        why.key("set-only-here")
    });
    let body = only_here.into_iter().chain(body).collect();
    let name = s.i18n.t(page.name());
    let about = s.i18n.t(&format!("{}-about", page.name()));
    let app = s.i18n.t("set-title");
    let side = frame(s, k, layer, page.key(), (app, name), about, body);
    if width(k) == Width::Compact {
        let nav = nav(s, k, page);
        let whole = moe_kit::containers::sheet(k, false, side);
        return if s.settings.inside { whole } else { nav };
    }
    row()
        .key("settings")
        .w_full()
        .h_full()
        .min_w(0.0)
        .child(nav(s, k, page))
        .child(moe_kit::containers::sheet(k, false, side))
}

/// A page of the settings, of the app or of a project, as every page: the pill that says where it is, and under it what it is for.
pub(super) fn frame(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    (of, name): (String, String),
    about: String,
    body: Vec<El>,
) -> El {
    let words = |w: String, ink| text(w).font(k.ty.ui).color(ink).truncate();
    let said = vec![
        words(of, k.c.text_muted).max_w(BAR_PROJECT_W),
        words("/".into(), k.c.text_faint),
        words(name, k.c.text_base),
    ];
    let bar = bar_of(s, k, layer, said, Vec::new());
    // With no list beside it the frame says it.
    let trouble = (!super::alone(s, k)).then(|| crate::connection::trouble(s, k));
    let about = look::said(k, about, k.c.text_muted);
    let body = trouble.flatten().into_iter().chain([about]).chain(body);
    framed(s, k, "set-side", bar, look::column(k, key, body.collect()))
}

/// The top of the menu of the settings: the way back, and what is under it. `beside`: the column of the projects is beside it.
pub(super) fn menu_head(k: &Kit, beside: bool, back: El, under: El) -> El {
    col()
        .w_full()
        .gap(SP_2)
        .pb(SP_2)
        .child(look::nav_top(k, beside))
        .child(row().px(SP_2).child(back))
        .child(under)
}

fn nav(s: &State, k: &Kit, on: Page) -> El {
    let i = &s.i18n;
    let words = &s.settings.find.text;
    let finds = has_words(words);
    let is = |p: Page| {
        let all = std::iter::once(p.name()).chain(p.words().iter().copied());
        finds(&all.map(|id| i.t(id)).collect::<Vec<_>>().join(" "))
    };
    // On a phone none is open while the list is there.
    let lit = |page| page == on && width(k) != Width::Compact;
    let entry = |page: Page| {
        let row = look::nav_row(k, page.key(), drawn(page), i.t(page.name()), lit(page));
        row.on_press(move |s: &mut State, tx: &mut Tx| {
            open(s, tx.clock(), Some(page));
            s.settings.inside = true;
        })
    };
    let mut body = Vec::new();
    // The person before what is of the app.
    if s.account.is_here() && is(Page::Account) {
        body.push(entry(Page::Account));
    }
    for (head, pages) in Page::PARTS {
        let pages: Vec<Page> = pages.iter().copied().filter(|p| is(*p)).collect();
        if pages.is_empty() {
            continue;
        }
        body.push(look::nav_head(k, i.t(head)));
        body.extend(pages.into_iter().map(entry));
    }
    if body.is_empty() {
        let none = i.t("set-search-none");
        body.push(look::said(k, none, k.c.text_muted).key("set-search-none"));
    }
    let back = Button::new(i.t("set-back"))
        .leading(icon(&icons::CARET_LEFT, moe_kit::IC_SM).color(k.c.icon_muted))
        .on_press(|s: &mut State| close(s));
    let find = TextInput::new(&s.settings.find).on_edit(|s: &mut State| &mut s.settings.find);
    let find = moe_kit::controls::search(k, "set-find", i.t("set-search"), find);
    let find = row().key("set-search").w_full().px(SP_2).child(find);
    // The pages are of one machine at a time.
    body.splice(0..0, crate::connection::whose(s, k));
    let head = menu_head(k, false, quiet(k, "set-back", back), find);
    look::nav(k, i.t("set-title"), head, body)
}

fn drawn(page: Page) -> &'static Icon {
    match page {
        Page::General => &icons::GEAR_SIX,
        Page::Work => &icons::LIST_CHECKS,
        Page::Engines => &icons::TERMINAL_WINDOW,
        Page::Bots => &icons::CHAT_CIRCLE,
        Page::Rules => &icons::FILE_TEXT,
        Page::Plugins => &icons::WRENCH,
        Page::Devices => &icons::LAPTOP,
        Page::Connections => &icons::GLOBE_SIMPLE,
        Page::Permissions => &icons::SHIELD,
        Page::Advanced => &icons::CODE,
        Page::Account => &icons::USER,
    }
}

/// A form over its page: what is added, or changed.
struct Sheet {
    /// How the names of its fields start; it is what [`form`] gives up.
    start: String,
    title: String,
    /// What opened it.
    back: String,
    lines: Vec<El>,
    ends: El,
}

pub(super) fn sheet(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    // Its menus go over it.
    let mut over = Vec::new();
    let sheet = match s.settings.page {
        Some(Page::Devices) => machines::sheet(s, k),
        Some(Page::Bots) => bots::sheet(s, k, &mut over),
        Some(Page::Permissions) => permissions::sheet(s, k, &mut over),
        Some(Page::Plugins) => plugins::sheet(s, k),
        _ => None,
    };
    let title = sheet.as_ref().map_or("", |f| f.title.as_str()).to_string();
    dialog(k, layer, window, "set-form", &title, sheet.is_some(), |d| {
        let Some(f) = sheet else { return d };
        let body = col().w_full().gap(SP_3).children(f.lines);
        d.body_padded(true)
            .body_scrollable(true)
            .child(body)
            .footer(f.ends)
            .focus_return(f.back)
            .close_label(s.i18n.t("act-close"))
            .on_close(move |s: &mut State| s.settings.give_up(&f.start))
    });
    layer.append(&mut over);
}

/// The question before what does not come back.
pub(super) fn question(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let of = s.settings.doubt.as_ref().and_then(asks);
    let ([title, lost, yes], id) = of.unwrap_or_default();
    let name = named(s, id);
    let mut args = vec![("name", name.into())];
    let place = machines::moves(s, s.settings.doubt.as_ref());
    args.extend(place);
    let words = |id: &str| {
        if id.is_empty() {
            String::new()
        } else {
            s.i18n.ta(id, &args)
        }
    };
    let ask = Question {
        surface: Surface::Sure,
        key: "set-sure",
        title: words(title),
        lost: words(lost),
        yes: words(yes),
        act: sure,
        danger: !matches!(s.settings.doubt, Some(Command::SetTaskPlace { .. })),
    };
    let back = s.settings.page.map_or("settings", Page::key);
    asks_first(s, k, layer, window, ask, of.is_some(), back.into());
}

/// What the person calls a device, an account or a bot. A machine and a connection are called by what names them.
fn named(s: &State, id: &str) -> String {
    let set = &s.model.set;
    let device = set.devices.shown().into_iter().flatten();
    let device = device
        .filter(|d| d.device_id == id)
        .find_map(|d| d.name.clone());
    let accounts = set.accounts.shown().into_iter().flat_map(|a| &a.engines);
    let mut accounts = accounts.flat_map(|e| &e.accounts);
    let bots = set.prefs.shown().into_iter().flat_map(|p| &p.bots);
    let bot = || bots.clone().find(|b| b.id == id).map(|b| b.name.clone());
    let project = || projects(s).into_iter().find(|p| p.0 == id).map(|p| p.1);
    device
        .or_else(project)
        .or_else(|| accounts.find(|a| a.id == id).map(|a| a.label.clone()))
        .or_else(bot)
        .unwrap_or_else(|| id.to_string())
}

/// What was read, or what is on the page until then.
fn shown<'a, T>(s: &State, k: &Kit, of: &'a Fetch<T>, ask: Ask) -> Result<&'a T, Vec<El>> {
    if let Some(it) = of.shown() {
        return Ok(it);
    }
    let read = Read::Settings(ask);
    Err(vec![match (&of.load, of.patience) {
        // The bar over the page says why, and it is read as soon as the connection is back.
        (
            Load::Failed {
                error: LoadError::Offline,
                ..
            },
            _,
        ) => bones(&still(k)),
        (Load::Failed { error, .. }, _) => {
            failure(s, k, "set-failed", "set-read-failed", error, read)
        }
        (_, Patience::Slow) => waiting(s, k, "set-waiting", "set-read-slow", read),
        // It is there at once most of the time: a loader that flashes is worse than none.
        (_, Patience::Quiet) => el(),
        _ => bones(k),
    }])
}

/// What is on the page is from before: the last time it was asked for it did not come.
fn stale<T>(s: &State, k: &Kit, of: &Fetch<T>, ask: Ask) -> Option<El> {
    let error = of.load.error().filter(|e| **e != LoadError::Offline)?;
    of.shown()?;
    let read = Read::Settings(ask);
    Some(failure(s, k, "set-stale", "set-read-failed", error, read))
}

fn bones(k: &Kit) -> El {
    col()
        .key("set-loading")
        .busy(true)
        .w_full()
        .grow(1.0)
        .child(loading(k))
}

/// What picking something in a menu does.
#[derive(Clone)]
enum To {
    Write(Command),
    /// The same, once the person said yes.
    Ask(Command),
    /// It is part of what is being written, saved with the rest.
    Put(String, String),
    /// Opens this file of rules.
    File(String),
}

/// A line whose control turns something on and off.
fn flag(
    s: &State,
    k: &Kit,
    key: &str,
    (title, hint): (String, Option<String>),
    on: bool,
    to: impl Fn(bool) -> To + 'static,
) -> El {
    let look = Switch::new(on)
        .label(title.clone())
        .hide_label()
        .disabled(!s.model.local)
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| go(s, tx.clock(), to(!on)));
    line(k, title, hint, Some(switch(k, key, look)))
}

/// The same for a setting, by its messages: `<id>` and `<id>-hint`.
fn setting(s: &State, k: &Kit, id: &str, on: bool, to: fn(bool) -> Command) -> El {
    let words = (s.i18n.t(id), Some(s.i18n.t(&format!("{id}-hint"))));
    flag(s, k, id, words, on, move |on| To::Write(to(on)))
}

fn go(s: &mut State, now: f64, to: To) {
    match to {
        To::Write(command) => write(s, now, command),
        To::Ask(command) => form::doubt(s, command),
        To::Put(field, value) => s.settings.put(&field, &value),
        To::File(path) => {
            s.send(now, Event::Again(Read::Settings(Ask::Rule(path))));
        }
    }
}

/// One thing a field can be: its value, and its name.
type Option_ = (String, String);

/// A line whose control opens a menu with everything the field can be.
fn choice(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    (title, hint): (String, Option<String>),
    now: &str,
    all: Vec<Option_>,
    to: impl Fn(String) -> To,
) -> El {
    let control = picks(s, k, layer, key, &title, now, all, to);
    line(k, title, hint, Some(control))
}

/// Up to this many are side by side; more open a menu.
const SIDE_BY_SIDE: usize = 5;

/// The control of a field that is one of a few things.
fn picks(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    title: &str,
    now: &str,
    all: Vec<Option_>,
    to: impl Fn(String) -> To,
) -> El {
    // A value from a newer Moe is on none of them: the menu shows it as it is.
    let on = all.iter().position(|(value, _)| value == now);
    let Some(on) = on.filter(|_| all.len() <= SIDE_BY_SIDE) else {
        return menu(s, k, layer, key, title, now, all, to);
    };
    let labels: Vec<String> = all.iter().map(|(_, name)| name.clone()).collect();
    let part = |v: &str| if v.is_empty() { "default" } else { v }.to_string();
    let keys = all.iter().map(|(v, _)| format!("{key}-{}", part(v)));
    let keys: Vec<String> = keys.collect();
    let acts: Vec<To> = all.into_iter().map(|(value, _)| to(value)).collect();
    look::segments(
        k,
        key,
        title,
        (&labels, &keys),
        on,
        !s.model.local,
        move |s: &mut State, n, tx: &mut Tx| {
            if n != on {
                go(s, tx.clock(), acts[n].clone());
            }
        },
    )
}

fn menu(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    title: &str,
    now: &str,
    all: Vec<Option_>,
    to: impl Fn(String) -> To,
) -> El {
    let named = all.iter().find(|(value, _)| value == now);
    // A value from a newer Moe is shown as it is.
    let words = named.map_or_else(|| now.to_string(), |(_, name)| name.clone());
    let is_open = s.surface == Some(Surface::Choose) && s.settings.picking.as_deref() == Some(key);
    let of = key.to_string();
    let off = !s.model.local;
    let name = format!("{title}: {words}");
    let trigger = look::picker(k, key, name, words, |b| {
        b.disabled(off).on_press(move |s: &mut State| {
            s.settings.picking = Some(of.clone());
            s.surface = Some(Surface::Choose);
        })
    });
    let choices = all.iter().enumerate().map(|(n, (value, name))| Choice {
        key: format!("set-pick-{n}"),
        label: name.clone(),
        on: Some(value == now),
        ..Choice::default()
    });
    let choices = choices.collect();
    let acts: Vec<To> = all.into_iter().map(|(value, _)| to(value)).collect();
    pick_one(
        k,
        layer,
        &format!("{key}-menu"),
        Anchor::Trigger(trigger),
        SET_MENU_W,
        is_open,
        choices,
        move |s: &mut State, n, tx: &mut Tx| {
            s.surface = None;
            go(s, tx.clock(), acts[n].clone());
        },
        |s: &mut State| {
            s.surface.take_if(|open| *open == Surface::Choose);
        },
    )
}

/// The names of the values of a setting: the message of each is `<start>-<value>`.
fn named_by(s: &State, start: &str, values: &[&str]) -> Vec<Option_> {
    let name = |v: &&str| ((*v).to_string(), s.i18n.t(&format!("{start}-{v}")));
    values.iter().map(name).collect()
}

/// A line of text over the whole width, which goes out with what is around it.
fn input(s: &State, k: &Kit, name: &str, label: &str, saved: &str, dress: Dress) -> El {
    let (of, had) = (name.to_string(), saved.to_string());
    let edit = s.settings.text(name, saved);
    let input = dress(TextInput::new(&edit))
        .disabled(!s.model.local)
        .on_edit(move |s: &mut State| s.settings.edit(&of, &had));
    field(k, label, input, None).key(format!("set-in-{name}"))
}

type Dress = fn(TextInput) -> TextInput;

/// A line with a whole number, saved with its button or with Return.
fn number(
    s: &State,
    k: &Kit,
    name: &str,
    (title, hint): (String, Option<String>),
    saved: u32,
    (min, max): (u32, u32),
    to: impl Fn(u32) -> Command + Clone + 'static,
) -> El {
    let i = &s.i18n;
    let had = saved.to_string();
    let edit = s.settings.text(name, &had);
    let typed = s.settings.typed(name, &had);
    let good = |t: &str| t.trim().parse().ok().filter(|n| (min..=max).contains(n));
    let wrong = typed.is_some_and(|t| good(t).is_none());
    let (of, saving) = (name.to_string(), name.to_string());
    let old = had.clone();
    let sent = to.clone();
    let send = move |s: &mut State, tx: &mut Tx| {
        let now = s.settings.now(&saving, &old);
        let n = now.trim().parse().ok().filter(|n| (min..=max).contains(n));
        if let Some(n) = n.filter(|_| now != old) {
            save(s, tx.clock(), &saving, sent(n));
        }
    };
    let submit = send.clone();
    let input = TextInput::new(&edit)
        .label(title.clone())
        .invalid(wrong)
        .disabled(!s.model.local)
        .width(Some(SET_NUMBER_W))
        .on_edit(move |s: &mut State| s.settings.edit(&of, &had))
        .on_submit(submit)
        .build(k)
        .key(format!("set-in-{name}"));
    // On its way, there is nothing left to press.
    let unsent = |t: &&str| good(t).is_none_or(|n| !s.model.is_sending(&to(n)));
    let keep = typed.filter(unsent).map(|_| {
        let look = Button::new(i.t("set-permissions-save"));
        let look = look.variant(ButtonVariant::Submit);
        button(
            k,
            &format!("set-save-{name}"),
            look.disabled(wrong).on_press(send),
        )
    });
    let at = s.settings.now(name, &saved.to_string());
    let at: u32 = at.trim().parse().unwrap_or(saved);
    let step = |key: &str, drawn: &'static Icon, says: &str, n: u32| {
        let of = name.to_string();
        let to = to.clone();
        let says = i.ta(says, &[("name", title.as_str().into())]);
        let look = IconButton::new(drawn)
            .label(says)
            .disabled(!s.model.local || n == at)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.settings.put(&of, &n.to_string());
                save(s, tx.clock(), &of, to(n));
            });
        quiet_icon(k, &format!("{key}-{name}"), look)
    };
    let less = at.saturating_sub(1).clamp(min, max);
    let more = at.saturating_add(1).clamp(min, max);
    let less = step("set-less", &icons::MINUS, "set-less", less);
    let more = step("set-more", &icons::PLUS, "set-more", more);
    let bad = i.ta(
        "set-number-bad",
        &[("min", min.into()), ("max", max.into())],
    );
    let hint = if wrong { Some(bad) } else { hint };
    let stepper = row()
        .gap(SP_1)
        .items_center()
        .child(less)
        .child(input)
        .child(more);
    let ends = row().gap(SP_2).items_center().child(stepper).children(keep);
    line(k, title, hint, Some(ends))
}

/// The look of a button of a page. It is off, like everything that changes the Host's computer, when that is another one.
fn looks(
    s: &State,
    words: String,
    off: bool,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> Button {
    Button::new(words)
        .disabled(off || !s.model.local)
        .on_press(act)
}

fn press(
    s: &State,
    k: &Kit,
    key: &str,
    words: String,
    off: bool,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    button(k, key, looks(s, words, off, act))
}

/// The one main action of a form.
fn main_press(
    s: &State,
    k: &Kit,
    key: &str,
    words: String,
    off: bool,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let look = looks(s, words, off, act).variant(ButtonVariant::Submit);
    button(k, key, look)
}

/// A button that sends this command, off while it is on its way.
fn sends(s: &State, k: &Kit, key: &str, words: String, command: Command) -> El {
    let off = s.model.is_sending(&command);
    press(s, k, key, words, off, move |s, tx| {
        write(s, tx.clock(), command.clone());
    })
}

/// A button that asks before it sends this command, in the tone of what does not come back.
fn doubts(s: &State, k: &Kit, key: &str, words: String, command: Command) -> El {
    let off = s.model.is_sending(&command);
    let look = looks(s, words, off, move |s, _| {
        form::doubt(s, command.clone());
    });
    danger(k, key, look)
}

/// A button that puts this in the clipboard, which anybody may.
fn copies(k: &Kit, key: &str, name: String, what: String) -> El {
    let look = Button::new(name).on_press(move |_: &mut State, tx: &mut Tx| tx.copy(what.clone()));
    button(k, key, look)
}

fn faint(k: &Kit, words: String) -> El {
    look::said(k, words, k.c.text_muted)
}

fn warns(k: &Kit, words: String) -> El {
    look::said(k, words, k.c.warning.fg)
}

/// The projects of the list: the folder and what it is called.
fn projects(s: &State) -> Vec<Option_> {
    let all = s.model.grouped().map_or(&[][..], |p| &p.projects);
    let name = |p: &String| (p.clone(), crate::project::name(s, p));
    all.iter().map(name).collect()
}

/// What a rule or a file is of: a project, or all of them.
fn scope(s: &State, project: Option<&str>) -> String {
    match project {
        Some(p) => folder(p).to_string(),
        None => s.i18n.t("set-permissions-global"),
    }
}

/// The engines of this computer: the code and the name.
fn engines(s: &State) -> Vec<Option_> {
    let all = s.model.set.accounts.shown().into_iter();
    let all = all.flat_map(|a| &a.engines);
    all.map(|e| (e.agent.clone(), e.name.clone())).collect()
}

fn title(k: &Kit, words: String) -> El {
    text(words).font(k.ty.ui).color(k.c.text_base).wrap()
}
