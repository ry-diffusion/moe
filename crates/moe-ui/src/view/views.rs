//! The page "Views" (ADR 0197): the list with the last picture of each, and one of them live, to look at and to touch.

use moe_engine::wire::{Input, Size};
use moe_kit::beside as look;
use moe_kit::button::{button, danger, quiet_icon, small};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::controls::{switch, tabs};
use moe_kit::dialog::dialog;
use moe_kit::icons;
use moe_kit::menu::{Anchor, Choice, pick_one};
use moe_kit::nav::tight;
use moe_kit::settings::{ends, line, segments};
use moe_kit::{BAR_PROJECT_W, SP_2, SP_3, TOUCH_SLOP, Width, bar_h, width};
use moe_proto::{
    Command, Reason, ViewAct, ViewDriver, ViewInfo, ViewKind, ViewMode, ViewShape, ViewShare,
};
use rune::{El, Key, Phase, PointerKind, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, Switch, TextInput};

use super::browser::{list as list_of_all, tool};
use super::conversation::{bar_of, framed};
use super::panel::design;
use super::settings::general::engine_files;
use super::settings::machines::folds;
use crate::app::{State, Surface};
use crate::beside::{Answer, Ask};
use crate::browser::{EngineHas, OWN, may_open};
use crate::project;
use crate::settings::{Page, form};
use crate::tabs::InTab;
use crate::talk::Picture;
use crate::tree::{ViewId, live_in};
use crate::views as act;

/// The part that has the keyboard.
const SCREEN: &str = "view-screen";

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let live = act::looked_at(s);
    let ends = match (live, &s.views.saved) {
        (Some(view), _) if !view.kind.is_page() && !narrow(k) => app_tools(s, k, view),
        (None, None) if !s.views.fresh && !s.views.results => vec![plus(s, k)],
        _ => Vec::new(),
    };
    let bar = bar_of(s, k, layer, said(s, k, live), ends);
    let inside = match (live, &s.views.saved) {
        (Some(view), _) if view.view >= OWN => super::browser::page(s, k, view),
        (Some(view), _) => one(s, k, layer, view),
        (_, Some(view)) => super::result::saved(s, k, view),
        _ if s.views.fresh => fresh(s, k),
        _ if s.views.results => results(s, k),
        _ => list(s, k),
    };
    let body = col()
        .key("views-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(bar_h(k))
        .child(inside);
    framed(s, k, "views", bar, body)
}

fn name(s: &State, view: &ViewInfo) -> String {
    if view.title.is_empty() {
        s.i18n.t("view-untitled")
    } else {
        view.title.clone()
    }
}

/// The project and what is on screen, as over the other pages. What is no page of a site says what it is.
fn said(s: &State, k: &Kit, live: Option<&ViewInfo>) -> Vec<El> {
    let (i, m) = (&s.i18n, &s.model);
    let of = live.and_then(|v| act::project_of(s, v));
    let of = of.or_else(|| m.focused().map(String::from));
    let here = match (live, &s.views.saved) {
        (Some(view), _) => {
            let kind = match view.kind {
                ViewKind::Device => Some("view-phone"),
                _ => view.design.is_some().then_some("view-design"),
            };
            let name = name(s, view);
            match kind {
                Some(kind) => i.ta(
                    "view-of-kind",
                    &[("name", name.into()), ("kind", i.t(kind).into())],
                ),
                None => name,
            }
        }
        (_, Some(saved)) => saved.title.clone(),
        _ if s.views.fresh => i.t("view-new"),
        _ if s.views.results => i.t("results-title"),
        _ => i.t("view-title"),
    };
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let of = of.map(|of| {
        [
            words(project::name(s, &of), k.c.text_muted).max_w(BAR_PROJECT_W),
            words("/".into(), k.c.text_faint),
        ]
    });
    let here = words(here, k.c.text_base).shrink();
    of.into_iter().flatten().chain([here]).collect()
}

/// The way to a new tab.
fn plus(s: &State, k: &Kit) -> El {
    let name = s.i18n.t("view-new");
    let look = IconButton::new(&icons::PLUS)
        .label(name.clone())
        .on_press(|s: &mut State, tx: &mut Tx| act::new(s, tx));
    quiet_icon(k, "view-new", look).help(name)
}

