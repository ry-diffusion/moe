//! The open card: what is asked, what was noted and decided, who it affects, and how its checks went.

use moe_core::consequences::{AXES, Report};
use moe_core::grade::{GRADES, effort_of};
use moe_core::text::model_label;
use moe_kit::beside::box_of;
use moe_kit::board as look;
use moe_kit::button::{button, danger, quiet, quiet_icon, small};
use moe_kit::containers::{ListRow, list_row};
use moe_kit::controls::switch;
use moe_kit::controls::{Tone, field};
use moe_kit::dialog::dialog;
use moe_kit::feedback::loading;
use moe_kit::menu::{Anchor, Choice, pick_one};
use moe_kit::motion;
use moe_kit::settings::quiet_picker;
use moe_kit::talk::said;
use moe_kit::{
    DECISION_LINES, DIALOG_CARD_W, ISSUE_SIDE, ISSUE_WORDS, LEAD_MD, PROP_W, ROW_LIST, SET_MENU_W,
    SP_1, SP_2, SP_3, SP_4, SP_5, SPEC_LINES, TALK_W, TOUCH_H, Width, bar_h, icons, width,
};
use moe_proto::{CardLogEntry, Command, DesignRef, Lane};
use rune::{El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, Markdown, Switch, TextArea, TextInput};

use super::board::{about, chips, lane_name, members, worker_of};
use super::comments;
use super::conversation::{bar_of, framed};
use super::plan;
use super::project::{ago, ends, of_read};
use super::session::{Ask, question};
use super::{failure, waiting_over};
use crate::actions;
use crate::app::{State, Surface};
use crate::cards::Card;
use crate::load::{Load, LoadError};
use crate::model::{Fetch, Patience, Read};
use crate::project::name as project_name;
use crate::tabs;
use crate::talk::agent_name;

/// The card in the place of what was there: what it is about and what was said of it, with what it is set to beside that.
pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) -> Option<El> {
    let c = s.model.card_of(crate::board::page(s)?)?;
    let i = &s.i18n;
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let issues = Button::new(i.t("board-title")).on_press({
        let of = c.project.clone();
        move |s: &mut State, tx: &mut Tx| {
            if s.model.board.as_ref() == Some(&of) {
                crate::board::leave(s);
            } else {
                crate::board::open(s, tx.clock(), of.clone());
            }
        }
    });
    let compact = width(k) == Width::Compact;
    let all = vec![
        words(project_name(s, &c.project), k.c.text_muted).shrink(),
        words("/".into(), k.c.text_faint),
        // One of the words of that line, as high as they are.
        quiet(k, "card-issues", issues).px(SP_1).h(LEAD_MD),
        words("/".into(), k.c.text_faint),
        words(c.code.clone(), k.c.text_base),
    ];
    // The arrow of a phone already goes to the issues.
    let said = if compact {
        all.into_iter().skip(4).collect()
    } else {
        all
    };
    let name = i.t("act-close");
    let close = IconButton::new(&icons::X)
        .label(name.clone())
        .on_press(|s: &mut State| _ = crate::board::leave(s));
    let close = quiet_icon(k, "card-close", close).help(name);
    let turn = |key: &str, icon, name: &str, down| {
        let name = i.t(name);
        let there = crate::board::next(s, c.id, down).is_some();
        let look = IconButton::new(icon)
            .label(name.clone())
            .disabled(!there)
            .on_press(move |s: &mut State| crate::board::turn_page(s, down));
        quiet_icon(k, key, look).help(name)
    };
    let ends = vec![
        turn("card-before", &icons::CARET_UP, "card-before", false),
        turn("card-after", &icons::CARET_DOWN, "card-after", true),
    ];
    let ends = ends
        .into_iter()
        .chain((!compact && !tabs::has_tabs(s)).then_some(close))
        .collect();
    let bar = bar_of(s, k, layer, said, ends);
    super::board::menu(s, k, layer);
    let title = look::title(k, c.title.clone()).wrap();
    let title = look::same(k, &crate::board::key(c.id), title);
    // Where it is read is where who wants to change it looks for the way.
    let title = row()
        .w_full()
        .gap(SP_3)
        .child(title.grow(1.0).shrink().min_w(0.0))
        .children(act(s, k, "card-edit"));
    if crate::pr::has_parts(s, c.id) {
        let inside = super::pr::page(s, k, layer, c, title, window);
        return Some(on_page(s, k, c, bar, inside));
    }
    let (words, props) = body(s, k, layer, c);
    // The title gets there first.
    let words = words.into_iter().map(motion::follows);
    let impact = c.consequences.as_ref().map(|r| {
        let (said, tone) = (super::board::impact(s, r), super::board::weight(r));
        look::impact(k, "card-impact", said, tone)
    });
    let impact = impact.or_else(|| comments::impact(s, k, c));
    let main = col().w_full().max_w(TALK_W).gap(SP_4).child(title);
    let main = main.children(impact.map(motion::follows));
    let side = crate::panel::area(s, window).0 >= ISSUE_SIDE + ISSUE_WORDS + ISSUE_WORDS;
    let scrolls = |e: El| e.h_full().min_h(0.0).scroll(ScrollSpec::default());
    // What is answered stays under the words, whatever is scrolled.
    let answers = crate::issue::asks(c).then(|| answers(s, k, c));
    let inside = if side {
        let props = col()
            .w(ISSUE_SIDE)
            .px(SP_4)
            .pt(bar_h(k) + SP_2)
            .scroll_margin(bar_h(k))
            .pb(SP_4)
            .gap(SP_4)
            .child(moe_kit::talk::part_name(k, i.t("card-props")))
            .child(moe_kit::containers::card(
                k,
                col().w_full().gap(SP_4).children(props),
            ));
        let props = motion::follows(tabs::scrolls(s, "card-side", scrolls(props)));
        let main = main.children(words);
        let main = col()
            .w_full()
            .px(SP_5)
            .pt(bar_h(k) + SP_3)
            .scroll_margin(bar_h(k))
            .pb(SP_5)
            .items_center()
            .child(main);
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .h_full()
                    .child(
                        tabs::scrolls(s, "card-main", scrolls(main))
                            .grow(1.0)
                            .shrink(),
                    )
                    .children(answers.map(|a| a.px(SP_5 - SP_3))),
            )
            .child(props)
    } else {
        let props = props.into_iter().map(motion::follows);
        // Of a draft the words are what is answered: they come before what it is set to.
        let main = match c.draft {
            true => main.children(words).children(props),
            false => main.children(props).children(words),
        };
        let main = col()
            .w_full()
            .px(SP_4)
            .pt(bar_h(k) + SP_2)
            .scroll_margin(bar_h(k))
            .pb(SP_4)
            .items_center()
            .child(main);
        let main = tabs::scrolls(s, "card-main", scrolls(main)).grow(1.0);
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(main)
            .children(answers)
    };
    Some(on_page(s, k, c, bar, inside))
}

