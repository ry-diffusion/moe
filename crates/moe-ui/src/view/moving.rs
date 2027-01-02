//! What is drawn of a conversation that goes to another computer (MOE-1610): the question before it goes, and what its box says while a move
//! holds it. What they do is in `crate::moving`.

use std::borrow::Cow;

use moe_core::text::fmt_bytes_in;
use moe_kit::composer as look;
use moe_kit::containers::{ListRow, list_row};
use moe_kit::controls::Tone;
use moe_kit::dialog::dialog;
use moe_kit::feedback::{loading_line, share};
use moe_kit::moving::{self as kit, Item, Step, Told, Way, items};
use moe_kit::{IC_MD, LINE, ROW_LIST, SP_1, SP_2, SP_3, Width, icons, width};
use moe_proto::{MoveWait, ProtoError, Reason};
use rune::{El, GrowthSpec, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, State as Look, TextArea};

use crate::app::{State, Surface};
use crate::connection;
use crate::moving::{self, Barred, Before, How, Is, Phase, Stop, Stuck};
use crate::talk::agent_name;

/// How many of the names that stay are said in the closed line.
const FIRST: usize = 3;

/// Return does what the button says, as in every question.
fn button(k: &Kit, key: &str, b: Button) -> El {
    moe_kit::button::button(k, key, b).press_on_return()
}

/// What a computer of the window is called. Without one, only that it is another.
fn name_of(s: &State, n: Option<usize>) -> String {
    let name = n.and_then(|n| connection::names(s).get(n).cloned());
    name.unwrap_or_else(|| s.i18n.t("move-elsewhere"))
}

/// Why it was refused, and what to do about it.
pub(crate) fn why(s: &State, e: &ProtoError) -> String {
    if moving::is_lost(e) {
        return s.i18n.t("move-lost-line");
    }
    super::refusal(s, e.reason, &e.message)
}

// ---- over the box

/// The box of a conversation that a move holds: what goes on, and what was written in it, which stays and cannot be changed.
pub(super) fn held(
    s: &State,
    k: &Kit,
    ground: &Kit,
    id: &str,
    under_h: f32,
    pieces: Vec<El>,
) -> Option<El> {
    let is = moving::is(s, s.in_use(), id)?;
    let i = &s.i18n;
    let draft = s.model.of(id).draft().filter(|d| !d.is_empty());
    let (card, locked, always) = match &is {
        Is::Goes { .. } => {
            let phone = width(k) == Width::Compact;
            let words = if phone {
                "move-locked-short"
            } else {
                "move-locked"
            };
            (goes(s, k, &is), words, true)
        }
        Is::Came => (came(s, k), "move-locked-came", true),
        Is::Stuck(of) => (stuck(s, k, of), "move-locked-stuck", false),
        Is::Went { machine, session } => (went(s, k, *machine, session), "move-locked-went", false),
    };
    let field = match draft {
        Some(draft) => {
            let own = id.to_string();
            // What cannot be written in may still be read, and copied.
            let area = TextArea::new(&draft.text)
                .label(i.t(locked))
                .read_only(true)
                .on_edit_opt(move |s: &mut State| s.model.draft_in(&own).map(|d| &mut d.text));
            Some(look::words(k, area).key(format!("{}-{id}", super::composer::FIELD)))
        }
        None => always.then(|| {
            let words = text(i.t(locked)).font(k.ty.ui).color(k.c.text_muted);
            words.wrap().w_full().key("composer-locked")
        }),
    };
    let frame = field.map(|field| {
        let many = draft.is_some_and(|d| d.text.text.contains('\n'));
        let sign = icon(&icons::ARROWS_LEFT_RIGHT, IC_MD).color(k.c.text_faint);
        let sign = Some(row().pl(SP_1).items_center().child(sign.a11y_hidden()));
        let attached = (!pieces.is_empty()).then(|| look::attached(pieces));
        look::frame(k, false, None, many, attached, sign, field, Vec::new()).key("composer")
    });
    // With nothing written there is no box: the card is in its place.
    let (over, frame) = match frame {
        Some(frame) => (vec![look::above(k, card)], frame),
        None => (Vec::new(), card),
    };
    Some(look::place(ground, false, over, frame, Vec::new(), under_h))
}

