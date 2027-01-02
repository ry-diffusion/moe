//! The board of a project: what is going on in plain words, and a lane for each state with its cards.

use std::borrow::Cow;

use moe_core::bundle::{MemberState, done_count, member_state};
use moe_core::consequences::{Back, Badge, Report};
use moe_core::grade::effort_of;
use moe_core::one_line;
use moe_core::text::{clean_status_line, model_label};
use moe_kit::board::{self as look, Lane as LaneLook};
use moe_kit::button::{button, quiet, quiet_icon};
use moe_kit::containers::empty;
use moe_kit::controls::{Tone, tabs};
use moe_kit::feedback::loading;
use moe_kit::floating::over_page;
use moe_kit::menu::Anchor;
use moe_kit::motion::still;
use moe_kit::{
    ASK_H, CARD_H, GLYPH_MD, Hue, ISSUE_H, LANES_H, SEGMENT_GAP, SET_MENU_W, SP_2, SP_3, SP_4,
    SP_5, TALK_W, Width, bar_h, icons, width,
};
use moe_proto::lanes::lane_older;
use moe_proto::{Lane, PlanStatus, SessionInfo};
use rune::{
    DragPayload, El, GrowthSpec, KeyEvent, KeyPlatform, Mods, PayloadHover, ScrollSpec, Tx, col,
    el, row, text,
};
use rune_kit::{Button, IconButton, Kit, TextInput};

use super::conversation::{bar_of, framed};
use super::{failure, waiting};
use crate::actions;
use crate::app::{State, Surface};
use crate::board::{self, LaneOf, Only, Over, key as key_of};
use crate::cards::Card;
use crate::commands::menu_at;
use crate::load::{Load, LoadError};
use crate::machines;
use crate::model::{Patience, Read};
use crate::project;
use crate::tabs;
use crate::tree::{running, unix_now};

pub(super) const MORE: &str = "card-more";

pub(super) fn board(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let project = s.model.board.clone().unwrap_or_default();
    let name = project::name(s, &project);
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let said = vec![
        words(name, k.c.text_muted).shrink(),
        words("/".into(), k.c.text_faint),
        words(s.i18n.t("board-title"), k.c.text_base),
    ];
    let bar = bar_of(s, k, layer, said, ends(s, k));
    menu(s, k, layer);
    let compact = width(k) == Width::Compact;
    let (side, foot) = if compact { (SP_3, SP_2) } else { (SP_5, SP_3) };
    // The box floats over the end of the page: the last line has room to come out from under it.
    let room = ASK_H + foot + SP_4;
    let page = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(side)
        .pt(bar_h(k) + SP_2)
        .scroll_margin(bar_h(k))
        .pb(room)
        .gap(SP_3)
        .scroll(ScrollSpec::default())
        .scroll_margin(room)
        .child(head(s, k))
        .children(body(s, k));
    let page = tabs::scrolls(s, "board", page);
    let ask = row().w_full().max_w(TALK_W);
    let ask = ask.child(orchestrator(s, &over_page(k)));
    // Under the box there is the page, not the slice of a line that passes behind it.
    let ground = moe_kit::floating::footed(k, foot);
    let ask = row()
        .key("board-foot")
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .px(side)
        .pb(foot)
        .justify_center()
        .wheel_scrolls(tabs::part(s, "board"))
        .child(ask);
    let inside = col().w_full().grow(1.0).min_h(0.0).child(page);
    let inside = inside.child(ground).child(ask);
    framed(s, k, "board-page", bar, inside)
}

/// A button that is its words, for an action of the registry. `None` when it does not fit what is on the screen.
pub(super) fn worded(s: &State, k: &Kit, id: &str, words: String) -> Option<El> {
    let a = actions::find(id)?;
    if !a.is_listed(s) {
        return None;
    }
    let off = a.blocked(s);
    let press = |s: &mut State, tx: &mut Tx| {
        s.from_keys = false;
        a.press(s, tx);
    };
    let look = Button::new(words).disabled(off.is_some()).on_press(press);
    let button = quiet(k, a.path.last()?, look);
    Some(button.help(off.unwrap_or_else(|| a.help(&s.i18n))))
}

/// The button on the row of a project that shows its board.
pub(super) fn board_in(s: &State, k: &Kit, project: &str) -> Option<El> {
    let a = actions::find("board-open")?;
    let path = project.to_string();
    let name = a.name(&s.i18n);
    let look = IconButton::new(&icons::COLUMNS)
        .label(name.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            board::open(s, tx.clock(), path.clone());
        });
    let button = quiet_icon(k, &format!("board-in-{project}"), look).size(GLYPH_MD, GLYPH_MD);
    let button = button.focus_group_item(false).help(name);
    Some(button.help_keys(a.keycaps(KeyPlatform::current())))
}

/// The way to the other look of the cards: a list, or columns.
fn pages(s: &State, k: &Kit) -> El {
    let (icon, id) = if s.board.columns {
        (&icons::LIST_CHECKS, "issues-list")
    } else {
        (&icons::COLUMNS, "issues-columns")
    };
    let name = s.i18n.t(id);
    let look = IconButton::new(icon)
        .label(name.clone())
        .on_press(|s: &mut State| s.board.columns = !s.board.columns);
    quiet_icon(k, "board-pages", look).help(name)
}

