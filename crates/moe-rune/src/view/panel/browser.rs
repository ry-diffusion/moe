//! The browser: its bar, and the page under it. With no page yet, the servers that run here and what cannot be done from far.

use moe_kit::beside as look;
use moe_kit::button::{quiet_icon, small};
use moe_kit::check::CUT;
use moe_kit::containers::empty;
use moe_kit::floating::toolbar;
use moe_kit::icons;
use moe_kit::nav::tight;
use rune::{Cursor, El, Icon, Key, NativeSurface, Phase, SurfaceFit, Tx, col, el, text};
use rune_kit::{IconButton, Kit, TextInput};

use crate::agent_browser::{self as agents, PageInput};
use crate::app::State;
use crate::browser::{self as act, Failed, Go, Hand, Held, Shape};

pub(super) fn body(s: &State, k: &Kit, _: &mut Vec<El>, key: &str) -> El {
    let i = &s.i18n;
    let b = &s.browser;
    let tool =
        |key: &str, icon: &'static Icon, name: &str, off: bool, press: fn(&mut State, &mut Tx)| {
            let name = i.t(name);
            let look = IconButton::new(icon).label(name.clone());
            quiet_icon(k, key, look.disabled(off).on_press(press)).help(name)
        };
    let none = !b.has_page();
    let words = TextInput::new(&b.address)
        .label(i.t("web-address"))
        .placeholder(i.t("web-address"))
        .width(None)
        .plain()
        .on_edit(|s: &mut State| &mut s.browser.address)
        .on_submit(|s: &mut State, tx: &mut Tx| act::go(s, tx.clock()));
    let picks = if b.picking {
        "web-pick-stop"
    } else {
        "web-pick"
    };
    let picking = if b.picking {
        &icons::X
    } else {
        &icons::ARROWS_OUT
    };
    let outside = act::outside(s).is_none();
    let agent = agents::of_open(s);
    let turn = agent.as_ref().map(|a| {
        let name = if a.own { "web-agent" } else { "web-own" };
        tool("web-agent", &icons::LAPTOP, name, false, |s, _| {
            agents::switch(s)
        })
    });
    if let Some(a) = agent.filter(|a| !a.own) {
        let said = match &a.last {
            Some((words, what)) => i.ta(words, &[("what", what.as_str().into())]),
            None => String::new(),
        };
        let said = text(said).font(k.ty.small).color(k.c.text_faint);
        let mut bar: Vec<El> = turn.into_iter().collect();
        bar.push(said.truncate().grow(1.0).shrink().trace_name(CUT));
        if a.taken {
            bar.push(small(k, "web-give", i.t("web-give"), |b| {
                b.on_press(|s: &mut State, _: &mut Tx| agents::give_back(s))
            }));
        }
        bar.push(tool(
            "web-close",
            &icons::X,
            "web-close-page",
            false,
            |s, _| agents::close(s),
        ));
        let bar = look::bar("web-bar", bar);
        let taken = a.taken.then(|| look::note(k, i.t("web-taken")));
        let gone = a.gone.then(|| {
            let again = small(k, "web-restart", i.t("web-restart"), |b| {
                b.on_press(|s: &mut State, _: &mut Tx| agents::restart(s))
            });
            empty(
                k,
                "web-gone",
                &icons::WARNING_CIRCLE,
                i.t("web-gone"),
                Some(again),
            )
        });
        let page = match (gone, a.surface) {
            (Some(gone), _) => gone,
            (None, Some(surface)) => {
                drawn_here(&surface, s.model.open.as_deref().unwrap_or_default())
            }
            (None, None) => look::page(a.slot),
        };
        return col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(bar)
            .children(taken)
            .child(page);
    }
    let ways = vec![
        tool("web-back", &icons::CARET_LEFT, "web-back", none, |s, _| {
            act::turn(s, Go::Back)
        }),
        tool(
            "web-forward",
            &icons::CARET_RIGHT,
            "web-forward",
            none,
            |s, _| {
                act::turn(s, Go::Forward);
            },
        ),
        tool(
            "web-reload",
            &icons::ARROW_CLOCKWISE,
            "web-reload",
            none,
            |s, _| {
                act::turn(s, Go::Reload);
            },
        ),
    ];
    // With no room for both, the one that needs a page on the screen waits for it.
    let pick =
        (!none || !tight(k)).then(|| tool("web-pick", picking, picks, none, |s, _| act::pick(s)));
    let open = tool(
        "web-outside",
        &icons::ARROW_SQUARE_OUT,
        "web-outside",
        outside,
        |s, tx| {
            act::open_outside(s, tx.clock());
        },
    );
    let does: Vec<El> = pick.into_iter().chain([open]).chain(turn).collect();
    let name = i.t("web-address");
    let bar = vec![
        toolbar(k, "web-ways", name.clone(), ways),
        // A long address goes along as it is typed in.
        look::typed(k, format!("web-address-{key}"), words.build(k)).trace_name(CUT),
        toolbar(k, "web-tools", name, does),
    ];
    let bar = look::bar("web-bar", bar);
    let drawn = b.surface().filter(|_| b.failed.is_none());
    let under = match (b.slot(), drawn) {
        _ if b.gone => {
            let again = small(k, "web-restart", i.t("web-restart"), |b| {
                b.on_press(|s: &mut State, tx: &mut Tx| act::restart(s, tx.clock()))
            });
            let said = i.t("web-gone");
            empty(k, "web-gone", &icons::WARNING_CIRCLE, said, Some(again))
        }
        (_, Some(surface)) => persons(s, &surface),
        (Some(slot), None) => look::page(slot),
        (None, None) => look::scrolls(&format!("web-start-{key}"), start(s, k)),
    };
    let denied = b.denied.then(|| look::note(k, i.t("web-denied")));
    let goes = look::goes(k, i.t("web-opening"), b.goes.filter(|_| b.failed.is_none()));
    let whole = col().w_full().h_full().min_h(0.0).child(bar);
    whole
        .child(goes)
        .children(denied)
        .children(of_the_session(s, k))
        .child(under)
}