fn goes(s: &State, k: &Kit, is: &Is) -> El {
    let i = &s.i18n;
    let Is::Goes {
        to,
        key,
        phase,
        may_stay,
    } = is
    else {
        return col();
    };
    let to = name_of(s, *to);
    let named = [("name", to.as_str().into())];
    let (label, done, at) = match phase {
        None => (i.ta("move-goes", &named), None, None),
        Some(Phase::Packing) => (i.t("move-packing"), None, Some(0)),
        Some(Phase::Carrying { done, of }) => {
            // Its size is known once it is packed.
            let part = (*of > 0).then(|| share(*done, *of));
            (i.ta("move-carrying", &named), part, Some(1))
        }
        Some(Phase::Arriving | Phase::Ending) => (i.ta("move-arriving", &named), None, Some(2)),
        Some(Phase::GivingUp) => (i.t("move-giving-up"), None, None),
    };
    let steps = ["move-step-pack", "move-step-carry", "move-step-arrive"];
    let steps = steps.iter().enumerate().map(|(n, id)| {
        let is = match at {
            Some(at) if n < at => Step::Done,
            Some(at) if n == at => Step::Now,
            _ => Step::Next,
        };
        (i.t(id), is)
    });
    let steps = if at.is_some() {
        steps.collect()
    } else {
        Vec::new()
    };
    let about = match phase {
        None => "move-goes-other",
        Some(Phase::GivingUp) => "move-giving-up-about",
        Some(Phase::Ending) => "move-ending-about",
        _ => "move-goes-about",
    };
    let stop = key.clone().filter(|_| *may_stay).map(|key| {
        let b = Button::new(i.t("move-stop"))
            .variant(ButtonVariant::Neutral)
            .on_press(move |s: &mut State, _: &mut Tx| {
                moving::give_up(s, &key);
            });
        button(k, "move-stop", b)
    });
    kit::told(
        k,
        "move-told",
        Told {
            sign: None,
            title: label.clone(),
            about: Some(i.t(about)),
            strong: None,
            way: Some(Way { label, done, steps }),
            acts: stop.into_iter().collect(),
            beside: true,
        },
    )
}

fn came(s: &State, k: &Kit) -> El {
    kit::told(
        k,
        "move-told",
        Told {
            sign: Some((&icons::CLOCK, Tone::Accent)),
            title: s.i18n.t("move-came"),
            about: Some(s.i18n.t("move-came-about")),
            strong: None,
            way: None,
            acts: Vec::new(),
            beside: false,
        },
    )
}

fn went(s: &State, k: &Kit, machine: Option<usize>, session: &str) -> El {
    let i = &s.i18n;
    let name = name_of(s, machine);
    let named = [("name", name.as_str().into())];
    let there = machine.filter(|n| s.health(*n) == crate::held::Health::On);
    let open = machine.filter(|_| !session.is_empty()).map(|n| {
        let session = session.to_string();
        let b = Button::new(i.ta("move-open", &named))
            .variant(ButtonVariant::Submit)
            .disabled(there.is_none())
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.open_at(tx.clock(), n, session.clone());
            });
        button(k, "move-open", b)
    });
    let about = match machine {
        Some(_) if there.is_none() => i.ta("move-went-off", &named),
        _ => i.t("move-went-about"),
    };
    let mark = machine.map_or(&icons::LAPTOP, |n| connection::mark(s, n));
    kit::told(
        k,
        "move-told",
        Told {
            sign: Some((mark, Tone::Neutral)),
            title: i.ta("move-went", &named),
            about: Some(about),
            strong: None,
            way: None,
            acts: open.into_iter().collect(),
            beside: true,
        },
    )
}

/// A move may go on with a summary when what the engine remembers is what cannot be put there.
fn words_help(why: Option<&Stop>) -> bool {
    use Reason::{MoveEngineFile, MoveOtherAccount, MoveUnknownAccount};
    let Some(Stop::Refused(e)) = why else {
        return false;
    };
    matches!(
        e.reason,
        Some(MoveEngineFile | MoveOtherAccount | MoveUnknownAccount)
    )
}