fn close(s: &State, k: &Kit) -> El {
    let what = ("view-close", &icons::X, "web-close-page");
    tool(s, k, what, false, |s, _| {
        if let Some(view) = s.views.open {
            act::send(s, Command::CloseView { view });
            act::leave(s);
        }
    })
}

/// The page goes back to the agent it was taken from. One that is of no conversation was taken from nobody.
fn give(s: &State, k: &Kit, view: &ViewInfo) -> Option<El> {
    let taken = view.driver == ViewDriver::Person && view.session_id.is_some();
    taken.then(|| {
        small(k, "view-give", s.i18n.t("web-give"), |b| {
            b.on_press(|s: &mut State, _: &mut Tx| act::act(s, ViewAct::Give))
        })
    })
}

/// The way to let others see it. While they are let in it says so, and how many are there.
fn share(s: &State, k: &Kit, view: &ViewInfo) -> El {
    let i = &s.i18n;
    let press = |s: &mut State| act::ask_to_share(s);
    match &view.shared {
        Some(on) => small(
            k,
            "view-share",
            i.ta(
                if narrow(k) {
                    "share-on-short"
                } else {
                    "share-on"
                },
                &[("n", on.guests.len().into())],
            ),
            |b| b.on_press(press),
        ),
        None => {
            let look = IconButton::new(&icons::SHARE_NETWORK).label(i.t("share-view"));
            quiet_icon(k, "view-share", look.on_press(press)).help(i.t("share-view"))
        }
    }
}

