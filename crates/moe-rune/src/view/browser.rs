//! The pages this window has of its own, each a view: the person's tabs, with a bar and the page under it, and an agent's where the Host has no
//! engine.

use moe_kit::beside as look;
use moe_kit::button::{quiet_icon, small};
use moe_kit::check::CUT;
use moe_kit::containers::empty;
use moe_kit::floating::toolbar;
use moe_kit::icons;
use moe_kit::{Width, width};
use moe_proto::ViewInfo;
use rune::{Cursor, El, Icon, Key, NativeSurface, Phase, SurfaceFit, Tx, col, el, text};
use rune_kit::{IconButton, Kit, TextInput};

use crate::agent_browser::{self as agents, PageInput};
use crate::app::State;
use crate::browser::{self as act, Failed, Go, Hand, Held, Shape, Tab};

pub(super) fn tool(
    s: &State,
    k: &Kit,
    (key, icon, name): (&str, &'static Icon, &str),
    off: bool,
    press: fn(&mut State, &mut Tx),
) -> El {
    let name = s.i18n.t(name);
    let look = IconButton::new(icon).label(name.clone());
    quiet_icon(k, key, look.disabled(off).on_press(press)).help(name)
}

pub(super) fn list(s: &State, k: &Kit) -> El {
    let what = ("view-list", &icons::COLUMNS, "view-all");
    tool(s, k, what, false, |s, _| crate::views::list(s))
}

fn shut(s: &State, k: &Kit) -> El {
    let what = ("view-close", &icons::X, "web-close-page");
    tool(s, k, what, false, |s, _| {
        if let Some(no) = s.views.open {
            crate::views::leave(s);
            act::close(s, no);
        }
    })
}

/// What drew the page ended.
fn ended(s: &State, k: &Kit, again: fn(&mut State)) -> El {
    let button = small(k, "web-restart", s.i18n.t("web-restart"), |b| {
        b.on_press(move |s: &mut State, _: &mut Tx| again(s))
    });
    let said = s.i18n.t("web-gone");
    empty(k, "web-gone", &icons::WARNING_CIRCLE, said, Some(button))
}

pub(super) fn page(s: &State, k: &Kit, view: &ViewInfo) -> El {
    let whole = col().w_full().h_full().min_h(0.0);
    match act::tab(s) {
        Some(tab) => whole.children(persons(s, k, tab)),
        None => whole.children(agents_page(s, k, view)),
    }
}

fn agents_page(s: &State, k: &Kit, view: &ViewInfo) -> Vec<El> {
    let Some(a) = agents::shown(s) else {
        return Vec::new();
    };
    let i = &s.i18n;
    let said = match &a.last {
        Some((words, what)) => i.ta(words, &[("what", what.as_str().into())]),
        None => String::new(),
    };
    let said = text(said).font(k.ty.small).color(k.c.text_faint);
    let give = a.taken.then(|| {
        small(k, "web-give", i.t("web-give"), |b| {
            b.on_press(|s: &mut State, _: &mut Tx| agents::give_back(s))
        })
    });
    let mut bar = vec![
        list(s, k),
        said.truncate().grow(1.0).shrink().trace_name(CUT),
    ];
    bar.extend(give);
    bar.push(shut(s, k));
    let taken = a.taken.then(|| look::note(k, i.t("web-taken")));
    let page = match a.surface {
        _ if a.gone => ended(s, k, agents::restart),
        Some(surface) => drawn_here(&surface, view.session_id.as_deref().unwrap_or_default()),
        None => look::page(a.slot),
    };
    let bar = look::bar("web-bar", bar);
    [Some(bar), taken, Some(page)]
        .into_iter()
        .flatten()
        .collect()
}

/// A tab of the person's: its bar, and the page under it.
fn persons(s: &State, k: &Kit, b: &Tab) -> Vec<El> {
    let i = &s.i18n;
    let none = !b.has_page();
    let words = TextInput::new(&b.address)
        .label(i.t("web-address"))
        .placeholder(i.t("web-address"))
        .width(None)
        .plain()
        .on_edit(act::address)
        .on_submit(|s: &mut State, _: &mut Tx| act::go(s));
    let back = ("web-back", &icons::CARET_LEFT, "web-back");
    let forward = ("web-forward", &icons::CARET_RIGHT, "web-forward");
    let reload = ("web-reload", &icons::ARROW_CLOCKWISE, "web-reload");
    let ways = vec![
        tool(s, k, back, none, |s, _| act::turn(s, Go::Back)),
        tool(s, k, forward, none, |s, _| act::turn(s, Go::Forward)),
        tool(s, k, reload, none, |s, _| act::turn(s, Go::Reload)),
    ];
    let pick = if b.picking {
        ("web-pick", &icons::X, "web-pick-stop")
    } else {
        ("web-pick", &icons::ARROWS_OUT, "web-pick")
    };
    // What is picked goes to the message of the open conversation.
    let nowhere = none || s.model.open.is_none();
    let outside = ("web-outside", &icons::ARROW_SQUARE_OUT, "web-outside");
    let does = vec![
        tool(s, k, pick, nowhere, |s, _| act::pick(s)),
        tool(s, k, outside, act::outside(s).is_none(), |s, tx| {
            act::open_outside(s, tx.clock());
        }),
    ];
    let name = i.t("web-address");
    let ways = toolbar(k, "web-ways", name.clone(), ways);
    let does = toolbar(k, "web-tools", name, does);
    // A long address goes along as it is typed in.
    let address = look::typed(k, "web-address-box".into(), words.build(k)).trace_name(CUT);
    let bars = if width(k) == Width::Compact {
        vec![
            look::bar("web-bar", vec![list(s, k), address, shut(s, k)]),
            look::bar("web-moves", vec![ways, look::space(), does]),
        ]
    } else {
        let all = vec![list(s, k), ways, address, does, shut(s, k)];
        vec![look::bar("web-bar", all)]
    };
    let page = match (&b.failed, b.surface()) {
        _ if b.gone => ended(s, k, act::restart),
        (Some(why), _) => {
            let said = match why {
                Failed::Silent(at) => i.ta("web-silent", &[("at", at.as_str().into())]),
                Failed::Other(why) => i.ta("web-failed", &[("why", why.as_str().into())]),
                Failed::Refused => i.t("web-refused"),
            };
            let again = small(k, "web-again", i.t("web-again"), |b| {
                b.on_press(|s: &mut State, _: &mut Tx| act::go(s))
            });
            empty(k, "web-failed", &icons::WARNING_CIRCLE, said, Some(again))
        }
        (None, Some(surface)) => theirs(s, b, &surface),
        (None, None) => look::page(&b.slot),
    };
    let goes = look::goes(k, i.t("web-opening"), b.goes.filter(|_| b.failed.is_none()));
    let denied = b.denied.then(|| look::note(k, i.t("web-denied")));
    let mut all = bars;
    all.push(goes);
    all.extend(denied);
    all.push(page);
    all
}

/// A page that is drawn off screen (ADR 0194): its frames, and what the person does over them.
fn drawn_here(surface: &NativeSurface, session: &str) -> El {
    let send = |s: &mut State, input: PageInput| agents::with_page(s, |p| p.input(input));
    let page = el()
        // Another session's page in the same place has to be told its size.
        .key(format!("web-surface-{session}"))
        .w_full()
        .h_full()
        .native_surface(surface, SurfaceFit::Fill)
        .focusable(true)
        .on_layout_tx(|s: &mut State, [_, _, width, height], tx| {
            let scale = tx.scale();
            agents::with_page(s, |p| p.resize(width, height, scale));
        })
        .on_key(move |s: &mut State, e, _| {
            let input = match &e.key {
                _ if e.mods.cmd || e.mods.ctrl => return false,
                Key::Text(words) => PageInput::Text(words.clone()),
                Key::Enter => PageInput::Key("Enter".into()),
                Key::Tab => PageInput::Key("Tab".into()),
                Key::Escape => PageInput::Key("Escape".into()),
                Key::Backspace => PageInput::Key("Backspace".into()),
                Key::Up => PageInput::Key("ArrowUp".into()),
                Key::Down => PageInput::Key("ArrowDown".into()),
                Key::Left => PageInput::Key("ArrowLeft".into()),
                Key::Right => PageInput::Key("ArrowRight".into()),
                _ => return false,
            };
            send(s, input);
            true
        })
        .on_wheel(move |s: &mut State, w, _| {
            // Rune says where the content goes, the page where the view goes.
            let (x, y, dx, dy) = (w.x, w.y, -w.dx, -w.dy);
            send(s, PageInput::Wheel { x, y, dx, dy });
            true
        })
        .on_pointer_move_local(move |s: &mut State, p, _| {
            send(s, PageInput::Move { x: p.x, y: p.y });
        })
        .on_drag(move |s: &mut State, d, _| {
            let (x, y) = (d.x, d.y);
            match d.phase {
                Phase::Down => send(s, PageInput::Down { x, y }),
                Phase::Up => send(s, PageInput::Up { x, y }),
                Phase::Move => send(s, PageInput::Move { x, y }),
            }
        });
    look::framed_page(page)
}

/// The person's page where it is drawn off screen (ADR 0203): all they do over it goes to it, but Moe's own shortcuts.
fn theirs(s: &State, b: &Tab, surface: &NativeSurface) -> El {
    fn say(s: &mut State, hand: Hand) {
        act::with_page(s, |p| p.hand(hand));
    }
    fn held(tx: &Tx) -> Held {
        let mods = tx.mods();
        Held {
            shift: mods.shift,
            ctrl: mods.ctrl,
            alt: mods.alt,
            meta: mods.cmd,
        }
    }
    let page = el()
        // A new page in the same place has to be told its size.
        .key(format!("web-drawn-{}-{}", b.no, b.made))
        .w_full()
        .h_full()
        .native_surface(surface, SurfaceFit::Fill)
        .label(s.i18n.t("web-page"))
        .focusable(true)
        .cursor(cursor(b.cursor))
        .on_focus_change(|s: &mut State, there, _: &mut Tx| {
            if let Some(tab) = act::tab_mut(s) {
                tab.focused = there;
            }
        })
        .on_layout_tx(|s: &mut State, [_, _, width, height], tx| {
            let scale = tx.scale();
            act::with_page(s, |p| p.resize(width, height, scale));
        })
        .on_key(|s: &mut State, e, _| {
            let hand = act::key_of(&e.key, e.mods);
            let taken = hand.is_some();
            if let Some(hand) = hand {
                say(s, hand);
            }
            taken
        })
        .on_wheel(|s: &mut State, w, tx| {
            // Rune says where the content goes, the page where the view goes.
            let (x, y, dx, dy) = (w.x, w.y, -w.dx, -w.dy);
            let held = held(tx);
            say(s, Hand::Wheel { x, y, dx, dy, held });
            true
        })
        .on_pointer_move_local(|s: &mut State, p, tx| {
            // While a button is down the drag says where it is.
            if !p.pressing {
                let (x, y, down) = (p.x, p.y, false);
                let held = held(tx);
                say(s, Hand::Move { x, y, down, held });
            }
        })
        .on_drag(|s: &mut State, d, tx| {
            let (x, y, held) = (d.x, d.y, held(tx));
            let clicks = u8::try_from(d.clicks).unwrap_or(u8::MAX);
            let button = |up| Hand::Button {
                x,
                y,
                right: false,
                up,
                clicks,
                held,
            };
            match d.phase {
                Phase::Down => say(s, button(false)),
                Phase::Up => say(s, button(true)),
                Phase::Move => say(
                    s,
                    Hand::Move {
                        x,
                        y,
                        down: true,
                        held,
                    },
                ),
            }
        })
        .on_secondary_press_local(|s: &mut State, p, tx| {
            let (x, y, held) = (p.x, p.y, held(tx));
            for up in [false, true] {
                say(
                    s,
                    Hand::Button {
                        x,
                        y,
                        right: true,
                        up,
                        clicks: 1,
                        held,
                    },
                );
            }
        });
    // Only while it has the keyboard does the input method write into it.
    let page = if b.focused { page.ime_cursor() } else { page };
    look::framed_page(page)
}

fn cursor(shape: Shape) -> Cursor {
    match shape {
        Shape::Default => Cursor::Default,
        Shape::Pointer => Cursor::Pointer,
        Shape::Text => Cursor::Text,
        Shape::Grab => Cursor::Grab,
        Shape::Grabbing => Cursor::Grabbing,
        Shape::NotAllowed => Cursor::NotAllowed,
        Shape::Move => Cursor::Move,
        Shape::ResizeEw => Cursor::ResizeEw,
        Shape::ResizeNs => Cursor::ResizeNs,
        Shape::ResizeNwse => Cursor::ResizeNwse,
        Shape::ResizeNesw => Cursor::ResizeNesw,
    }
}