fn stuck(s: &State, k: &Kit, of: &Stuck) -> El {
    let i = &s.i18n;
    let name = name_of(s, of.other);
    let named = [("name", name.as_str().into())];
    let about = match &of.why {
        None if of.other.is_none() && of.arrives => i.t("move-stuck-alone"),
        None => i.t("move-stuck-left"),
        Some(Stop::Away) => i.ta("move-stuck-away", &named),
        Some(Stop::Refused(e)) => why(s, e),
        Some(Stop::Lost | Stop::Led) => i.t("move-stuck-lost"),
    };
    let strong = match (of.closed, of.arrives) {
        (false, _) => i.t("move-stuck-nobody"),
        (true, false) => i.ta("move-stuck-closed", &named),
        (true, true) => i.ta("move-stuck-closed-here", &named),
    };
    let act =
        |key: &'static str, words: &str, main: bool, can: bool, does: fn(&mut State, &str)| {
            let id = of.key.clone();
            let look = if main {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Neutral
            };
            let b = Button::new(i.t(words)).variant(look).disabled(!can);
            let b = b.on_press(move |s: &mut State, _: &mut Tx| does(s, &id));
            let b = button(k, key, b);
            // Nobody finds out by trying why it does nothing.
            if can {
                b
            } else {
                b.help(i.ta("move-needs-both", &named))
            }
        };
    let mut acts = Vec::new();
    if words_help(of.why.as_ref()) {
        acts.push(act(
            "move-finish-words",
            "move-finish-words",
            true,
            of.finish,
            |s, id| {
                moving::finish(s, id, true);
            },
        ));
    } else {
        acts.push(act(
            "move-finish",
            "move-finish",
            true,
            of.finish,
            |s, id| {
                moving::finish(s, id, false);
            },
        ));
    }
    // After the origin gave it away there is no way back.
    if !of.closed {
        let words = if of.arrives {
            "move-back-there"
        } else {
            "move-back"
        };
        acts.push(act("move-back", words, false, of.give_up, |s, id| {
            moving::give_up(s, id);
        }));
    }
    kit::told(
        k,
        "move-told",
        Told {
            sign: Some((&icons::WARNING_CIRCLE, Tone::Warning)),
            title: i.t("move-stuck"),
            about: Some(about),
            strong: Some(strong),
            way: None,
            acts,
            beside: false,
        },
    )
}

// ---- before it goes

fn shut(s: &mut State) {
    s.surface = None;
    moving::forget(s);
}

fn danger(k: &Kit, key: &str, said: String) -> El {
    let said = text(said).font(k.ty.small).color(k.c.danger.fg);
    said.wrap().w_full().key(key.to_string()).role("alert")
}

struct Page {
    title: String,
    about: Option<String>,
    body: Vec<El>,
    foot: El,
}

pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let Some(b) = s.moving.before.as_ref() else {
        return;
    };
    let open = s.surface == Some(Surface::MoveTo);
    let page = page(s, k, b);
    dialog(k, layer, window, "move-to", &page.title, open, |d| {
        let d = match page.about {
            Some(about) => d.description(about),
            None => d,
        };
        let back = s.at_row.clone().unwrap_or("talk-more".into());
        d.body_padded(true)
            .body_scrollable(true)
            .child(col().w_full().gap(SP_3).children(page.body))
            .footer(page.foot.w_full())
            .focus_return(back)
            .close_label(s.i18n.t("act-close"))
            .on_close(shut)
    });
}

fn page(s: &State, k: &Kit, b: &Before) -> Page {
    let begins = moving::begins(s);
    match b.how() {
        // What was said before does not hold: where it could go is asked again.
        how if !begins && moving::barred(s, b).is_some() => choose(s, k, b, how),
        Some(How::Waits(all)) => waits(s, k, &all),
        Some(How::Asks { other }) if s.moving.sure => accounts(s, k, b, other),
        Some(how @ (How::NoEngine | How::NoFile)) if s.moving.sure => summary(s, k, b, &how),
        how => choose(s, k, b, how),
    }
}

/// Once it began this takes the question off the screen and nothing else, and says so. The card of the conversation is who stops it.
fn cancel(s: &State, k: &Kit, words: &str) -> El {
    let words = if moving::begins(s) { "act-close" } else { words };
    let b = Button::new(s.i18n.t(words)).variant(ButtonVariant::Ghost);
    button(k, "move-to-cancel", b.on_press(shut))
}