/// What the project is set to, by the sign it has everywhere.
fn gear(s: &State, k: &Kit) -> Option<El> {
    let a = actions::find("board-queue")?;
    let name = a.name(&s.i18n);
    let look = IconButton::new(&icons::GEAR_SIX)
        .label(name.clone())
        .disabled(a.blocked(s).is_some())
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press(s, tx);
        });
    Some(quiet_icon(k, a.path.last()?, look).help(name))
}

/// Which of them are shown.
fn only(s: &State, k: &Kit) -> El {
    let names = [
        "issues-all",
        "issues-active",
        "issues-waiting",
        "issues-urgent",
    ];
    let labels = names.map(|id| s.i18n.t(id));
    let on = Only::ALL.iter().position(|o| *o == s.board.only);
    tabs(
        k,
        "issues-only",
        &labels,
        on.unwrap_or(0),
        |s: &mut State, at, _| {
            s.board.only = Only::ALL[at];
        },
    )
}

fn search(s: &State, k: &Kit) -> El {
    let words = s.i18n.t("issues-search");
    let field = TextInput::new(&s.board.query).on_edit(|s: &mut State| &mut s.board.query);
    let bar = moe_kit::controls::search(k, "issues-search", words, field);
    if width(k) == Width::Compact {
        bar
    } else {
        bar.w(SET_MENU_W)
    }
}

/// The queue is on, has cards and starts none: every slot is taken (card MOE-1328). A card that waits for the person keeps its worker.
fn full(s: &State, k: &Kit) -> Option<El> {
    let of = s.model.board_settings().filter(|of| of.queue)?;
    let cards = board::cards(s);
    let holds: Vec<_> = cards.iter().filter(|c| c.in_wip()).collect();
    if holds.is_empty()
        || holds.len() < of.worker_limit as usize
        || !cards.iter().any(|c| c.lane == Lane::Inbox)
    {
        return None;
    }
    let you = holds.iter().filter(|c| c.lane == Lane::NeedsYou).count();
    let (id, tone) = if you == holds.len() {
        ("board-stopped", Tone::Warning)
    } else {
        ("board-full", Tone::Neutral)
    };
    let said = s
        .i18n
        .ta(id, &[("n", holds.len().into()), ("you", you.into())]);
    Some(look::chip(k, None, said, tone).key("board-full"))
}

fn head(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let limits = s.model.board_settings().filter(|_| s.board.details);
    let limits = limits.map(|of| {
        let cards = board::cards(s);
        let at_work = cards.iter().filter(|c| c.in_wip()).count();
        let waits = cards.iter().filter(|c| c.queue_place.is_some()).count();
        let gates = cards.iter().filter(|c| c.lane == Lane::Validating).count();
        let said = i.ta(
            "board-limits",
            &[
                ("n", at_work.into()),
                ("max", of.worker_limit.into()),
                ("waiting", waits.into()),
                ("gates", gates.into()),
            ],
        );
        look::chip(k, None, said, Tone::Neutral).key("board-limits")
    });
    row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(SP_2)
        // In the smallest window they are wider than it.
        .child(row().shrink().min_w(0.0).scroll_x().child(only(s, k)))
        .children(full(s, k))
        .children(limits)
        .child(el().grow(1.0))
        .child(search(s, k))
}

/// What is done with the project as a whole, in the bar: the cards have the page.
fn ends(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let details = i.t(if s.board.details {
        "plain-hide-details"
    } else {
        "plain-details"
    });
    let named = |id: &str| worded(s, k, id, actions::find(id)?.name(i));
    if width(k) == Width::Compact {
        return gear(s, k).into_iter().collect();
    }
    let all = [
        worded(s, k, "board-details", details),
        named("board-orchestrator"),
        Some(pages(s, k)),
        gear(s, k),
    ];
    all.into_iter().flatten().collect()
}

/// What is under the head: the lanes, or why there are none yet.
fn body(s: &State, k: &Kit) -> Vec<El> {
    let cards = &s.model.cards;
    let failed = |error| {
        let words = "ui-failed-cards";
        failure(s, k, "cards-failed", words, error, Read::Cards)
    };
    if cards.shown().is_none() {
        return vec![match (&cards.load, cards.patience) {
            (
                Load::Failed {
                    error: LoadError::Offline,
                    ..
                },
                _,
            ) => bones(&still(k)),
            (Load::Failed { error, .. }, _) => failed(error),
            (_, Patience::Slow) => waiting(s, k, "cards-waiting", "ui-wait-cards", Read::Cards),
            // It is there at once most of the time: a loader that flashes is worse than none.
            (_, Patience::Quiet) => el(),
            _ => bones(k),
        }];
    }
    let error = cards.load.error().filter(|e| **e != LoadError::Offline);
    let mut out: Vec<El> = error.map(failed).into_iter().collect();
    let all = board::cards(s);
    if all.is_empty() {
        let hint = text(s.i18n.t("board-empty-hint"))
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .align(rune::Align::Center);
        let words = s.i18n.t("board-empty");
        out.push(empty(k, "board-empty", &icons::COLUMNS, words, Some(hint)));
    }
    if board::is_splitting(s) {
        let words = moe_kit::talk::shimmer(k, s.i18n.t("board-splitting"), k.ty.ui, k.c.text_muted);
        out.push(
            row()
                .key("board-splitting")
                .role("status")
                .px(SP_3)
                .child(words),
        );
    }
    out.push(if s.board.columns {
        lanes(s, k)
    } else {
        issues(s, k)
    });
    out
}