/// The way to the view the agent of this conversation has on the Host's engine (ADR 0197).
fn of_the_session(s: &State, k: &Kit) -> Option<El> {
    let open = s.model.open.as_deref()?;
    let view = s
        .views
        .list
        .iter()
        .rfind(|v| v.session_id.as_deref() == Some(open))?;
    let no = view.view;
    let button = small(k, "web-view", s.i18n.t("web-agent"), |b| {
        b.on_press(move |s: &mut State, _: &mut Tx| {
            (s.views.page, s.views.open, s.views.saved) = (true, Some(no), None);
        })
    });
    Some(look::bar("web-view-bar", vec![button]))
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
fn persons(s: &State, surface: &NativeSurface) -> El {
    fn say(s: &mut State, hand: Hand) {
        s.browser.with_page(|p| p.hand(hand));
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
    let b = &s.browser;
    let page = el()
        // A new page in the same place has to be told its size.
        .key(format!("web-drawn-{}", b.made))
        .w_full()
        .h_full()
        .native_surface(surface, SurfaceFit::Fill)
        .label(s.i18n.t("web-page"))
        .focusable(true)
        .cursor(cursor(b.cursor))
        .on_focus_change(|s: &mut State, there, _: &mut Tx| s.browser.focused = there)
        .on_layout_tx(|s: &mut State, [_, _, width, height], tx| {
            let scale = tx.scale();
            s.browser.with_page(|p| p.resize(width, height, scale));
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

/// What there is before a page is open.
fn start(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let b = &s.browser;
    let first = match (&b.failed, &b.opens) {
        (Some(why), _) => {
            let said = match why {
                Failed::Silent(at) => i.ta("web-silent", &[("at", at.as_str().into())]),
                Failed::Other(why) => i.ta("web-failed", &[("why", why.as_str().into())]),
                Failed::Refused => i.t("web-refused"),
            };
            let again = small(k, "web-again", i.t("web-again"), |b| {
                b.on_press(|s: &mut State, tx: &mut Tx| act::go(s, tx.clock()))
            });
            empty(k, "web-failed", &icons::WARNING_CIRCLE, said, Some(again))
        }
        (None, None) => look::hint(k, i.t("web-none")),
        (None, Some(_)) => look::hint(k, i.t("web-start")),
    };
    let mut all = vec![first, look::part(k, i.t("web-ports"), None)];
    let here = s.model.local;
    if here {
        all.push(look::note(k, i.t("web-ports-here")));
    } else {
        let (name, why) = (i.t("web-port-far"), i.t("web-port-far-why"));
        all.push(look::off(k, "web-port-off", &icons::LAPTOP, name, why));
    }
    let ports = s.model.ports.iter().map(|(port, program)| {
        let at = format!("localhost:{port}");
        let name = act::name_of(*port, program);
        small(k, &format!("web-port-{port}"), name, |b| {
            b.disabled(!here)
                .on_press(move |s: &mut State, tx: &mut Tx| act::go_to(s, tx.clock(), &at))
        })
    });
    all.push(look::parts(vec![look::buttons(ports.collect())]));
    col().w_full().children(all)
}