/// The button that begins it. `whole`: what the person said, when they were asked.
fn go(s: &State, k: &Kit, key: &str, words: &str, whole: Option<bool>, main: bool) -> El {
    let begins = moving::begins(s);
    let words = if begins && main {
        "move-to-begins"
    } else {
        words
    };
    let look = if main {
        ButtonVariant::Submit
    } else {
        ButtonVariant::Neutral
    };
    let b = Button::new(s.i18n.t(words)).variant(look).disabled(begins);
    button(
        k,
        key,
        b.on_press(move |s: &mut State, _: &mut Tx| {
            moving::go(s, whole);
        }),
    )
}

/// The computers, and what goes to the one that is picked.
fn choose(s: &State, k: &Kit, b: &Before, how: Option<How>) -> Page {
    let i = &s.i18n;
    let names = connection::names(s);
    let places = moving::around_of(s, b.from, &b.session).into_iter();
    let places = places.map(|p| {
        let (n, off) = (p.machine, p.barred.is_some());
        let row = ListRow {
            title: names.get(n).cloned().unwrap_or_default(),
            detail: Some(match p.barred {
                Some(Barred::Away) => i.t("machine-disconnected"),
                Some(Barred::Off) => i.t("move-to-off-there"),
                None => p.folder,
            }),
            icon: Some(connection::mark(s, n)),
            selected: n == b.to,
            state: if off { Look::Disabled } else { Look::default() },
            ..ListRow::default()
        };
        let line = list_row(k, "move-to", &format!("move-to-{n}"), row);
        line.disabled(off)
            .on_press(move |s: &mut State, tx: &mut Tx| moving::pick(s, tx.clock(), n))
    });
    let mut body = vec![col().w_full().gap(LINE).children(places)];
    // Over what goes: in a low window that list goes under the buttons, and a refusal is not to be looked for.
    let refused = b.refused.as_ref().map(|e| why(s, e));
    body.extend(refused.map(|e| danger(k, "move-to-refused", e)));
    let barred = moving::barred(s, b).filter(|_| !moving::begins(s));
    let barred = barred.map(|(n, why)| match why {
        Barred::Away => i.ta("move-to-gone", &[("name", name_of(s, Some(n)).into())]),
        Barred::Off => i.t("why-move-off"),
    });
    let out = barred.is_some();
    let failed = match (&b.asked, &b.look) {
        _ if out => barred,
        (Some(Err(e)), _) | (_, Some(Err(e))) => Some(why(s, e)),
        _ => (how == Some(How::NoProject)).then(|| {
            let name = name_of(s, Some(b.to));
            i.ta("move-to-no-project", &[("name", name.into())])
        }),
    };
    let ready = failed.is_none() && how.is_some();
    if let (Some(Ok(asked)), Some(how), true) = (&b.asked, &how, ready) {
        let item = |sign, tone, title: &str, about: Option<&str>| Item {
            sign,
            tone,
            title: i.t(title),
            about: about.map(|a| i.t(a)),
        };
        let memory = match how {
            How::NoEngine | How::NoFile => item(
                &icons::MINUS,
                Tone::Warning,
                "move-to-goes-words",
                Some("move-to-goes-words-about"),
            ),
            How::Asks { .. } => item(
                &icons::CHECK,
                Tone::Success,
                "move-to-goes-memory",
                Some("move-to-goes-memory-asks"),
            ),
            _ => item(
                &icons::CHECK,
                Tone::Success,
                "move-to-goes-memory",
                Some("move-to-goes-memory-about"),
            ),
        };
        let goes = vec![
            item(&icons::CHECK, Tone::Success, "move-to-goes-said", None),
            item(
                &icons::CHECK,
                Tone::Success,
                "move-to-goes-code",
                Some("move-to-goes-code-about"),
            ),
            memory,
        ];
        body.push(kit::named(
            k,
            i.t("move-to-goes"),
            items(k, "move-to-goes", goes),
        ));
        body.extend(stays(s, k, &asked.stays));
    } else if failed.is_none() {
        body.push(loading_line(k, i.t("move-to-looks")).key("move-to-looks"));
    }
    body.extend(failed.clone().map(|e| danger(k, "move-to-failed", e)));
    let more = matches!(how, Some(How::Asks { .. } | How::NoEngine | How::NoFile));
    let main = if out {
        let b = Button::new(i.t("move-to-go")).variant(ButtonVariant::Submit);
        button(k, "move-to-go", b.disabled(true))
    } else if failed.is_some() && how != Some(How::NoProject) {
        let b = Button::new(i.t("u-retry")).variant(ButtonVariant::Submit);
        button(
            k,
            "move-to-again",
            b.on_press(|s: &mut State, _: &mut Tx| moving::look_again(s)),
        )
    } else if more {
        let b = Button::new(i.t("move-to-next")).variant(ButtonVariant::Submit);
        let next = |s: &mut State, _: &mut Tx| s.moving.sure = true;
        button(k, "move-to-next", b.on_press(next))
    } else if ready {
        go(s, k, "move-to-go", "move-to-go", None, true)
    } else {
        let b = Button::new(i.t("move-to-go")).variant(ButtonVariant::Submit);
        button(k, "move-to-go", b.disabled(true))
    };
    let size = b.asked.as_ref().and_then(|a| a.as_ref().ok());
    let size = size.filter(|a| ready && a.bytes > 0).map(|a| {
        let size = fmt_bytes_in(a.bytes, i.lang);
        i.ta("move-to-size", &[("size", size.into())])
    });
    Page {
        title: i.t("move-to-title"),
        about: None,
        body,
        foot: kit::foot(k, size, vec![cancel(s, k, "act-cancel"), main]),
    }
}