/// The page with its ground and the keys that turn it and leave it.
fn on_page(s: &State, k: &Kit, c: &Card, bar: El, inside: El) -> El {
    let ground = look::page_ground(k, &crate::board::key(c.id));
    let inside = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(ground)
        .child(inside);
    framed(s, k, "card", bar, inside).on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
        if s.surface.is_none_or(|o| matches!(o, Surface::Card(_)))
            && let Key::Text(c) = &ev.key
            && ["j", "k"].contains(&c.as_str())
        {
            crate::board::turn_page(s, c.as_str() == "j");
            return true;
        }
        ev.key == Key::Escape
            && s.surface.is_none_or(|o| matches!(o, Surface::Card(_)))
            && crate::board::leave(s)
    })
}

/// The yes or the "not now" of an issue in draft, or the change that is asked of it.
pub(super) fn answers(s: &State, k: &Kit, c: &Card) -> El {
    let (i, id) = (&s.i18n, c.id);
    let empty = TextEdit::default();
    let words = s.inside.issues.get(&id);
    let edit = words.map_or(&empty, |w| &w.edit);
    let open = s.model.card.as_ref().filter(|o| o.id == id);
    // A yes is to all of its words, and the list has only the start of them.
    let unread = open.and_then(|o| o.full.shown()).is_none();
    let off = s.model.cut_off() || unread || crate::issue::going(s, id);
    let settle =
        move |s: &mut State, tx: &mut Tx, go| crate::issue::answer(s, tx.clock(), id, Some(go));
    let under = plan::stands(
        k,
        i,
        "issue",
        Some(&c.code),
        (c.answer.as_ref(), off, None),
        settle,
    );
    let place = col().key("issue-answers").w_full().items_center();
    // What is said of an approved one is a comment, and the page has the box for it.
    if !c.draft {
        return place.child(under.padding(SP_3).max_w(TALK_W + SP_3 + SP_3));
    }
    let all = plan::answers(
        k,
        i,
        "issue",
        (i.t("art-plan-change"), edit, off),
        move |s: &mut State| Some(&mut s.inside.issues.entry(id).or_default().edit),
        move |s: &mut State, tx: &mut Tx| crate::issue::answer(s, tx.clock(), id, None),
        under,
    );
    // The box is as wide as the words over it.
    place.child(all.max_w(TALK_W + SP_3 + SP_3))
}

/// What is asked of it. One that is a draft, or was approved as one, has its choices where they are written.
fn asked(s: &State, k: &Kit, c: &Card, spec: &str, whole: bool) -> El {
    let markdown = |words: &str| said(k, Markdown::new(words.to_string()), false);
    if !whole || !(c.draft || c.answer.is_some()) {
        return markdown(spec);
    }
    let on = crate::issue::picks(s, c, spec);
    let id = c.id;
    let pick = c
        .draft
        .then_some(move |s: &mut State, n, o| crate::issue::pick(s, id, n, o));
    let words = |part: usize, words: &str| markdown(words).key(format!("issue-md-{part}"));
    let all = plan::text(k, &s.i18n, "issue", spec, &on, words, pick);
    col().w_full().gap(SP_2).children(all)
}

/// The parts of an issue: each with how it stands and who does it. A press opens it.
fn parts(s: &State, k: &Kit, whole: &Card) -> Vec<El> {
    let line = |c: &Card| {
        let i = &s.i18n;
        let (stands, tone) = match (c.draft, &c.answer) {
            (true, None) => (i.t("art-plan-waits"), Tone::Warning),
            (true, Some(_)) => (i.t("art-plan-later"), Tone::Neutral),
            _ if c.lane == Lane::Done => (lane_name(s, c.lane), Tone::Success),
            _ => (lane_name(s, c.lane), Tone::Accent),
        };
        let who = crate::board::who(s, c).unwrap_or_else(|| i.t("card-who-none"));
        let key = format!("issue-part-{}", c.id);
        let stands = format!("{stands} · {who}");
        let id = c.id;
        // The steps of a plan that waits are put in order, and taken out, by its menu.
        let more = crate::board::steps(s, c).and_then(|_| super::board::more(s, k, id));
        let (code, title) = (c.code.clone(), c.title.clone());
        look::piece(k, &key, code, title, stands, tone, more).on_press(move |s: &mut State| {
            crate::board::go_to(s, id);
        })
    };
    let all = crate::board::parts(s, whole.id);
    all.into_iter().map(line).collect()
}

/// The form and the questions about a card.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    edit(s, k, layer, window);
    refusal(s, k, layer, window);
    frames(s, k, layer, window);
    questions(s, k, layer, window);
}

/// Where the keyboard goes when a question or the form closes.
fn back(s: &State) -> String {
    s.board.at.map_or_else(String::new, crate::board::key)
}