fn bones(k: &Kit) -> El {
    col()
        .key("board-loading")
        .busy(true)
        .w_full()
        .grow(1.0)
        .child(loading(k))
}

/// Where work is asked for: a line for the orchestrator of the project, and its conversation.
fn orchestrator(s: &State, k: &Kit) -> El {
    let ask = actions::find("board-ask").map(|a| a.name(&s.i18n));
    let ask = ask.unwrap_or_default();
    let field = TextInput::new(&s.board.ask)
        .label(ask.clone())
        .placeholder(s.i18n.t(board::ask_hint(k)))
        .width(None)
        .on_edit(|s: &mut State| &mut s.board.ask)
        .on_submit(|s: &mut State, tx: &mut Tx| {
            if let Some(a) = actions::find("board-ask") {
                a.press(s, tx);
            }
        });
    let field = field.plain().build(k).key(board::ASK);
    let send = actions::find("board-ask").and_then(|a| {
        let look = IconButton::new(&icons::PAPER_PLANE_TILT)
            .label(ask.clone())
            .disabled(a.blocked(s).is_some())
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.from_keys = false;
                a.press(s, tx);
            });
        let button = moe_kit::button::send(k, a.path.last()?, look);
        Some(button.help(a.blocked(s).unwrap_or(ask)))
    });
    look::afloat(k, look::ask(k, "board-orchestrator-line", field, send))
}

fn tone(lane: Lane) -> Tone {
    match lane {
        Lane::Building | Lane::Validating => Tone::Accent,
        Lane::NeedsYou => Tone::Warning,
        Lane::Ready | Lane::Done => Tone::Success,
        Lane::Inbox | Lane::Paused => Tone::Neutral,
    }
}

/// Each state has a colour of its own, but for what was put aside.
pub(super) fn hue(lane: Lane) -> Option<Hue> {
    Some(match lane {
        Lane::Inbox => Hue::Teal,
        Lane::Building => Hue::Orange,
        Lane::Validating => Hue::Purple,
        Lane::NeedsYou => Hue::Yellow,
        Lane::Ready => Hue::Green,
        Lane::Done => Hue::Green,
        Lane::Paused => return None,
    })
}

/// A draft has the colour of what calls until it is answered, and of nothing once it was put off. One that is ready has its own.
fn hue_of(lane: Lane, c: &Card) -> Option<Hue> {
    match (c.draft, &c.answer) {
        (true, None) => hue(Lane::NeedsYou),
        (true, Some(_)) => None,
        _ if c.lane == Lane::Ready => hue(Lane::Ready),
        _ => hue(lane),
    }
}

pub(super) fn lane_name(s: &State, lane: Lane) -> String {
    s.i18n.t(&format!("lane-{}", lane.code()))
}

/// The state of this card, in words.
pub(super) fn state_name(s: &State, c: &Card) -> String {
    match c.draft {
        true => s.i18n.t("lane-draft"),
        false => lane_name(s, board::part_of(c.lane)),
    }
}

fn lanes(s: &State, k: &Kit) -> El {
    row()
        .key("lanes")
        .w_full()
        .grow(1.0)
        .min_h(LANES_H)
        .gap(SP_3)
        .items_stretch()
        .scroll_x()
        .children(s.model.lanes.iter().map(|l| lane(s, k, l)))
}

fn lane(s: &State, k: &Kit, of: &LaneOf) -> El {
    let (lane, code) = (of.lane, of.code());
    let folds = lane == Lane::Paused;
    let folded = folds && board::is_folded(s, lane);
    let some = of.count > 0;
    let quiet = matches!(lane, Lane::Inbox | Lane::Paused | Lane::Done) && !of.draft;
    let asks = if of.draft { Lane::NeedsYou } else { lane };
    let l = LaneLook {
        name: s.i18n.t(&format!("lane-{code}")),
        count: of.count,
        tone: tone(asks),
        hue: hue(asks),
        calls: some && asks == Lane::NeedsYou,
        lit: some && !quiet,
        ended: lane == Lane::Done,
        folded: folds.then_some(folded),
        over: s.board.over == Some(Over::Lane(lane)),
        flat: false,
    };
    let fold = actions::find("board-paused").and_then(|a| a.path.last());
    let head = look::lane_head(k, fold.filter(|_| folds).unwrap_or(&"lane-head"), &l);
    let head = if folds {
        head.on_press(|s: &mut State, tx: &mut Tx| {
            if let Some(a) = actions::find("board-paused") {
                a.press(s, tx);
            }
        })
    } else {
        head.key(format!("lane-head-{code}"))
    };
    let body = (!folded).then(|| list(s, k, of));
    let to = move |s: &State, id| board::over_lane(s, id, lane);
    let whole = look::lane(k, &format!("lane-{code}"), &l, head, body);
    // A card is made a draft by who writes it, and never by being put there.
    if of.draft {
        return whole;
    }
    takes(whole, move |s, id| to(s, id).is_some(), to)
}

