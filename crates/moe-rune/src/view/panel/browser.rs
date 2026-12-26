//! The browser: its bar, and the page under it. With no page yet, the servers that run here and what cannot be done from far.

use moe_kit::beside as look;
use moe_kit::button::{quiet_icon, small};
use moe_kit::check::CUT;
use moe_kit::containers::empty;
use moe_kit::floating::toolbar;
use moe_kit::icons;
use moe_kit::nav::tight;
use rune::{El, Icon, Tx, col, text};
use rune_kit::{IconButton, Kit, TextInput};

use crate::agent_browser as agents;
use crate::app::State;
use crate::browser::{self as act, Failed, Go};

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
        return col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .child(bar)
            .children(taken)
            .child(look::page(a.slot));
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
    let under = match b.slot() {
        Some(slot) => look::page(slot),
        None => look::scrolls(&format!("web-start-{key}"), start(s, k)),
    };
    let goes = look::goes(k, i.t("web-opening"), b.goes.filter(|_| b.failed.is_none()));
    let whole = col().w_full().h_full().min_h(0.0).child(bar);
    whole.child(goes).child(under)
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