fn questions(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let Some(c) = crate::board::card(s) else {
        return;
    };
    let of = [("code", c.code.as_str().into())];
    let yes = |s: &mut State, tx: &mut Tx| crate::board::yes(s, tx.clock());
    let to = s.board.to.unwrap_or(Lane::Inbox);
    let ask = |surface, key, name: &str, lost, danger| Ask {
        surface,
        key,
        title: i.ta(&format!("ask-card-{name}"), &of),
        lost,
        yes: i.t(&format!("act-card-{name}")),
        act: yes,
        danger,
    };
    let all = [
        ask(
            Surface::CardAccept,
            "card-accept",
            "accept",
            i.t("ask-card-accept-lost"),
            false,
        ),
        ask(
            Surface::CardStop,
            "card-stop",
            "stop",
            i.ta("ask-card-stop-lost", &[("lane", lane_name(s, to).into())]),
            true,
        ),
        ask(
            Surface::CardIntegrate,
            "card-integrate",
            "integrate",
            i.t("ask-card-integrate-lost"),
            false,
        ),
        ask(
            Surface::CardApprove,
            "card-approve",
            "approve",
            i.t("ask-card-approve-lost"),
            false,
        ),
    ];
    for ask in all {
        question(s, k, layer, window, ask, true, back(s));
    }
}

/// The question before an issue is refused, which is answered with why.
fn refusal(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let card = crate::board::card(s);
    let open = s.surface == Some(Surface::CardRefuse) && card.is_some();
    let code = card.map_or_default(|c| c.code.clone());
    let title = i.ta("ask-card-refuse", &[("code", code.into())]);
    dialog(k, layer, window, "card-refuse", &title, open, |d| {
        let area = TextArea::new(&s.pr.why)
            .label(i.t("ask-card-refuse-why"))
            .placeholder(i.t("ask-card-refuse-why"))
            .auto_grow(2, DECISION_LINES * 2)
            .width(None)
            .on_edit(|s: &mut State| &mut s.pr.why)
            .on_submit(|s: &mut State, tx: &mut Tx| crate::pr::refuse(s, tx.clock()))
            .autofocus();
        let no = Button::new(i.t("ask-cancel")).on_press(|s: &mut State| crate::board::shut(s));
        let off = s.pr.why.text.trim().is_empty()
            || s.model.cut_off()
            || crate::pr::sending(s, &s.pr.sent_why);
        let yes = Button::new(i.t("act-card-refuse"))
            .disabled(off)
            .on_press(|s: &mut State, tx: &mut Tx| crate::pr::refuse(s, tx.clock()));
        let ends = row()
            .gap(SP_2)
            .child(button(k, "card-refuse-no", no).press_on_return())
            .child(danger(k, "card-refuse-yes", yes).press_on_return());
        d.description(i.t("ask-card-refuse-lost"))
            .width(DIALOG_CARD_W)
            .body_padded(true)
            .child(area.plain().build(k).key("card-refuse-why").w_full())
            .footer(ends)
            .focus_return(back(s))
            .close_label(i.t("act-close"))
            .on_close(|s: &mut State| crate::board::shut(s))
    });
}