/// Every card in one list, under the name of its state.
fn issues(s: &State, k: &Kit) -> El {
    let narrows = board::narrows(s);
    // A state with nothing in it says nothing: it is left out.
    let there = |of: &&LaneOf| match narrows {
        true => !board::found(s, of).is_empty(),
        false => of.count > 0,
    };
    let parts = board::in_list(s).filter(there);
    let parts: Vec<El> = parts.map(|of| issues_of(s, k, of)).collect();
    let some = narrows || !parts.is_empty();
    let said = |id: &str| {
        let words = text(s.i18n.t(id)).font(k.ty.small);
        row()
            .key(id.to_string())
            .w_full()
            .px(SP_3)
            .child(words.color(k.c.text_faint).wrap().w_full())
    };
    // What hides them is said, and is one press from gone.
    let none = (parts.is_empty() && narrows).then(|| {
        let look = Button::new(s.i18n.t("issues-clear")).on_press(|s: &mut State| {
            s.board.only = Only::All;
            s.board.query = rune::TextEdit::default();
        });
        let clear = quiet(k, "issues-clear", look);
        col()
            .w_full()
            .gap(SP_2)
            .child(said("issues-none"))
            .child(row().child(clear))
    });
    col()
        .key("issues")
        .w_full()
        .gap(SP_3)
        .children(parts)
        .children(none)
        .children((some && width(k) != Width::Compact).then(|| said("issues-keys")))
}

fn issues_of(s: &State, k: &Kit, of: &LaneOf) -> El {
    let (lane, code) = (of.lane, of.code());
    let ids = board::found(s, of);
    let looks = board::narrows(s);
    let count = if looks { ids.len() } else { of.count };
    // What is looked for is shown wherever it is.
    let folded = board::is_folded(s, lane) && !looks && !of.draft;
    let some = count > 0;
    let asks = if of.draft { Lane::NeedsYou } else { lane };
    let name = s.i18n.t(&format!("lane-{code}"));
    let l = LaneLook {
        name: name.clone(),
        count,
        tone: tone(asks),
        hue: hue(asks),
        calls: some && asks == Lane::NeedsYou,
        lit: some && !matches!(asks, Lane::Inbox | Lane::Paused | Lane::Done),
        ended: lane == Lane::Done,
        folded: (!of.draft).then_some(folded),
        over: s.board.over == Some(Over::Lane(lane)),
        flat: true,
    };
    let paused = actions::find("board-paused").and_then(|a| a.path.last());
    let own = format!("issues-{code}");
    let key = match paused.filter(|_| lane == Lane::Paused) {
        Some(key) => key,
        None => own.as_str(),
    };
    let head = look::lane_head(k, key, &l);
    let head = match of.draft {
        true => head,
        false => head.on_press(move |s: &mut State| board::fold(s, lane)),
    };
    let older = lane_older(of.count) * usize::from(lane == Lane::Done && !looks);
    let body = (!folded && !ids.is_empty()).then(|| {
        let (kit, keys) = (k.clone(), ids.clone());
        let rows = ids.len() + usize::from(older > 0);
        col()
            .key(format!("issues-of-{code}"))
            // What comes after it takes its place at once, so it is not read through that.
            .transition(moe_kit::motion::fade())
            .role("list")
            .label(name)
            .focus_group()
            .w_full()
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows,
                ISSUE_H,
                move |_: &State, n| {
                    Cow::Owned(keys.get(n).map_or("older".into(), |id| key_of(*id)))
                },
                move |s: &State, n| match ids.get(n).and_then(|id| s.model.card_of(*id)) {
                    Some(c) => issue(s, &kit, (lane, n == 0, n + 1 == rows), c),
                    None => {
                        let said = s.i18n.ta("lane-older", &[("n", older.into())]);
                        look::lane_more(&kit, said)
                    }
                },
            )
            .virtual_rows_version((drawn_with(s), s.board.query.text.clone(), s.board.only))
    });
    let to = move |s: &State, id| board::over_lane(s, id, lane);
    let whole = col().key(format!("lane-{code}")).w_full().child(head);
    if of.draft {
        return whole.children(body);
    }
    takes(whole.children(body), move |s, id| to(s, id).is_some(), to)
}

fn issue(s: &State, k: &Kit, (lane, first, last): (Lane, bool, bool), c: &Card) -> El {
    let mut look = look_of(s, k, lane, c, true);
    let members = std::mem::take(&mut look.members);
    let id = c.id;
    let line = look::issue(
        k,
        &key_of(id),
        (hue_of(lane, c), lane == Lane::Done),
        (first, last && members.is_empty()),
        look,
    );
    let line = takes(
        wired(k, line, c),
        move |s, from| board::card_takes(s, from, id),
        move |s, from| board::over_card(s, from, id),
    );
    let members = (!members.is_empty()).then(|| look::issue_members(k, last, members));
    let line = col().w_full().pb(SEGMENT_GAP).gap(SEGMENT_GAP).child(line);
    line.children(members)
}