/// What does not go, by name. There may be thousands, so only the ones on screen are drawn.
fn stays(s: &State, k: &Kit, all: &[String]) -> Option<El> {
    if all.is_empty() {
        return None;
    }
    let i = &s.i18n;
    let open = s.moving.unfolded;
    let first: Vec<&str> = all.iter().take(FIRST).map(String::as_str).collect();
    let mut first = first.join(", ");
    if all.len() > FIRST {
        first.push('…');
    }
    let title = i.ta("move-to-stays", &[("n", all.len().into())]);
    let head = kit::stays(k, "move-to-stays", title, (!open).then_some(first));
    let head = head.on_press(|s: &mut State| s.moving.unfolded = !s.moving.unfolded);
    let names = open.then(|| {
        let (kit_of, count) = (k.clone(), all.len());
        let rows = col().w_full().growth(GrowthSpec::default()).virtual_rows(
            count,
            ROW_LIST,
            |_: &State, n| Cow::Owned(format!("stays-{n}")),
            move |s: &State, n| {
                let asked = s.moving.before.as_ref().and_then(|b| b.asked.as_ref());
                let name = asked.and_then(|a| a.as_ref().ok()?.stays.get(n));
                kit::name(&kit_of, name.cloned().unwrap_or_default())
            },
        );
        kit::names(k, "move-to-names", count, rows)
    });
    let about = open.then(|| {
        let words = text(i.t("move-to-stays-about")).font(k.ty.small);
        words.color(k.c.text_muted).wrap().w_full()
    });
    Some(
        col()
            .w_full()
            .gap(SP_2)
            .child(head)
            .children(names)
            .children(about),
    )
}

/// What is at work, and what the person does about each.
fn waits(s: &State, k: &Kit, all: &[MoveWait]) -> Page {
    let i = &s.i18n;
    let item = |w: &MoveWait| {
        let (sign, id) = match w {
            MoveWait::Turn => (&icons::CHAT_CIRCLE, "turn"),
            MoveWait::Message => (&icons::PAPER_PLANE_TILT, "message"),
            MoveWait::Question => (&icons::QUESTION, "question"),
            MoveWait::Task => (&icons::LIST_CHECKS, "task"),
            MoveWait::Terminal => (&icons::TERMINAL_WINDOW, "terminal"),
            MoveWait::Watch => (&icons::CLOCK, "watch"),
            MoveWait::Helper => (&icons::ROBOT, "helper"),
            MoveWait::Loading => (&icons::CLOCK, "loading"),
            MoveWait::Unknown => (&icons::CLOCK, "unknown"),
        };
        Item {
            sign,
            tone: Tone::Warning,
            title: i.t(&format!("move-waits-{id}")),
            about: Some(i.t(&format!("move-waits-{id}-about"))),
        }
    };
    let list = items(k, "move-waits", all.iter().map(item).collect());
    let left = i.ta("move-waits-left", &[("n", all.len().into())]);
    let go = Button::new(i.t("move-to-go")).variant(ButtonVariant::Submit);
    let go = button(k, "move-to-go", go.disabled(true));
    Page {
        title: i.t("move-waits"),
        about: Some(i.t("move-waits-about")),
        body: vec![list],
        foot: kit::foot(k, Some(left), vec![cancel(s, k, "act-close"), go]),
    }
}