/// The form of a card. What a worker already reads is only shown.
fn edit(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let card = crate::board::card(s);
    let open = s.surface == Some(Surface::CardEdit) && card.is_some();
    let title = i.t("act-card-edit");
    let title = title.trim_end_matches('…');
    dialog(k, layer, window, "edit-card", title, open, |d| {
        let e = &s.board.edit;
        let shut = |s: &mut State| crate::board::shut(s);
        let save = |s: &mut State, tx: &mut Tx| crate::board::save(s, tx.clock());
        let wrong = crate::board::wrong(s);
        let unread = e.was.is_none();
        let off = unread || wrong.iter().any(Option::is_some);
        let say = |of: Option<&str>| of.map(|id| i.t(id));
        let fixed = card.is_some_and(|c| !crate::board::rewrites(c));
        let small = |said: String| {
            text(said)
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap()
                .w_full()
        };
        let open = s.model.card.as_ref();
        let slow = open.filter(|_| unread).and_then(|o| {
            let keys = ("card-failed", "card-waiting");
            let words = ("ui-failed-card", "ui-wait-card");
            trouble(s, k, &o.full, keys, words, Read::Card(o.id))
        });
        let name = TextInput::new(&e.title)
            .read_only(fixed || unread)
            .on_edit(|s: &mut State| &mut s.board.edit.title)
            .on_submit(save);
        let spec = TextArea::new(&e.spec)
            .label(i.t("card-spec"))
            .read_only(fixed || unread)
            .auto_grow(3, SPEC_LINES)
            .width(None)
            .on_edit(|s: &mut State| &mut s.board.edit.spec);
        let on = TextInput::new(&e.on)
            .placeholder("EXA-12, EXA-13")
            .read_only(unread)
            .on_edit(|s: &mut State| &mut s.board.edit.on)
            .on_submit(save);
        let model = TextInput::new(&e.model)
            .placeholder(i.t("card-default"))
            .read_only(unread)
            .on_edit(|s: &mut State| &mut s.board.edit.model)
            .on_submit(save);
        let strong = |id| text(i.t(id)).font(k.ty.ui_medium).color(k.c.text_base);
        let agents = ENGINES.iter().map(|code| {
            let name = match *code {
                "" => i.t("card-default"),
                code => agent_name(code).to_string(),
            };
            let look = ListRow {
                title: name,
                selected: e.agent == *code,
                ..ListRow::default()
            };
            let key = format!("agent-{}", if code.is_empty() { "none" } else { code });
            list_row(k, "agent", &key, look)
                .on_press(move |s: &mut State| s.board.edit.agent = (*code).into())
        });
        let line = |key: &str, e: El| row().key(key.to_string()).w_full().child(e);
        let body = col()
            .w_full()
            .gap(SP_4)
            .children(slow)
            .children(fixed.then(|| small(i.t("card-edit-fixed")).key("card-edit-fixed")))
            .child(line(
                "card-title",
                field(k, &i.t("card-title"), name, say(wrong[0])),
            ))
            .child(
                col()
                    .w_full()
                    .gap(SP_1)
                    .child(strong("card-spec"))
                    .child(spec.build(k).key("card-spec-text").w_full()),
            )
            .child(line(
                "card-on",
                field(k, &i.t("card-depends"), on, say(wrong[1])),
            ))
            .child(
                col()
                    .w_full()
                    .gap(SP_1)
                    .child(strong("card-agent"))
                    .child(col().w_full().children(agents)),
            )
            .child(line(
                "card-model",
                field(k, &i.t("pick-model"), model, say(wrong[2])),
            ));
        d.width(DIALOG_CARD_W)
            .description(card.map(|c| c.code.clone()).unwrap_or_default())
            .body_padded(true)
            .body_scrollable(true)
            .child(body)
            .footer(ends(s, k, "card-edit", off, save))
            .focus_return(back(s))
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

/// The frames that can be linked to the card. The ones that are linked are marked.
fn frames(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let card = crate::board::card(s);
    let open = s.surface == Some(Surface::CardDesign) && card.is_some();
    let code = card.map_or("", |c| c.code.as_str());
    let title = i.ta("card-link-design-title", &[("id", code.into())]);
    dialog(k, layer, window, "design-sheet", &title, open, |d| {
        let asked = s.model.frames.as_ref();
        let body = card.map(|c| {
            let words = ("ui-frames-failed", "ui-frames-wait");
            let read = Read::Frames(c.project.clone());
            let of = asked.filter(|f| f.0 == c.project).map(|f| &f.1);
            of_read(s, k, of, words, read, |all| {
                let rows = all.frames.iter().map(|f| {
                    let linked = |l: &moe_proto::FrameRef| l.doc == f.doc && l.frame == f.frame;
                    let look = ListRow {
                        title: f.name.clone(),
                        detail: Some(f.page.clone()),
                        selected: c.frames.iter().any(linked),
                        ..ListRow::default()
                    };
                    let to = DesignRef {
                        doc: f.doc.clone(),
                        frame: f.frame,
                    };
                    list_row(k, "frames", &format!("frame-{}", f.frame), look).on_press(
                        move |s: &mut State, tx: &mut Tx| {
                            crate::board::link(s, tx.clock(), to.clone());
                        },
                    )
                });
                col().w_full().children(rows)
            })
        });
        d.body_padded(true)
            .body_scrollable(true)
            .child(col().w_full().children(body))
            .focus_return(back(s))
            .close_label(i.t("act-close"))
            .on_close(|s: &mut State| crate::board::shut(s))
    });
}

/// Where the card is, and the menu of where it can go: what dragging it does, without the pointer.
fn lanes(s: &State, k: &Kit, layer: &mut Vec<El>, c: &Card) -> El {
    let i = &s.i18n;
    let title = i.t("card-state");
    let words = super::board::state_name(s, c);
    let inside = crate::board::is_inside(s, c);
    let is_open = s.surface == Some(Surface::Choose)
        && s.settings.picking.as_deref() == Some(crate::board::STATE);
    let mark = look::lane_mark(k, super::board::hue(c.lane), c.lane == Lane::Done);
    let trigger = quiet_picker(
        k,
        crate::board::STATE,
        (format!("{title}: {words}"), words),
        Some(mark),
        |b| {
            b.disabled(inside).on_press(|s: &mut State| {
                s.settings.picking = Some(crate::board::STATE.into());
                s.surface = Some(Surface::Choose);
            })
        },
    );
    let parts: Vec<Lane> = crate::board::parts_of_board().collect();
    let choices = parts.iter().map(|&lane| Choice {
        key: format!("lane-to-{}", lane.code()),
        label: lane_name(s, lane),
        lead: Some(look::lane_mark(
            k,
            super::board::hue(lane),
            lane == Lane::Done,
        )),
        on: Some(lane == crate::board::part_of(c.lane)),
        ..Choice::default()
    });
    let menu = pick_one(
        k,
        layer,
        "card-state-menu",
        Anchor::Trigger(trigger),
        SET_MENU_W,
        is_open,
        choices.collect(),
        move |s: &mut State, at, tx: &mut Tx| {
            s.surface = None;
            let to = parts[at];
            if crate::board::card(s).is_some_and(|c| crate::board::part_of(c.lane) != to) {
                crate::board::go(s, tx.clock(), to);
            }
        },
        |s: &mut State| s.surface = None,
    );
    let why = inside.then(|| {
        let said = text(i.t("why-card-bundled")).font(k.ty.small);
        said.color(k.c.text_faint).wrap().w_full()
    });
    col()
        .w_full()
        .gap(SP_1)
        .child(prop(k, title, menu))
        .children(why)
}

/// The menu of the effort, open.
const EFFORT: &str = "card-effort";

/// How strong the agent that works on it is, as its state is: what it is now, and a menu of the four.
fn effort(s: &State, k: &Kit, layer: &mut Vec<El>, c: &Card) -> Option<El> {
    let i = &s.i18n;
    let title = i.t("card-effort");
    let written = c.model.as_deref().filter(|m| !m.is_empty());
    let now = effort_of(written, &c.title, !c.frames.is_empty());
    // What is done and never said it has none to tell.
    if c.lane == Lane::Done && written.is_none() {
        return None;
    }
    let words = match now {
        Some(g) => i.t(&format!("grade-{g}")),
        // A model it asks for by its name.
        None => written.map(model_label)?,
    };
    let off = !s.model.local || c.lane == Lane::Done;
    if off {
        let said = text(words).font(k.ty.ui).color(k.c.text_base).pl(SP_3);
        return Some(prop(k, title, said).key("card-effort-line"));
    }
    let is_open =
        s.surface == Some(Surface::Choose) && s.settings.picking.as_deref() == Some(EFFORT);
    let named = (format!("{title}: {words}"), words);
    let trigger = quiet_picker(k, EFFORT, named, None, |b| {
        b.on_press(|s: &mut State| {
            s.settings.picking = Some(EFFORT.into());
            s.surface = Some(Surface::Choose);
        })
    });
    let choices = GRADES.iter().map(|(g, _)| Choice {
        key: format!("card-effort-{g}"),
        label: i.t(&format!("grade-{g}")),
        about: Some(i.t(&format!("grade-{g}-hint"))),
        on: Some(now == Some(*g)),
        ..Choice::default()
    });
    let menu = pick_one(
        k,
        layer,
        "card-effort-menu",
        Anchor::Trigger(trigger),
        SET_MENU_W,
        is_open,
        choices.collect(),
        move |s: &mut State, at, tx: &mut Tx| {
            s.surface = None;
            let to = GRADES[at].0;
            if now == Some(to) {
                return;
            }
            let command = |c: &Card| Command::EditCard {
                card: c.id,
                title: None,
                spec: None,
                urgent: None,
                depends_on: None,
                model: Some(to.into()),
                agent: None,
            };
            crate::board::write_one(s, tx.clock(), command);
        },
        |s: &mut State| s.surface = None,
    );
    Some(prop(k, title, menu).key("card-effort-line"))
}

/// Who does it. A press shows all that is theirs.
fn who(s: &State, k: &Kit, c: &Card) -> El {
    let i = &s.i18n;
    let title = i.t("card-who");
    let by = match crate::board::who(s, c) {
        Some(name) => {
            let look = Button::new(name.clone()).on_press({
                let name = name.clone();
                move |s: &mut State| {
                    s.board.only = crate::board::Only::All;
                    s.board.query = rune::TextEdit::new(&name);
                    crate::board::leave(s);
                }
            });
            quiet(k, "card-who", look).help(i.ta("card-who-all", &[("name", name.into())]))
        }
        None => text(i.t("card-who-none"))
            .font(k.ty.ui)
            .color(k.c.text_faint)
            .pl(SP_3),
    };
    prop(k, title, by)
}

/// A property: its name, quiet, and beside it what it is. What takes some lines has its name by the first.
fn prop(k: &Kit, name: String, is: El) -> El {
    let high = match width(k) {
        Width::Compact => TOUCH_H,
        _ => ROW_LIST,
    };
    let name = text(name).font(k.ty.small).color(k.c.text_faint);
    let name = row()
        .h(high)
        .w(PROP_W)
        .items_center()
        .child(name.truncate());
    let is = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(high)
        .items_center()
        .child(is.shrink().min_w(0.0));
    row().w_full().gap(SP_2).child(name).child(is)
}

/// The box of a decision.
pub(super) fn decision(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let area = TextArea::new(&s.board.decision)
        .label(i.t("act-card-decide"))
        .placeholder(i.t("card-decide-hint"))
        .auto_grow(1, DECISION_LINES)
        .width(None)
        .on_edit(|s: &mut State| &mut s.board.decision)
        .on_submit(|s: &mut State, tx: &mut Tx| crate::board::decide(s, tx));
    let area = if s.board.deciding {
        area.autofocus()
    } else {
        area
    };
    let many = s.board.decision.text.contains('\n');
    let calls = comments::calls(s, k);
    let area = area.plain().build(k).key(crate::board::DECISION).w_full();
    let send = act(s, k, "card-decide").unwrap_or_else(rune::el);
    let boxed = box_of(k, "card-decide-box", many, area, send);
    col().w_full().gap(SP_2).children(calls).child(boxed)
}

/// What is done to an issue now: the first of them that it takes is the button over its properties.
const LEADS: [&str; 3] = ["card-integrate", "card-start", "card-session"];

/// The one thing to do now, and under it the way to stop who works on it. What is done once in a while is in the menu at the foot.
fn lead(s: &State, k: &Kit, c: &Card) -> Option<El> {
    // With its parts the page has a button of its own for the integration.
    let parts = crate::pr::has_parts(s, c.id);
    let all = LEADS.iter().filter(|id| !parts || **id != "card-integrate");
    let all = || all.clone().filter_map(|id| actions::find(id));
    let fit = all().find(|a| a.is_listed(s) && a.blocked(s).is_none());
    let main = fit.or_else(|| all().find(|a| a.is_listed(s)));
    let main = main.and_then(|a| {
        // To look at who works on it is no step of the work.
        let look = match a.id {
            "card-session" => ButtonVariant::default(),
            _ => ButtonVariant::Submit,
        };
        act_as(s, k, a.id, Some(look))
    });
    let stop = act_as(s, k, "card-stop", Some(ButtonVariant::GhostMuted));
    let held = super::board::held(s, c).map(|said| {
        let said = text(said).font(k.ty.small).color(k.c.text_faint);
        said.wrap().w_full().key("card-held")
    });
    let all: Vec<El> = main.into_iter().chain(stop).map(El::w_full).collect();
    let none = all.is_empty() && held.is_none();
    (!none).then(|| col().w_full().gap(SP_1).children(all).children(held))
}

/// One of the things an issue is or is not, with its switch at the end of the line.
fn turned(s: &State, k: &Kit, id: &'static str) -> Option<El> {
    let a = actions::find(id).filter(|a| a.is_listed(s))?;
    let name = a.name(&s.i18n);
    let look = Switch::new(a.on.is_some_and(|on| on(s)))
        .label(name.clone())
        .hide_label()
        .disabled(a.blocked(s).is_some())
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press_over(s, tx);
        });
    let name = text(name).font(k.ty.small).color(k.c.text_faint);
    let line = row()
        .w_full()
        .min_h(ROW_LIST)
        .gap(SP_2)
        .items_center()
        .child(name.truncate().grow(1.0).shrink().min_w(0.0))
        .child(switch(k, &format!("open-{id}"), look));
    Some(line.help(a.help(&s.i18n)))
}

/// The screens it follows: a press compares one with what was made. With none, the way to link the first.
fn design(s: &State, k: &Kit, c: &Card) -> Option<El> {
    let names = c.frames.iter().enumerate().map(|(n, f)| {
        let look = Button::new(format!("{} · {}", f.page, f.name));
        let look = look.on_press(move |s: &mut State| crate::board::compare(s, n));
        quiet(k, &format!("design-of-{n}"), look).max_w_full()
    });
    let link = actions::find("card-design").filter(|a| a.is_listed(s));
    let link = link.map(|a| {
        let look = Button::new(a.name(&s.i18n)).disabled(a.blocked(s).is_some());
        let look = look.on_press(move |s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press_over(s, tx);
        });
        quiet(k, "open-card-design", look).help(a.help(&s.i18n))
    });
    let all: Vec<El> = names.chain(link).map(|e| row().child(e)).collect();
    (!all.is_empty()).then(|| {
        let all = col().w_full().children(all);
        prop(k, s.i18n.t("panel-design"), all).key("card-frames")
    })
}