fn list(s: &State, k: &Kit, of: &LaneOf) -> El {
    let code = of.code();
    let area = col()
        .role("list")
        .label(s.i18n.t(&format!("lane-{code}")))
        .focus_group()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(SP_2)
        .scroll(ScrollSpec::default());
    let area = tabs::scrolls(s, &format!("lane-list-{code}"), area);
    let looks = board::narrows(s);
    let ids = board::found(s, of);
    if ids.is_empty() && looks {
        return area;
    }
    if ids.is_empty() {
        return area.child(look::lane_empty(k, s.i18n.t(&format!("lane-empty-{code}"))));
    }
    let older = lane_older(of.count) * usize::from(of.lane == Lane::Done && !looks);
    let (kit, lane) = (k.clone(), of.lane);
    let keys = ids.clone();
    let rows = ids.len() + usize::from(older > 0);
    let cards = col()
        .w_full()
        .gap(SP_2)
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows,
            CARD_H,
            move |_: &State, n| Cow::Owned(keys.get(n).map_or("older".into(), |id| key_of(*id))),
            move |s: &State, n| match ids.get(n).and_then(|id| s.model.card_of(*id)) {
                Some(c) => card(s, &kit, lane, c),
                None => {
                    let said = s.i18n.ta("lane-older", &[("n", older.into())]);
                    look::lane_more(&kit, said)
                }
            },
        )
        .virtual_rows_version((drawn_with(s), s.board.query.text.clone(), s.board.only));
    area.child(cards)
}

/// What the cards are drawn with besides themselves.
fn drawn_with(s: &State) -> impl std::hash::Hash + PartialEq + 'static {
    (
        s.model.lanes_rev,
        s.board.at,
        s.surface == Some(Surface::CardMenu),
        dropped(s),
        (board::picked(s), machines::seen(s)),
    )
}

/// Its checks and its review passed, and it waits to be integrated.
fn ready(s: &State, k: &Kit, c: &Card) -> Option<El> {
    let said = || s.i18n.t("lane-ready");
    (c.lane == Lane::Ready).then(|| look::chip(k, Some(&icons::CHECK), said(), Tone::Success))
}

fn urgent(s: &State, k: &Kit) -> El {
    look::chip(k, None, s.i18n.t("card-urgent"), Tone::Danger)
}

fn queued(s: &State, k: &Kit, place: u32) -> El {
    let said = s.i18n.ta("card-queue-place", &[("n", place.into())]);
    look::chip(k, None, said, Tone::Accent)
}

/// The cards it waits for.
fn waits(s: &State, k: &Kit, c: &Card) -> Option<El> {
    if c.blockers.is_empty() || c.lane == Lane::Done {
        return None;
    }
    let deps: Vec<_> = c.blockers.iter().map(|b| code_of(s, b.id)).collect();
    let said = s
        .i18n
        .ta("card-waits-for", &[("deps", deps.join(", ").into())]);
    Some(look::chip(k, None, said, Tone::Warning))
}

/// What weighs most in it, in few words, when something does: how much alone says nothing of what to look at.
fn risk(s: &State, k: &Kit, r: &Report) -> Option<El> {
    let weighs = if r.irreversible {
        "back-no"
    } else {
        r.worst()?
    };
    let said = s.i18n.t(&format!("impact-{weighs}"));
    let chip = look::chip(k, Some(&icons::WARNING_CIRCLE), said, weight(r));
    Some(chip.help(impact(s, r)))
}

pub(super) fn weight(r: &Report) -> Tone {
    match r.badge() {
        Badge::Low => Tone::Success,
        Badge::Medium => Tone::Warning,
        Badge::High => Tone::Danger,
    }
}

/// Who feels the change, what can go wrong and whether it can be taken back. A report from before the sentence (MOE-1611) says what weighs.
pub(super) fn impact(s: &State, r: &Report) -> String {
    let say = |id: &str| s.i18n.t(&format!("impact-{id}"));
    let line = r.line.clone().or_else(|| match r.worst() {
        // What comes after it already says it.
        Some("rollback") => None,
        Some(axis) => Some(format!("{}.", say(axis))),
        None => Some(say("none")),
    });
    let back = match r.back() {
        Back::Yes => "can-go-back",
        Back::Hard => "hard-to-go-back",
        Back::No => "cannot-go-back",
    };
    let all: Vec<String> = line.into_iter().chain([say(back)]).collect();
    all.join(" ")
}

/// What a line or a card says at a glance: only what the person acts on or decides by, and two at most.
fn signs(s: &State, k: &Kit, c: &Card) -> Vec<El> {
    let whole = c.part_of.filter(|_| c.draft).map(|of| {
        let said = s.i18n.ta("card-part-of", &[("of", code_of(s, of).into())]);
        look::chip(k, None, said, Tone::Neutral)
    });
    let later = (c.draft && c.answer.is_some())
        .then(|| look::chip(k, None, s.i18n.t("art-plan-later"), Tone::Neutral));
    let all = [
        whole.or(later),
        ready(s, k, c),
        c.urgent.then(|| urgent(s, k)),
        c.consequences.as_ref().and_then(|r| risk(s, k, r)),
        waits(s, k, c),
        c.queue_place.map(|n| queued(s, k, n)),
    ];
    let mut out: Vec<El> = all.into_iter().flatten().take(2).collect();
    out.extend(effort_sign(s, k, c));
    out
}