/// What it is to share the view that is looked at, then its link and who is in.
pub(super) fn sharing(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let view = act::looked_at(s).filter(|v| v.view < OWN);
    let open = s.surface == Some(Surface::Share) && view.is_some();
    let on = view.and_then(|v| v.shared.as_ref());
    let title = i.t("share-title");
    let shut = |s: &mut State| crate::board::shut(s);
    let busy = s.views.shares.is_some();
    let no_account = s.views.no_link.as_ref().map(|e| e.reason) == Some(Some(Reason::NoAccount));
    let closes = |key: &str, name: &str, look: ButtonVariant, press: fn(&mut State, &mut Tx)| {
        let b = Button::new(i.t(name)).variant(look).disabled(busy);
        button(k, key, b.on_press(press)).press_on_return()
    };
    dialog(k, layer, window, "share", &title, open, |d| {
        let no = button(k, "share-no", Button::new(i.t("ask-cancel")).on_press(shut));
        let (said, inside, foot): (String, Vec<El>, Vec<El>) = match (on, &s.views.no_link) {
            (Some(on), _) => {
                let at = moe_core::sleep::clock(on.until, None);
                let who = on.guests.iter().map(|g| (g.n, g.name.clone()));
                let link = Some(on.link.clone()).filter(|l| !l.is_empty());
                let here = if on.guests.is_empty() {
                    look::about(k, i.t("share-nobody"))
                } else {
                    look::guests(k, who)
                };
                let each = view.is_some_and(act::runs_there);
                let ways = ways(s, k, on, each, busy);
                let shown = link.clone().map(|l| look::address(k, l));
                let end = Button::new(i.t("share-end")).disabled(busy);
                let end = end.on_press(|s: &mut State, _: &mut Tx| act::share(s, None));
                let copy = link.map(|link| {
                    let copy = Button::new(i.t("share-copy")).variant(ButtonVariant::Submit);
                    let copy =
                        copy.on_press(move |_: &mut State, tx: &mut Tx| tx.copy(link.clone()));
                    button(k, "share-copy", copy).press_on_return()
                });
                let foot = vec![danger(k, "share-end", end)];
                (
                    i.ta("share-until", &[("at", at.into())]),
                    (shown.into_iter().chain(ways))
                        .chain([here])
                        .chain(on.direct.map(|on| direct(s, k, on, busy)))
                        .collect(),
                    foot.into_iter().chain(copy).collect(),
                )
            }
            (None, Some(_)) if no_account => {
                let join = closes(
                    "share-join",
                    "act-account-join",
                    ButtonVariant::Submit,
                    |s, tx| {
                        s.surface = None;
                        form::open(s, tx.clock(), Some(Page::Devices));
                        form::join_account(s, tx.clock());
                    },
                );
                let join = s.model.local.then_some(join);
                let foot = std::iter::once(no).chain(join).collect();
                (i.t("share-no-account"), Vec::new(), foot)
            }
            (None, why) => {
                let yes = closes("share-yes", "share-yes", ButtonVariant::Submit, |s, _| {
                    act::share(s, Some(ViewMode::Together));
                });
                let why = why.as_ref().map(|e| look::hint(k, e.message.clone()));
                (i.t("share-why"), why.into_iter().collect(), vec![no, yes])
            }
        };
        let foot = row().gap(SP_2).children(foot);
        let d = if inside.is_empty() {
            d
        } else {
            d.body_padded(true)
                .body_scrollable(true)
                .child(col().w_full().gap(SP_3).children(inside))
        };
        d.description(said)
            .footer(foot)
            .focus_return("view-share")
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

/// Where the others point, over the page.
fn others(s: &State, k: &Kit, no: u16) -> Vec<El> {
    let v = &s.views;
    // Over the page itself: not where it is still waited for.
    let shown = v.surface.as_ref().is_some_and(|(of, _)| *of == no)
        || v.shown.as_ref().is_some_and(|p| p.view == no);
    let Some(room) = v.room.filter(|_| shown) else {
        return Vec::new();
    };
    let all = v.others.iter().filter_map(|w| w.at.map(|at| (w, at)));
    all.map(|(w, at)| {
        let at = look::placed((room.width, room.height), v.others_in, at);
        look::pointer(k, w.n, w.name.clone(), at)
    })
    .collect()
}

/// The window's bar has room for the name alone.
fn narrow(k: &Kit) -> bool {
    width(k) == Width::Compact || tight(k)
}

/// Whether they may reach the computer with nothing between, which shows them its address (card MOE-1406). It is on, and folded: few change it.
fn direct(s: &State, k: &Kit, on: bool, busy: bool) -> El {
    let (open, head) = folds(s, k, "share-more", s.i18n.t("share-more"));
    if !open {
        return head;
    }
    let title = s.i18n.t("share-direct");
    let look = Switch::new(on)
        .label(title.clone())
        .hide_label()
        .disabled(busy)
        .on_toggle(move |s: &mut State| act::go_direct(s, !on));
    let about = s.i18n.t("share-direct-about");
    let line = line(k, title, Some(about), Some(switch(k, "share-direct", look)));
    col().w_full().gap(SP_2).child(head).child(line)
}

/// How the others are in it, and whose turn it is while it is presented (card MOE-1390).
fn ways(s: &State, k: &Kit, on: &ViewShare, each: bool, busy: bool) -> Vec<El> {
    let i = &s.i18n;
    let all = [
        (ViewMode::Together, "together"),
        (ViewMode::Turns, "turns"),
        (ViewMode::Each, "each"),
    ];
    // Only a program of that computer can be opened by each one: a page of the network is theirs already.
    let all = all
        .into_iter()
        .filter(|(m, _)| each || *m != ViewMode::Each);
    let (modes, names): (Vec<_>, Vec<_>) = all.unzip();
    let labels: Vec<String> = names.iter().map(|n| i.t(&format!("share-{n}"))).collect();
    let keys: Vec<String> = names.iter().map(|n| format!("share-mode-{n}")).collect();
    let now = modes.iter().position(|m| *m == on.mode).unwrap_or(0);
    let about = i.t(&format!("share-{}-about", names[now]));
    let title = i.t("share-mode");
    let pick = move |s: &mut State, n: usize, _: &mut Tx| act::share(s, modes.get(n).copied());
    let ways = segments(k, "share-mode", &title, (&labels, &keys), now, busy, pick);
    let mut out = vec![ways, look::about(k, about)];
    if on.mode == ViewMode::Turns {
        let name = |n: u8| {
            let of = on.guests.iter().find(|g| g.n == n);
            of.map_or_else(|| i.t("share-you"), |g| g.name.clone())
        };
        let mut said = i.ta("share-turn", &[("name", name(on.turn).into())]);
        if !on.line.is_empty() {
            let line: Vec<String> = on.line.iter().map(|n| name(*n)).collect();
            said = format!(
                "{said} {}",
                i.ta("share-line", &[("names", line.join(", ").into())])
            );
        }
        let give = |key: &str, words: String, to: Option<u8>| {
            small(k, key, words, |b| {
                b.disabled(busy)
                    .on_press(move |s: &mut State| act::pass_turn(s, to))
            })
        };
        let next = on.line.first().map(|n| {
            let to = [("name", name(*n).into())];
            give("share-next", i.ta("share-next", &to), None)
        });
        let back = (on.turn != 0).then(|| give("share-back", i.t("share-back"), Some(0)));
        out.push(look::plain(k, said).key("share-turn"));
        let gives: Vec<El> = next.into_iter().chain(back).collect();
        if !gives.is_empty() {
            out.push(ends(gives));
        }
    }
    out
}

/// An app has no address and goes nowhere: what is done to it is at the end of the window's bar, or under it where that is narrow.
fn app_tools(s: &State, k: &Kit, view: &ViewInfo) -> Vec<El> {
    // The arrow of a phone goes to the list already.
    let all = (width(k) != Width::Compact).then(|| list_of_all(s, k));
    let design = view.project.as_deref().zip(view.design.as_deref());
    let saves = design.map(|(of, path)| design::saves(s, k, of, path));
    let saves = saves.into_iter().flatten();
    let ends = give(s, k, view).into_iter().chain(saves);
    let ends = ends.chain([share(s, k, view)]).chain(all);
    ends.chain([close(s, k)]).collect()
}

/// Of which session it is, and who drives it.
fn about(s: &State, view: &ViewInfo) -> String {
    let session = view.session_id.as_ref();
    let session = session.and_then(|id| s.model.session(id));
    let driver = match view.driver {
        ViewDriver::Agent => Some(s.i18n.t("view-agent")),
        ViewDriver::Person => Some(s.i18n.t("view-person")),
        ViewDriver::Nobody => None,
    };
    let url = view.kind.is_page().then(|| view.url.clone());
    let url = url.or(view.design.clone());
    let all = [session.map(|r| r.title.clone()), driver, url];
    all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// The tabs that are open now: of the project of the list, or of all of them when it is of all.
fn list(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let m = &s.model;
    let live: Vec<&ViewInfo> = match m.focused() {
        Some(of) => live_in(&m.live_views, m.listed(), m.grouped(), of).collect(),
        None => m.live_views.iter().collect(),
    };
    if live.is_empty() {
        return empty(k, "views-none", &icons::LAPTOP, i.t("view-none"), None);
    }
    let rows = live.into_iter().map(|view| {
        let no = view.view;
        let row_of = ListRow {
            title: name(s, view),
            detail: Some(about(s, view)),
            ..ListRow::default()
        };
        let row_of = list_row(k, "views", &format!("view-{no}"), row_of)
            .on_press(move |s: &mut State| s.views.open = Some(no));
        look::small_view(k, s.views.thumbs.get(&no), row_of)
    });
    look::scrolls("views-list", look::lines(rows.collect()))
}

/// A new tab before it has an address.
fn fresh(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let all = IconButton::new(&icons::COLUMNS)
        .label(i.t("view-all"))
        .on_press(|s: &mut State| s.views.fresh = false);
    let all = quiet_icon(k, "view-list", all).help(i.t("view-all"));
    let hint = if may_open(s) {
        i.t("web-address")
    } else {
        "localhost:3000".into()
    };
    let address = TextInput::new(&s.views.address)
        .label(i.t("web-address"))
        .placeholder(hint)
        .width(None)
        .plain()
        .on_edit(|s: &mut State| {
            s.views.refused = false;
            &mut s.views.address
        })
        .on_submit(|s: &mut State, tx: &mut Tx| act::go_new(s, tx.clock()));
    let address = address.build(k).key("view-new-address");
    let address = look::typed(k, "view-new-box".into(), address);
    let needs = needs(s, k);
    let said = match &s.views.trouble {
        Some(_) if !s.model.local => i.t("view-no-engine"),
        Some(why) => why.clone(),
        None if s.views.refused => i.t("view-refused"),
        None if may_open(s) => i.t("view-new-any"),
        None => i.t("view-new-hint"),
    };
    let shapes = (width(k) != Width::Compact).then(|| shapes(s, k, s.views.phone));
    let bar = [Some(all), Some(address), shapes].into_iter().flatten();
    let bar = look::bar("view-new-bar", bar.collect());
    let under = needs.unwrap_or_else(|| look::hint(k, said));
    let of = s.model.focused().unwrap_or_default();
    let known = s.model.beside.answer(&Ask::DesignFiles(of.into()));
    let some = matches!(known, Some(Answer::DesignFiles(f)) if !f.files.is_empty());
    let designs = some.then(|| design::files(s, k, of));
    let ports = ports(s, k);
    let inside = col().w_full().child(bar).child(under);
    let inside = inside.children(ports).children(designs);
    look::scrolls("view-new-page", inside)
}

/// What the tests and the agents of the project left.
fn results(s: &State, k: &Kit) -> El {
    let (i, m) = (&s.i18n, &s.model);
    let rows = m.saved_views().iter().map(|view| {
        let id = ViewId::Saved(view.id);
        let talk = m.session(&view.session_id).map(|t| t.title.clone());
        let ran = view.ran.then(|| i.t("view-ran"));
        let steps = i.ta("view-steps", &[("n", view.steps.into())]);
        let failed = (view.failed > 0).then(|| i.ta("view-failed", &[("n", view.failed.into())]));
        let about = [failed, ran.or(talk), Some(steps)].into_iter().flatten();
        let row_of = ListRow {
            title: view.title.clone(),
            detail: Some(about.collect::<Vec<_>>().join(" · ")),
            ..ListRow::default()
        };
        let key = format!("view-saved-{}", view.id);
        let first = view.picture.clone();
        let first = first.and_then(|p| s.images.get(&Picture::Content(p)));
        let row_of = list_row(k, "views", &key, row_of)
            .on_press(move |s: &mut State, tx: &mut Tx| act::show(s, tx.clock(), id));
        look::small_view(k, first, row_of)
    });
    look::scrolls("results-list", look::lines(rows.collect()))
}

/// The servers that run on this computer: one press opens each.
fn ports(s: &State, k: &Kit) -> Option<El> {
    let all = &s.model.ports;
    let ports = all.iter().map(|(port, program)| {
        let at = format!("localhost:{port}");
        let name = crate::browser::name_of(*port, program);
        small(k, &format!("web-port-{port}"), name, |b| {
            b.on_press(move |s: &mut State, tx: &mut Tx| {
                s.views.address.replace_text(at.clone());
                act::go_new(s, tx.clock());
            })
        })
    });
    let title = look::part(k, s.i18n.t("web-ports"), None);
    let ports = look::parts(vec![look::buttons(ports.collect())]);
    (!all.is_empty()).then(|| col().w_full().child(title).child(ports))
}

/// What is missing on this computer to draw a page, and the way to get it, where the page would be. `None`: nothing is, or the computer is
/// another one.
fn needs(s: &State, k: &Kit) -> Option<El> {
    let engine = s.browser.engine.as_ref().filter(|_| s.model.local)?;
    let there = matches!(engine.has(), EngineHas::Installed { .. });
    let (said, does) = if !there {
        let (said, does) = engine_files(s, k)?;
        (format!("{} {said}", s.i18n.t("view-needs")), does)
    } else if !engine.on() {
        let on = small(k, "view-engine-on", s.i18n.t("view-engine-on"), |b| {
            b.on_press(|s: &mut State| {
                if let Some(engine) = &s.browser.engine {
                    engine.set_on(true);
                }
            })
        });
        (s.i18n.t("view-engine-off"), Some(on))
    } else {
        return None;
    };
    Some(empty(k, "view-needs", &icons::DOWNLOAD_SIMPLE, said, does))
}

/// As what device a tab is seen.
fn shapes(s: &State, k: &Kit, phone: bool) -> El {
    let labels = ["view-computer", "view-phone"].map(|key| s.i18n.t(key));
    tabs(k, "view-shape", &labels, usize::from(phone), |s, n, _| {
        act::shape(s, n == 1)
    })
}

/// How large its page is: as the window lets it, or of a size of its own, which the next ones are given too (card MOE-1413).
fn sizes(s: &State, k: &Kit, layer: &mut Vec<El>, view: &ViewInfo) -> El {
    let i = &s.i18n;
    let name = i.t("view-size");
    let look = IconButton::new(&icons::ARROWS_OUT)
        .label(name.clone())
        .on_press(|s: &mut State| s.toggle(Surface::ViewSize));
    let button = quiet_icon(k, "view-size", look).help(name);
    let now = view.size.filter(|_| view.shape == ViewShape::Computer);
    let high = now.map_or(act::HEIGHTS[2], |(_, h)| h);
    let its = |of| now.is_some_and(|now| now == act::sized(of, now.1));
    let ratio = act::RATIOS.into_iter().find(|of| its(*of));
    let words = |(w, h): (u16, u16)| format!("{w} × {h}");
    let free = Choice {
        key: "view-size-free".into(),
        label: i.t("view-size-free"),
        about: Some(i.t("view-size-free-about")),
        head: Some(i.t("view-ratio")),
        on: Some(now.is_none() && view.shape == ViewShape::Computer),
        ..Choice::default()
    };
    let mut all = vec![(free, None)];
    for of in act::RATIOS {
        let size = act::sized(of, high);
        let choice = Choice {
            key: format!("view-ratio-{}-{}", of.0, of.1),
            label: format!("{}:{}", of.0, of.1),
            about: Some(words(size)),
            on: Some(ratio == Some(of)),
            ..Choice::default()
        };
        all.push((choice, Some(size)));
    }
    for (n, h) in act::HEIGHTS.into_iter().enumerate() {
        let size = act::sized(ratio.unwrap_or(act::RATIOS[0]), h);
        let choice = Choice {
            key: format!("view-high-{h}"),
            label: format!("{h}p"),
            about: Some(words(size)),
            head: (n == 0).then(|| i.t("view-resolution")),
            on: Some(now == Some(size)),
            part: 1,
            ..Choice::default()
        };
        all.push((choice, Some(size)));
    }
    let (choices, to): (Vec<_>, Vec<_>) = all.into_iter().unzip();
    pick_one(
        k,
        layer,
        "view-size-menu",
        Anchor::Trigger(button),
        0.0,
        s.surface == Some(Surface::ViewSize),
        choices,
        move |s: &mut State, n, _: &mut Tx| {
            s.surface = None;
            act::resize(s, to[n]);
        },
        |s: &mut State| {
            s.surface.take_if(|open| *open == Surface::ViewSize);
        },
    )
}

fn one(s: &State, k: &Kit, layer: &mut Vec<El>, view: &ViewInfo) -> El {
    let i = &s.i18n;
    let address = TextInput::new(&s.views.address)
        .label(i.t("web-address"))
        .placeholder(view.url.clone())
        .width(None)
        .plain()
        .on_edit(|s: &mut State| {
            s.views.refused = false;
            &mut s.views.address
        })
        .on_submit(|s: &mut State, _: &mut Tx| {
            match moe_core::web::agent_address(&s.views.address.text) {
                Ok(url) => {
                    s.views.address.text.clear();
                    act::act(s, ViewAct::Go(url));
                }
                // The words stay, to be put right.
                Err(_) => s.views.refused = true,
            }
        });
    let (list, close) = (list_of_all(s, k), close(s, k));
    let back = ("view-back", &icons::CARET_LEFT, "web-back");
    let forward = ("view-forward", &icons::CARET_RIGHT, "web-forward");
    let reload = ("view-reload", &icons::ARROW_CLOCKWISE, "web-reload");
    let mut moves = vec![
        tool(s, k, back, false, |s, _| act::act(s, ViewAct::Back)),
        tool(s, k, forward, false, |s, _| act::act(s, ViewAct::Forward)),
        tool(s, k, reload, false, |s, _| act::act(s, ViewAct::Reload)),
    ];
    let address = look::typed(k, "view-address".into(), address.build(k));
    let give = give(s, k, view);
    let shapes = shapes(s, k, view.shape == ViewShape::Phone);
    let bars = if !view.kind.is_page() {
        let mut all = vec![look::space()];
        all.extend(app_tools(s, k, view));
        let under = narrow(k).then(|| look::bar("view-bar", all));
        under.into_iter().collect()
    // A phone has no room for all of it in one line.
    } else if width(k) == Width::Compact {
        // Its own room is the one of a phone already.
        moves.push(look::space());
        moves.extend(give);
        moves.push(share(s, k, view));
        vec![
            look::bar("view-bar", vec![list, address, close]),
            look::bar("view-moves", moves),
        ]
    } else {
        let mut all = vec![list];
        all.extend(moves);
        all.push(address);
        all.push(shapes);
        all.push(sizes(s, k, layer, view));
        all.extend(give);
        all.push(share(s, k, view));
        all.push(close);
        vec![look::bar("view-bar", all)]
    };
    let types = width(k) == Width::Compact && !view.blocked;
    let whole = col().w_full().h_full().min_h(0.0);
    let refused = s.views.refused.then(|| look::hint(k, i.t("view-refused")));
    let whole = whole.children(bars).children(refused);
    let whole = whole.child(screen(s, k, view));
    // A phone's keyboard comes up for a field, and for nothing else.
    whole.children(types.then(|| keyboard(s, k)))
}

/// The design an agent draws in, live beside its conversation: what is drawn there is seen as it is, and the person may draw too.
pub(super) fn beside(s: &State, k: &Kit, key: &str, view: &ViewInfo) -> El {
    let i = &s.i18n;
    let (project, file) = (view.project.as_deref(), view.design.as_deref());
    let (project, path) = (project.unwrap_or_default(), file.unwrap_or_default());
    let file = path.rsplit('/').next().unwrap_or_default();
    // Its own agent is the one of the conversation beside it: only a helper is named.
    let of = view.drawn.as_deref().filter(|of| *of != key);
    let who = of.and_then(|of| s.model.session(of));
    let who = who.map(|w| moe_core::persona::parts(&w.title).0.to_string());
    let said = match who {
        Some(who) => i.ta(
            "design-drawn-by",
            &[("file", file.into()), ("who", who.into())],
        ),
        None => file.to_string(),
    };
    let whole = ("design-whole", &icons::ARROWS_OUT, "design-whole");
    let whole = tool(s, k, whole, false, |s, tx| {
        if let Some(no) = act::beside(s) {
            act::show(s, tx.clock(), ViewId::Live(no));
        }
    });
    let all = [look::said(k, said)].into_iter();
    let all = all.chain(design::saves(s, k, project, path)).chain([whole]);
    let bar = look::bar("design-live", all.collect());
    let page = col().w_full().h_full().min_h(0.0);
    page.child(bar).child(screen(s, k, view))
}

/// What a view shows now, to look at and to touch, or what it needs to be seen.
fn screen(s: &State, k: &Kit, view: &ViewInfo) -> El {
    let (i, no) = (&s.i18n, view.view);
    let surface = s.views.surface.as_ref().filter(|(of, _)| *of == no);
    let picture = match surface {
        Some((_, surface)) => el()
            .w_full()
            .h_full()
            .native_surface(surface, SurfaceFit::Fit),
        None => {
            // Until the first picture of now comes, the last one there was.
            let now = s.views.shown.as_ref().filter(|p| p.view == no);
            let last = now.map(|p| &p.image).or(s.views.thumbs.get(&no));
            let rests = s.model.parked && s.views.rests(no);
            let said = match &view.trouble {
                _ if view.blocked => i.t("view-no-engine"),
                Some(why) => i.ta("view-trouble", &[("why", why.as_str().into())]),
                None if rests => i.t("view-rests"),
                None => i.t("view-waiting"),
            };
            let comes = view.trouble.is_none() && !view.blocked && !rests;
            let over = if comes { look::waits } else { look::hint };
            let says = last.is_none() || view.trouble.is_some() || rests;
            look::live(last).children(says.then(|| over(k, said)))
        }
    };
    match view.blocked.then(|| needs(s, k)).flatten() {
        Some(needs) => needs,
        None => {
            let page = touched(k, picture.label(name(s, view)));
            let page = el().w_full().h_full().child(page);
            look::framed_page(page.children(others(s, k, no)))
        }
    }
}

/// What a finger or a pointer does over the picture, told in the page's own points.
fn touched(k: &Kit, picture: El) -> El {
    fn say(s: &mut State, input: Input) {
        s.views.input(input);
    }
    let tab = k.ext::<InTab>().0;
    picture
        .key(SCREEN)
        .focusable(true)
        .on_layout_tx(move |s: &mut State, [_, _, width, height], tx| {
            let scale = tx.scale();
            let room = Size {
                width: width as u32,
                height: height as u32,
                scale,
            };
            if !tab.is_some_and(|no| s.tabs.view_has(no, room)) {
                s.views.room = Some(room);
            }
        })
        .on_key(|s: &mut State, e, _| {
            let input = match &e.key {
                _ if e.mods.cmd || e.mods.ctrl => return false,
                Key::Text(words) => Input::Text(words.to_string()),
                Key::Enter => Input::Key("Enter".into()),
                Key::Tab => Input::Key("Tab".into()),
                Key::Escape => Input::Key("Escape".into()),
                Key::Backspace => Input::Key("Backspace".into()),
                Key::Up => Input::Key("ArrowUp".into()),
                Key::Down => Input::Key("ArrowDown".into()),
                Key::Left => Input::Key("ArrowLeft".into()),
                Key::Right => Input::Key("ArrowRight".into()),
                _ => return false,
            };
            say(s, input);
            true
        })
        .on_focus_change(|s: &mut State, there, _: &mut Tx| s.views.focused = there)
        .on_wheel(|s: &mut State, w, _| {
            let (x, y) = s.views.point(w.x, w.y);
            // The wheel says where the content goes; the page, where the view goes.
            say(
                s,
                Input::Wheel {
                    x,
                    y,
                    dx: -w.dx,
                    dy: -w.dy,
                },
            );
            true
        })
        .on_pointer_move_local(|s: &mut State, p, _| {
            if p.pointer_kind() == PointerKind::Mouse {
                let (x, y) = s.views.point(p.x, p.y);
                say(s, Input::Move { x, y });
            }
        })
        .on_long_press(|s: &mut State, p, _| {
            if p.pointer_kind() != PointerKind::Mouse {
                let (x, y) = s.views.point(p.x, p.y);
                say(s, Input::Context { x, y });
            }
        })
        .on_secondary_press(|s: &mut State, p, _| {
            let (x, y) = s.views.point(p.x, p.y);
            say(s, Input::Context { x, y });
        })
        .on_drag(|s: &mut State, d, _| {
            let (x, y) = s.views.point(d.x, d.y);
            if d.pointer_kind() == PointerKind::Mouse {
                return match d.phase {
                    Phase::Down => say(s, Input::Down { x, y }),
                    Phase::Up => say(s, Input::Up { x, y }),
                    Phase::Move => say(s, Input::Move { x, y }),
                };
            }
            // A finger: it scrolls as it goes, and one that stayed is a press. `data_xy` is how far it was.
            match d.phase {
                Phase::Down => (s.views.scrolling, d.data_xy) = (false, [d.dx, d.dy]),
                Phase::Move => {
                    if !s.views.scrolling && d.dx.hypot(d.dy) <= TOUCH_SLOP {
                        return;
                    }
                    let (by_x, by_y) = s.views.point(d.data_xy[0] - d.dx, d.data_xy[1] - d.dy);
                    let (none_x, none_y) = s.views.point(0.0, 0.0);
                    (s.views.scrolling, d.data_xy) = (true, [d.dx, d.dy]);
                    say(
                        s,
                        Input::Wheel {
                            x,
                            y,
                            dx: by_x - none_x,
                            dy: by_y - none_y,
                        },
                    );
                }
                Phase::Up if !s.views.scrolling && !d.cancelled() => {
                    say(s, Input::Down { x, y });
                    say(s, Input::Up { x, y });
                }
                Phase::Up => {}
            }
        })
}

fn keyboard(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let field = TextInput::new(&s.views.keys)
        .label(i.t("view-type"))
        .placeholder(i.t("view-type"))
        .width(None)
        .on_edit(|s: &mut State| &mut s.views.keys)
        .on_submit(|s: &mut State, _: &mut Tx| {
            let words = std::mem::take(&mut s.views.keys.text);
            // With nothing written it is the Enter of the page.
            s.views.input(if words.is_empty() {
                Input::Key("Enter".into())
            } else {
                Input::Text(words)
            });
        });
    let erase = IconButton::new(&icons::CARET_LEFT)
        .label(i.t("view-erase"))
        .on_press(|s: &mut State| s.views.input(Input::Key("Backspace".into())));
    let field = field.build(k).key("view-type").grow(1.0);
    look::bar("view-keys", vec![field, quiet_icon(k, "view-erase", erase)])
}