/// The way to all that is done to an issue once in a while.
fn more(s: &State, k: &Kit, c: &Card) -> Option<El> {
    let id = c.id;
    (!actions::menu("card-more").is_empty()).then(|| {
        let look = Button::new(s.i18n.t("act-more")).on_press(move |s: &mut State| {
            // The menu is over this page, and closes back to it.
            crate::board::go_to(s, id);
            crate::board::ask(s, id, None);
        });
        quiet(k, crate::board::ACTS, look).w_full()
    })
}

/// The engines a card can ask for; the first is what its project uses.
const ENGINES: [&str; 4] = ["", "claude", "codex", "agy"];

/// The same button as in a menu, inside the open card, which stays open.
pub(super) fn act(s: &State, k: &Kit, id: &'static str) -> Option<El> {
    act_as(s, k, id, None)
}

/// [`act`], as large as a button may be and looking as it is told to.
fn act_as(s: &State, k: &Kit, id: &'static str, look_as: Option<ButtonVariant>) -> Option<El> {
    let a = actions::find(id)?;
    if !a.is_listed(s) {
        return None;
    }
    let off = a.blocked(s);
    let press = |s: &mut State, tx: &mut Tx| {
        s.from_keys = false;
        a.press_over(s, tx);
    };
    let on = a.on.is_some_and(|on| on(s));
    let look = Button::new(a.name(&s.i18n))
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::default()
        })
        .disabled(off.is_some());
    let blocked = off.is_some();
    let help = off.unwrap_or_else(|| a.help(&s.i18n));
    // One step is the next one; the others are there without calling.
    let main = ["card-start", "card-integrate", "card-decide", "card-retry"];
    let key = format!("open-{id}");
    // Words alone do not look like buttons without a pointer over them.
    let touch = width(k) == Width::Compact;
    let drawn = if let Some(v) = look_as {
        button(k, &key, look.variant(v).on_press(press))
    } else if on || touch || main.contains(&id) {
        button(k, &key, look.on_press(press))
    } else {
        small(k, &key, a.name(&s.i18n), |b| {
            b.disabled(blocked).on_press(press)
        })
    };
    Some(drawn.help(help))
}