/// Its effort, or the model it asks for by name; one that is done says only what was written on it.
fn effort_sign(s: &State, k: &Kit, c: &Card) -> Option<El> {
    let written = c.model.as_deref().filter(|m| !m.is_empty());
    if written.is_none() && c.lane == Lane::Done {
        return None;
    }
    let effort = effort_of(written, &c.title, !c.frames.is_empty());
    let said = effort.map(|e| s.i18n.t(&format!("grade-{e}")));
    let said = said.or_else(|| written.map(model_label))?;
    Some(look::chip(k, None, said, Tone::Neutral))
}

/// All that a card says of itself, where there is room for it: its page.
pub(super) fn chips(s: &State, k: &Kit, c: &Card) -> Vec<El> {
    let i = &s.i18n;
    let mut out = Vec::new();
    let say = |said: String, tone| look::chip(k, None, said, tone);
    out.extend(ready(s, k, c));
    if board::is_new(s, c) {
        out.push(say(i.t("card-new"), Tone::Success));
    }
    if let Some(n) = c.issue {
        out.push(say(format!("GitHub #{n}"), Tone::Neutral));
    }
    if c.urgent {
        out.push(urgent(s, k));
    }
    if c.orchestrator {
        out.push(say(i.t("card-orchestrator"), Tone::Accent));
    }
    if let Some(who) = c.person.as_deref() {
        let said = i.ta("card-person", &[("who", who.into())]);
        out.push(say(said, Tone::Accent));
    }
    out.extend(c.queue_place.map(|n| queued(s, k, n)));
    // It keeps its worker's place while it waits: said, or a full project looks stuck for no reason (card #1156).
    if c.lane == Lane::NeedsYou && c.in_wip() {
        out.push(say(i.t("card-holds-slot"), Tone::Warning));
    }
    out.extend(waits(s, k, c));
    if c.attempts > 1 {
        let n = i.ta("card-attempt", &[("n", c.attempts.into())]);
        out.push(say(n, Tone::Neutral));
    }
    out
}

pub(super) fn code_of(s: &State, id: i64) -> String {
    let known = s.model.card_of(id).map(|c| c.code.clone());
    known.unwrap_or_else(|| moe_core::code::write(None, id))
}

/// Its design and its branch.
pub(super) fn about(s: &State, k: &Kit, c: &Card) -> Vec<El> {
    let quiet = |i, said: &str| look::chip(k, Some(i), said.into(), Tone::Neutral);
    let frames = c.frames.iter();
    let mut out: Vec<El> = frames
        .map(|f| quiet(&icons::BOOKMARK_SIMPLE, &f.name))
        .collect();
    if c.design_checked {
        let said = s.i18n.t("card-design-checked");
        out.push(look::chip(k, Some(&icons::CHECK), said, Tone::Success));
    }
    let branch = c.branch.as_deref().filter(|b| !b.is_empty());
    out.extend(branch.map(|b| quiet(&icons::GIT_BRANCH, b)));
    out
}

/// The session at work on a card, while it is one of the list.
pub(super) fn worker_of<'a>(s: &'a State, c: &Card) -> Option<&'a SessionInfo> {
    s.model.session(c.worker.as_deref()?)
}

/// Who is on the card: a person, the agent at work on it, or the orchestrator with none.
fn who(s: &State, c: &Card) -> Option<look::Who> {
    let i = &s.i18n;
    let nobody = |icon, short, help| look::Who {
        icon,
        short,
        help,
        name: None,
        at_work: false,
        asleep: false,
        plan: None,
        last: None,
    };
    if let Some(login) = c.person.as_deref() {
        let help = i.ta("card-person", &[("who", login.into())]);
        return Some(nobody(None, format!("@{login}"), help));
    }
    let orchestrator = c.orchestrator.then(|| i.t("card-orchestrator"));
    // It keeps its worker's place while it waits (card #1156).
    let holds = (c.lane == Lane::NeedsYou && c.in_wip()).then(|| i.t("card-holds-slot"));
    let Some(info) = worker_of(s, c) else {
        let icon = c.orchestrator.then_some(&icons::TREE_STRUCTURE);
        let help: Vec<_> = orchestrator.into_iter().chain(holds).collect();
        return (!help.is_empty()).then(|| nobody(icon, String::new(), help.join(" · ")));
    };
    let place = info.place.as_ref();
    let now = unix_now();
    let asleep = place.and_then(|p| p.asleep_until).filter(|at| *at > now);
    let at_work = running(info);
    let minutes = place
        .and_then(|p| p.turn_started)
        .map_or(0, |at| (now - at) / 60);
    let clock = asleep.map(|until| moe_core::sleep::clock(until, None));
    let (state, short) = match &clock {
        Some(at) => {
            let state = i.ta("sleep-badge", &[("at", at.clone().into())]);
            (state, at.clone())
        }
        None if info.status == moe_proto::SessionStatus::Connecting => {
            (i.t("worker-starting"), i.t("worker-starting"))
        }
        None if at_work => {
            let state = match minutes {
                ..=0 => i.t("worker-working"),
                m => i.ta("worker-working-for", &[("m", m.into())]),
            };
            let short = match minutes {
                ..60 => i.ta("worker-minutes", &[("m", minutes.max(1).into())]),
                60..1440 => i.ta("worker-hours", &[("h", (minutes / 60).into())]),
                _ => i.ta("worker-days", &[("d", (minutes / 1440).into())]),
            };
            (state, short)
        }
        None => (i.t("worker-idle"), i.t("worker-idle")),
    };
    let name = c.persona.as_ref().map(|p| p.name.clone());
    let name = name.unwrap_or_else(|| crate::talk::agent_name(&info.agent).to_string());
    let help: Vec<_> = orchestrator
        .into_iter()
        .chain([name.clone(), state])
        .chain(holds)
        .collect();
    let done = info.plan.iter().filter(|p| p.status == PlanStatus::Done);
    let (last, failed) = clean_status_line(info.last_message.as_deref().unwrap_or_default());
    Some(look::Who {
        icon: icons::engine(&info.agent),
        short,
        help: help.join(" · "),
        name: Some(name),
        at_work,
        asleep: asleep.is_some(),
        plan: Some((done.count(), info.plan.len())),
        last: (!last.is_empty()).then_some((last, failed)),
    })
}