/// Who is signed in to the engine of this conversation on that computer, as its engine says it. A phone has no whole address on its screen.
fn signed_in(s: &State, k: &Kit, n: usize, agent: &str) -> Option<String> {
    let all = s.machine(n)?.set.accounts.shown()?;
    let who = all.engines.iter().find(|e| e.agent == agent)?;
    let who = who.signed_in.clone()?;
    match who.split_once('@') {
        Some((name, _)) if width(k) == Width::Compact => Some(format!("{name}@…")),
        _ => Some(who),
    }
}

/// The account there is another one: the person says how much of the conversation it gets.
fn accounts(s: &State, k: &Kit, b: &Before, other: bool) -> Page {
    let i = &s.i18n;
    let name = name_of(s, Some(b.to));
    let named = || ("name", name.as_str().into());
    let agent = b.asked.as_ref().and_then(|a| a.as_ref().ok());
    let agent = agent.map_or("", |a| a.agent.as_str());
    let here = signed_in(s, k, b.from, agent);
    let here = here.unwrap_or_else(|| i.t("move-account-here"));
    let there = signed_in(s, k, b.to, agent).unwrap_or_else(|| {
        i.t(if other {
            "move-account-other"
        } else {
            "move-account-unknown"
        })
    });
    let who = |title| Item {
        sign: &icons::USER,
        tone: Tone::Neutral,
        title,
        about: None,
    };
    let list = vec![
        who(i.ta("move-account-at-here", &[("who", here.into())])),
        who(i.ta("move-account-at", &[named(), ("who", there.into())])),
    ];
    let hint = |id: &str| {
        let words = text(i.ta(id, &[named()])).font(k.ty.small);
        words
            .color(k.c.text_muted)
            .wrap()
            .align(rune::Align::Center)
            .w_full()
    };
    let ways = col()
        .w_full()
        .gap(SP_2)
        .child(go(s, k, "move-to-words", "move-to-words", Some(false), true).w_full())
        .child(hint("move-to-words-about"))
        .child(go(s, k, "move-to-whole", "move-to-whole", Some(true), false).w_full())
        .child(hint("move-to-whole-about"))
        .child(cancel(s, k, "move-to-not").w_full());
    let (title, about) = if other {
        ("move-account", "move-account-about")
    } else {
        ("move-account-unsure", "move-account-unsure-about")
    };
    let refused = b
        .refused
        .as_ref()
        .map(|e| danger(k, "move-to-refused", why(s, e)));
    Page {
        title: i.ta(title, &[named()]),
        about: Some(i.t(about)),
        body: [items(k, "move-accounts", list)]
            .into_iter()
            .chain(refused)
            .collect(),
        foot: ways,
    }
}

/// Only its summary goes: what the agent there does not get.
fn summary(s: &State, k: &Kit, b: &Before, how: &How) -> Page {
    let i = &s.i18n;
    let name = name_of(s, Some(b.to));
    let agent = b.asked.as_ref().and_then(|a| a.as_ref().ok());
    let agent = agent_name(agent.map_or("", |a| a.agent.as_str())).to_string();
    let args = [("name", name.as_str().into()), ("agent", agent.into())];
    let (title, about) = match how {
        How::NoEngine => ("move-no-engine", "move-no-engine-about"),
        _ => ("move-no-file", "move-no-file-about"),
    };
    let lost = ["move-lost-details", "move-lost-memory"].map(|id| Item {
        sign: &icons::MINUS,
        tone: Tone::Warning,
        title: i.ta(id, &args),
        about: Some(i.t(&format!("{id}-about"))),
    });
    let note = text(i.t("move-lost-note")).font(k.ty.small);
    let note = note.color(k.c.text_muted).wrap().w_full();
    let refused = b
        .refused
        .as_ref()
        .map(|e| danger(k, "move-to-refused", why(s, e)));
    let list = kit::named(k, i.t("move-lost"), items(k, "move-lost", lost.into()));
    let go = go(s, k, "move-to-words", "move-to-with-words", None, true);
    Page {
        title: i.ta(title, &args),
        about: Some(i.ta(about, &args)),
        body: [list, note].into_iter().chain(refused).collect(),
        foot: kit::foot(k, None, vec![cancel(s, k, "act-cancel"), go]),
    }
}