/// What there is to say about this read under what it shows: that it failed, or that it takes long.
fn trouble<T>(
    s: &State,
    k: &Kit,
    of: &Fetch<T>,
    keys: (&'static str, &'static str),
    words: (&str, &str),
    read: Read,
) -> Option<El> {
    match (&of.load, of.patience) {
        (
            Load::Failed {
                error: LoadError::Offline,
                ..
            },
            _,
        ) => None,
        (Load::Failed { error, .. }, _) => Some(failure(s, k, keys.0, words.0, error, read)),
        (Load::Loading { .. } | Load::Refreshing { .. }, Patience::Slow) => {
            Some(waiting_over(s, k, keys.1, words.1, read))
        }
        _ => None,
    }
}

/// What is read of it, and what it is set to.
pub(super) fn body(s: &State, k: &Kit, layer: &mut Vec<El>, lean: &Card) -> (Vec<El>, Vec<El>) {
    let i = &s.i18n;
    let open = s.model.card.as_ref().filter(|o| o.id == lean.id);
    let full = open.and_then(|o| o.full.shown());
    let quiet = |said: String| {
        text(said)
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .w_full()
    };
    // What to do now, then what it is, then who looks at it, and at the foot what is rarely done.
    let (mut out, mut props) = (Vec::new(), Vec::new());
    props.extend(lead(s, k, lean));
    // Only after a check that did not pass is there one to run again.
    let log_of = open.and_then(|o| o.log.shown());
    let last = log_of.and_then(|all| all.iter().rev().find(|e| is_check(e)));
    if last.is_some_and(failed) {
        props.extend(act(s, k, "card-retry").map(El::w_full));
    }
    let mut facts = vec![lanes(s, k, layer, lean), who(s, k, lean)];
    if let Some(info) = worker_of(s, lean) {
        let now = text(super::state_of(s, info)).font(k.ty.ui);
        let now = now
            .color(k.c.text_base)
            .truncate()
            .pl(SP_3)
            .key("card-worker");
        facts.push(prop(k, i.t("card-now"), now));
    }
    facts.extend(effort(s, k, layer, lean));
    let turns = ["card-urgent", "card-public"];
    facts.extend(turns.iter().filter_map(|id| turned(s, k, id)));
    facts.extend(design(s, k, lean));
    props.push(col().key("card-facts").w_full().children(facts));
    let signs: Vec<El> = chips(s, k, lean)
        .into_iter()
        .chain(about(s, k, lean))
        .collect();
    if !signs.is_empty() {
        props.push(row().w_full().flex_wrap().gap(SP_1).children(signs));
    }
    props.extend(comments::marks(s, k, lean));

    // The list has only the start of the words. They are shown while the rest comes.
    let spec = full.map_or(&lean.spec, |c| &c.spec);
    let asked = if spec.trim().is_empty() {
        quiet(i.t("card-no-spec"))
    } else {
        asked(s, k, lean, spec, full.is_some())
    };
    let slow = open.and_then(|o| {
        let keys = ("card-failed", "card-waiting");
        let words = ("ui-failed-card", "ui-wait-card");
        trouble(s, k, &o.full, keys, words, Read::Card(lean.id))
    });
    // The title is over it, and says what it is.
    out.push(
        col()
            .key("card-spec")
            .w_full()
            .gap(SP_2)
            .child(asked)
            .children(slow),
    );

    let pieces = parts(s, k, lean);
    if !pieces.is_empty() {
        out.push(look::part(k, "card-parts", i.t("card-parts"), pieces));
    }

    let note = crate::cards::note(full.unwrap_or(lean));
    if !note.is_empty() {
        let note = said(k, Markdown::new(note.to_string()), false);
        out.push(look::part(k, "card-note", i.t("card-note"), [note]));
    }
    if lean.bundle {
        let all = members(s, k, lean);
        out.push(look::part(k, "card-members", i.t("bundle-label"), all));
    }
    if let Some(r) = &lean.consequences {
        out.push(consequences(s, k, r, lean.accepted));
    }
    props.extend(more(s, k, lean));
    if let Some(open) = open {
        out.extend(log(s, k, lean, &open.log));
    }
    (out, props)
}