/// The lines of the cards in a bundle.
pub(super) fn members(s: &State, k: &Kit, pack: &Card) -> Vec<El> {
    let line = |m: &Card| {
        let state = member_state(m.lane.code(), pack.lane.code());
        let tone = match state {
            MemberState::Done => Tone::Success,
            MemberState::Back => Tone::Warning,
            MemberState::Todo => Tone::Neutral,
        };
        let look = look::Member {
            key: format!("member-{}", m.id),
            code: m.code.clone(),
            title: m.title.clone(),
            state: s.i18n.t(&format!("bundle-state-{}", state.code())),
            tone,
            more: more(s, k, m.id),
        };
        wired(k, look::member(k, look), m)
    };
    board::members(s, pack.id).into_iter().map(line).collect()
}

/// The limit it waits for, in words.
pub(super) fn held(s: &State, c: &Card) -> Option<String> {
    let (machine, hold) = machines::holds(s, c)?;
    let why = machines::hold(s, &machine.machine, &hold);
    Some(s.i18n.ta("machine-waits", &[("why", why.into())]))
}

/// What a card says, in a column or in a line, where its buttons are only their words.
fn look_of(s: &State, k: &Kit, lane: Lane, c: &Card, in_line: bool) -> look::Card {
    let i = &s.i18n;
    let of = board::members(s, c.id);
    let bundle = c.bundle.then(|| {
        let done = done_count(&of);
        let said = [("done", done.into()), ("n", of.len().into())];
        let progress = i.ta("bundle-progress", &said);
        (
            i.t("bundle-label"),
            progress,
            !of.is_empty() && done == of.len(),
        )
    });
    let saving =
        s.model.pending.iter().any(|p| {
            p.patience != Patience::Quiet && crate::writes::card_of(&p.command) == Some(c.id)
        });
    // The limit it waits for matters more than the note, and it is words: a chip would cut it.
    // A note of several lines made a row as high as all of them.
    let note = held(s, c).or_else(|| Some(one_line(&c.note)).filter(|n| !n.is_empty()));
    let who = who(s, c);
    let mut said = format!("{} {}, {}", c.code, c.title, lane_name(s, lane));
    if c.lane == Lane::Ready {
        said = format!("{said}, {}", lane_name(s, Lane::Ready));
    }
    if let Some(w) = &who {
        said = format!("{said}, {}", w.help);
    }
    look::Card {
        code: c.code.clone(),
        title: c.title.clone(),
        note,
        chips: signs(s, k, c),
        who,
        bundle,
        members: if c.bundle {
            members(s, k, c)
        } else {
            Vec::new()
        },
        urgent: c.urgent,
        picked: s.tab(k).board.picked.contains(&c.id),
        drop: dropped(s).filter(|(id, _)| *id == c.id).map(|d| d.1),
        saving,
        said,
        acts: acts(s, k, c, in_line),
        more: more(s, k, c.id),
    }
}

fn card(s: &State, k: &Kit, lane: Lane, c: &Card) -> El {
    let look = look_of(s, k, lane, c, false);
    let id = c.id;
    let whole = wired(k, look::card(k, &key_of(id), tone(lane), look), c);
    takes(
        whole,
        move |s, from| board::card_takes(s, from, id),
        move |s, from| board::over_card(s, from, id),
    )
}