/// The report behind the sentence under the title, closed until it is asked for: it is written for the agents.
fn consequences(s: &State, k: &Kit, r: &Report, accepted: bool) -> El {
    let i = &s.i18n;
    let open = s.board.report;
    let name = match open {
        true => "impact-report-hide",
        false => "impact-report-show",
    };
    let turn = small(k, "card-report", i.t(name), |b| {
        b.on_press(|s: &mut State| s.board.report = !s.board.report)
    });
    let yes = accepted.then(|| {
        let said = i.t("card-log-ack");
        look::chip(k, Some(&icons::CHECK), said, Tone::Success).key("card-accepted")
    });
    let ends = act(s, k, "card-accept").into_iter().chain(yes);
    let ends = ends.chain([turn]);
    let ends = row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(SP_2)
        .children(ends);
    let body = open.then(|| report(s, k, r)).into_iter().flatten();
    let body = body.chain([ends]);
    look::part(k, "card-consequences", i.t("consequences-title"), body)
}

fn report(s: &State, k: &Kit, r: &Report) -> Vec<El> {
    let i = &s.i18n;
    let small = |said: String, ink| text(said).font(k.ty.small).color(ink).wrap().w_full();
    let strong = |id: &str| text(i.t(id)).font(k.ty.small_medium).color(k.c.text_muted);
    let mut body = Vec::new();
    if r.irreversible {
        let said = i.t("consequences-irreversible");
        let chip = look::chip(k, Some(&icons::WARNING_CIRCLE), said, Tone::Danger);
        body.push(row().child(chip));
    }
    if !r.affected.is_empty() {
        body.push(strong("consequences-affected"));
        let who = r.affected.iter();
        body.extend(who.map(|a| small(format!("{}: {}", a.who, a.how), k.c.text_base)));
    }
    body.push(strong("consequences-friction"));
    body.extend(AXES.iter().zip(&r.axes).map(|(name, a)| {
        let name = i.t(&format!("consequences-axis-{name}"));
        look::axis(k, name, a.score, a.reason.clone())
    }));
    if !r.mitigations.is_empty() {
        body.push(strong("consequences-mitigations"));
        let all = r.mitigations.iter();
        body.extend(all.map(|m| small(format!("· {m}"), k.c.text_base)));
    }
    body
}

/// The words of a line of the log. A move has the codes of two lanes, which a person knows by their names, and what happened to a draft is
/// written for the agents (`moe-db`, `draft.rs`).
fn moved(s: &State, e: &CardLogEntry) -> String {
    if e.kind == "draft" {
        let id = match e.text.as_str() {
            "waits for the user's yes" => "card-draft-waits",
            "approved by the user" => "card-draft-approved",
            "put off by the user" => "card-draft-later",
            other
                if let Some(steps) =
                    other.strip_prefix("the user put the steps in this order: ") =>
            {
                return s.i18n.ta("card-steps-ordered", &[("steps", steps.into())]);
            }
            other if let Some(of) = other.strip_prefix("taken out of ") => {
                let of = of.strip_suffix(" by the user").unwrap_or(of);
                return s.i18n.ta("card-step-taken", &[("of", of.into())]);
            }
            other => {
                let of = other.strip_prefix("a part of ").unwrap_or(other);
                return s.i18n.ta("card-part-of", &[("of", of.into())]);
            }
        };
        return s.i18n.t(id);
    }
    if let Some(lane) = e.text.strip_prefix("created in ")
        && let Some(lane) = Lane::ALL.into_iter().find(|l| l.code() == lane)
    {
        let lane = lane_name(s, lane);
        return s.i18n.ta("card-log-created", &[("lane", lane.into())]);
    }
    if e.text.starts_with("edited by the user: ") {
        return s.i18n.t("card-log-edited");
    }
    match lanes_of(s, e) {
        Some((moved, "")) => moved,
        Some((moved, why)) => format!("{moved}. {why}"),
        None => e.text.clone(),
    }
}

/// From where to where a card went, by the names of the lanes, and what was said with it.
fn lanes_of<'a>(s: &State, e: &'a CardLogEntry) -> Option<(String, &'a str)> {
    let name = |code: &str| {
        let lane = Lane::ALL.into_iter().find(|l| l.code() == code.trim());
        lane.map(|l| lane_name(s, l))
    };
    let (from, to) = e.text.split_once('→').filter(|_| e.kind == "move")?;
    let (to, why) = to.split_once(':').unwrap_or((to, ""));
    Some((format!("{} → {}", name(from)?, name(to)?), why.trim()))
}

/// A move somebody made, under their name: what they said with it is theirs as any comment is. What is a comment already is said once.
fn moved_by(s: &State, k: &Kit, id: i64, e: &CardLogEntry) -> Option<El> {
    let (moved, why) = lanes_of(s, e).filter(|_| !e.who.is_empty())?;
    if why.is_empty() || comments::has(s, id, why) {
        let who = crate::pr::who_said(s, &e.who, &e.name);
        return Some(look::logged(k, ago(s, e.at), who, moved, false));
    }
    let chip = look::chip(k, None, moved, Tone::Neutral);
    let words = said(k, Markdown::new(why.to_string()), false);
    let body = col()
        .w_full()
        .gap(SP_2)
        .child(row().child(chip))
        .child(words);
    Some(comments::by(s, k, e.at, (&e.who, &e.name), body))
}

fn is_check(e: &CardLogEntry) -> bool {
    matches!(e.kind.as_str(), "gate" | "pass" | "error")
}

fn failed(e: &CardLogEntry) -> bool {
    is_check(e) && (e.kind == "error" || e.text.contains("failed"))
}

/// What somebody said, and not only what happened.
fn is_said(e: &CardLogEntry) -> bool {
    matches!(e.kind.as_str(), "decision" | "council" | "ack")
}

/// Everything that happened to the card in its order, with what was said whole, and the box for more under it.
fn log(s: &State, k: &Kit, c: &Card, of: &Fetch<Vec<CardLogEntry>>) -> Vec<El> {
    let (i, id, draft) = (&s.i18n, c.id, c.draft);
    let keys = ("card-log-failed", "card-log-waiting");
    let words = ("ui-failed-card-log", "ui-wait-card-log");
    let slow = trouble(s, k, of, keys, words, Read::CardLog(id));
    let Some(all) = of.shown() else {
        let bones = slow.is_none() && of.patience != Patience::Quiet;
        let bones = bones.then(|| {
            let bars = loading(k);
            col()
                .key("card-log-loading")
                .busy(true)
                .w_full()
                .child(bars)
        });
        return slow.into_iter().chain(bones).collect();
    };
    let kind = |e: &CardLogEntry| {
        let known = [
            "gate", "decision", "council", "ack", "move", "note", "wait", "pass", "error", "draft",
        ];
        let known = known.contains(&e.kind.as_str());
        i.t(&format!(
            "card-log-{}",
            if known { &e.kind } else { "note" }
        ))
    };
    let council = s.model.sheets.council.shown().into_iter().flatten();
    let mut council: Vec<_> = council.filter(|d| d.card == Some(id)).collect();
    council.sort_by_key(|d| d.at);
    let mut council = council.into_iter().peekable();
    // The council's own are whole, and can be overturned.
    let whole = council.peek().is_some();
    let (older, mut blocks) = comments::exchanges(s, k, id);
    // With the parts, each round of the review is here with its tests, and the box for a comment is held at the foot.
    let parts = crate::pr::has_parts(s, id);
    if parts {
        blocks.extend(super::pr::talk_rounds(s, k, id));
        blocks.sort_by_key(|b| b.0);
    }
    let mut blocks = blocks.into_iter().peekable();
    let mut lines: Vec<El> = older.into_iter().collect();
    for e in all {
        // The instructions a worker got, and who holds the card inside Moe, are not something that happened to it.
        // The mark of an accepted report is for Moe to find: the words of the person are in a line of their own.
        let mark = e.kind == "decision" && e.text.starts_with("consequences acknowledged ");
        let tested = mark || parts && ["gate", "pass"].contains(&e.kind.as_str());
        if tested || ["brief", "lease"].contains(&e.kind.as_str()) || (whole && e.kind == "council")
        {
            continue;
        }
        while let Some(d) = council.next_if(|d| d.at <= e.at) {
            lines.push(super::sheets::decided(s, k, d));
        }
        while let Some((_, block)) = blocks.next_if(|b| b.0 <= e.at) {
            lines.push(block);
        }
        let when = ago(s, e.at);
        lines.push(if let Some(by) = moved_by(s, k, id, e) {
            by
        } else if is_said(e) {
            let words = said(k, Markdown::new(e.text.clone()), false);
            match e.kind.as_str() {
                "council" => look::remark(k, look::seat(k, &icons::SHIELD), kind(e), when, words),
                _ => comments::by(s, k, e.at, (&e.who, &e.name), words),
            }
        } else {
            look::logged(k, when, kind(e), moved(s, e), failed(e))
        });
    }
    lines.extend(blocks.map(|b| b.1));
    lines.extend(council.map(|d| super::sheets::decided(s, k, d)));
    // What was said before there were comments is in the log, and is not "nobody said anything".
    let said = all.iter().any(is_said);
    lines.extend(comments::state(s, k, id, said));
    let talk = s
        .model
        .card
        .as_ref()
        .filter(|o| o.id == id)
        .map(|o| &o.talk);
    let lost = talk.and_then(|of| {
        let keys = ("card-talk-failed", "card-talk-waiting");
        let words = ("ui-failed-card-talk", "ui-wait-card-talk");
        trouble(s, k, of, keys, words, Read::CardTalk(id))
    });
    // A draft has one box in sight, for its answer: the one for a comment is asked for.
    let writing = !draft || s.board.commenting == Some(id);
    let ask = (!writing && !parts).then(|| {
        let open = small(k, "card-comment-open", i.t("act-card-decide"), |b| {
            b.on_press(move |s: &mut State| s.board.commenting = Some(id))
        });
        row().child(open)
    });
    let part = look::part(k, "card-activity", i.t("card-activity"), lines)
        .gap(SP_3)
        .children(ask)
        .children((writing && !parts).then(|| decision(s, k)));
    slow.into_iter().chain(lost).chain([part]).collect()
}