/// What a card can do at once.
fn acts(s: &State, k: &Kit, c: &Card, in_line: bool) -> Vec<El> {
    let one = |id: &str, there: bool, off: bool| {
        let a = actions::find(id).filter(|_| there)?;
        let id = c.id;
        let look = Button::new(a.name(&s.i18n)).disabled(off).on_press(
            move |s: &mut State, tx: &mut Tx| {
                s.board.at = Some(id);
                s.from_keys = false;
                a.press(s, tx);
            },
        );
        let help = if off {
            s.i18n.t("act-only-here")
        } else {
            a.help(&s.i18n)
        };
        let key = format!("{}-{id}", a.path.last()?);
        let drawn = if in_line {
            quiet(k, &key, look).h(ISSUE_H - SP_2)
        } else {
            button(k, &key, look)
        };
        Some(drawn.focus_group_item(false).help(help))
    };
    let start = one("card-start", board::starts(s, c), false);
    let held = one("card-limit", machines::holds(s, c).is_some(), false);
    let local = s.model.local;
    let integrate = one("card-integrate", board::integrates(s, c), !local);
    [start, held, integrate].into_iter().flatten().collect()
}

/// The ⋯ of a card. The keyboard has Shift+F10 on the card, and the search.
pub(super) fn more(s: &State, k: &Kit, id: i64) -> Option<El> {
    let name = s.i18n.t("ui-more-actions");
    let press = move |s: &mut State| board::ask(s, id, None);
    let look = IconButton::new(&icons::DOTS_THREE)
        .label(name.clone())
        .on_press(press);
    let button = quiet_icon(k, &format!("{MORE}-{id}"), look).size(GLYPH_MD, GLYPH_MD);
    let place = row().child(button.focus_group_item(false).help(name));
    let held = s.surface == Some(Surface::CardMenu) && s.board.at == Some(id);
    // The menu opens under the part with this key.
    let place = if held {
        place.key(format!("{MORE}-menu-trigger"))
    } else {
        place
    };
    (!actions::menu(MORE).is_empty()).then_some(place)
}

pub(super) fn menu(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if s.surface != Some(Surface::CardMenu) {
        return;
    }
    let Some(id) = s.board.at else { return };
    // Under a bundle it is a line, not a card.
    let pack = s.model.card_of(id).and_then(|c| c.pack_id);
    let part = match pack.and_then(|p| s.model.card_of(p)) {
        // On the page of an issue it is one of its parts.
        _ if board::page(s).is_some() => format!("issue-part-{id}"),
        Some(_) => format!("member-{id}"),
        None => key_of(id),
    };
    let from = match s.board.menu_at {
        Some(at) => Anchor::Point(at, part),
        None => Anchor::Part(part),
    };
    menu_at(s, k, layer, Surface::CardMenu, MORE, from);
}

/// The card that shows where the one that is dragged would go, and whether that is inside it.
fn dropped(s: &State) -> Option<(i64, bool)> {
    match s.board.over? {
        Over::Before(id) => Some((id, false)),
        Over::Into(id) => Some((id, true)),
        Over::Lane(_) => None,
    }
}

/// What is carried while a card is dragged: its number.
struct Carried(i64);

/// A place where a card can be let go: which ones it takes, and where each would go.
fn takes(
    e: El,
    takes: impl Fn(&State, i64) -> bool + 'static,
    to: impl Fn(&State, i64) -> Option<Over> + Copy + 'static,
) -> El {
    let which = |p: &DragPayload| p.downcast_ref::<Carried>().map(|c| c.0);
    e.accepts_payload(move |s: &State, p: &DragPayload| which(p).is_some_and(|id| takes(s, id)))
        .on_payload_hover(move |s: &mut State, h: &PayloadHover, _: &mut Tx| {
            let id = h.downcast_ref::<Carried>().map(|c| c.0);
            let over = id.and_then(|id| to(s, id));
            if !h.left() {
                s.board.over = over;
            } else if s.board.over == over {
                s.board.over = None;
            }
        })
        .on_payload_drop_as(move |s: &mut State, c: &Carried, _, tx: &mut Tx| {
            let over = to(s, c.0);
            board::let_go(s, tx.clock(), c.0, over);
        })
}

/// What a card does, in its lane or in a bundle.
fn wired(k: &Kit, e: El, c: &Card) -> El {
    let (id, kit, code, title) = (c.id, k.clone(), c.code.clone(), c.title.clone());
    e.on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| board::keyed(s, tx, id, ev))
        .on_drag_payload(move |_: &State| Some(DragPayload::new(Carried(id))))
        .drag_preview(move |_: &State| look::carried(&kit, code.clone(), title.clone()))
        .on_payload_drag_end(|s: &mut State, _, _: &mut Tx| s.board.over = None)
        // As in the list of conversations: with Cmd alone it opens in a new tab.
        .on_press_with(Mods::CMD, move |s: &mut State, tx: &mut Tx| {
            board::open_in_tab(s, tx, id);
        })
        .on_middle_press(move |s: &mut State, tx: &mut Tx| board::open_in_tab(s, tx, id))
        .on_press_with(Mods::CMD | Mods::SHIFT, move |s: &mut State| {
            board::pick(s, id);
        })
        .on_focus_change(move |s: &mut State, there, _: &mut Tx| {
            // It can come after the press on a line's ⋯, which gives the focus to the bundle around it.
            if there && s.surface.is_none() {
                s.board.at = Some(id);
            }
        })
        .on_secondary_press(move |s: &mut State, at, _: &mut Tx| {
            board::ask(s, id, Some((at.x, at.y)));
        })
        .on_press(move |s: &mut State| {
            s.board.at = Some(id);
            s.from_keys = false;
            s.surface = Some(Surface::Card(id));
        })
}
