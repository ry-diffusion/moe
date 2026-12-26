//! The board of a project: what is going on in plain words, and a lane for each state with its cards.

use std::borrow::Cow;

use moe_core::bundle::{MemberState, done_count, member_state};
use moe_core::consequences::Badge;
use moe_core::text::{clean_status_line, model_label};
use moe_kit::board::{self as look, Lane as LaneLook};
use moe_kit::button::{button, quiet, quiet_icon};
use moe_kit::containers::empty;
use moe_kit::controls::{Tone, tabs};
use moe_kit::feedback::skeleton;
use moe_kit::menu::Anchor;
use moe_kit::motion::still;
use moe_kit::{CARD_H, GLYPH_MD, ISSUE_H, LANE_W, LANES_H, SP_1, SP_2, SP_3, SP_4, SP_5, icons};
use moe_proto::lanes::{lane_older, summary};
use moe_proto::{Lane, PlanStatus, SessionInfo};
use rune::{
    DragPayload, El, GrowthSpec, KeyPlatform, Mods, PayloadHover, ScrollSpec, Tx, col, el, row,
    text,
};
use rune_kit::{Button, IconButton, Kit, TextInput};

use super::conversation::bar_of;
use super::{failure, waiting};
use crate::actions;
use crate::app::{State, Surface};
use crate::board::{self, LaneOf, Over, key as key_of};
use crate::cards::Card;
use crate::commands::menu_at;
use crate::load::{Load, LoadError};
use crate::machines;
use crate::model::{Patience, Read};
use crate::project;
use crate::tree::{running, unix_now};

pub(super) const MORE: &str = "card-more";

pub(super) fn board(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let project = s.model.board.clone().unwrap_or_default();
    let name = project::name(s, &project);
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let said = vec![
        words(name.clone(), k.c.text_muted).shrink(),
        words("/".into(), k.c.text_faint),
        words(s.i18n.t("board-title"), k.c.text_base),
    ];
    let bar = bar_of(s, k, layer, said, Vec::new());
    let trouble = s.sidebar_hidden.then(|| crate::connection::bar(s, k));
    let trouble = trouble.flatten().map(|t| t.pt(SP_2));
    menu(s, k, layer);
    let page = col()
        .key("board")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_5)
        .py(SP_4)
        .gap(SP_3)
        .scroll(ScrollSpec::default())
        .child(head(s, k, name))
        .children(body(s, k));
    col()
        .key("board-page")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(bar)
        .children(trouble)
        .child(page)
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

/// The sheets, each about one subject.
const SHEETS: [&str; 7] = [
    "board-queue",
    "board-team",
    "board-autopilot",
    "board-rules",
    "board-base",
    "board-watch",
    "board-decisions",
];

/// The cards in a list or in columns.
fn pages(s: &State, k: &Kit) -> El {
    let labels = [s.i18n.t("issues-list"), s.i18n.t("issues-columns")];
    let on = usize::from(s.board.columns);
    tabs(k, "board-pages", &labels, on, |s: &mut State, at, _| {
        s.board.columns = at == 1;
    })
}

fn search(s: &State, k: &Kit) -> El {
    let words = s.i18n.t("issues-search");
    let field = TextInput::new(&s.board.query)
        .label(words.clone())
        .placeholder(words)
        .width(Some(LANE_W))
        .on_edit(|s: &mut State| &mut s.board.query);
    field.build(k).key("issues-search")
}

fn head(s: &State, k: &Kit, name: String) -> El {
    let i = &s.i18n;
    let name = look::title(k, name);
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
    let details = i.t(if s.board.details {
        "plain-hide-details"
    } else {
        "plain-details"
    });
    let line = || row().w_full().flex_wrap().items_center();
    let sheets = SHEETS.iter().filter_map(|id| {
        let words = actions::find(id)?.name(i);
        worded(s, k, id, words)
    });
    let sheets = line().children(sheets);
    // What shows more of the title line is on it: with the sheets it did not fit and went alone to a line of its own.
    let details =
        worded(s, k, "board-details", details).map(|b| row().grow(1.0).justify_end().child(b));
    let name = line().gap(SP_2).child(name).child(pages(s, k));
    let name = name.child(search(s, k));
    col()
        .w_full()
        .gap(SP_1)
        .child(name.children(limits).children(details))
        .child(sheets)
}

/// What is under the head: the lanes, or why there are none yet.
fn body(s: &State, k: &Kit) -> Vec<El> {
    let cards = &s.model.cards;
    let failed = |error| {
        let words = "rune-failed-cards";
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
            (_, Patience::Slow) => waiting(s, k, "cards-waiting", "rune-wait-cards", Read::Cards),
            // It is there at once most of the time: a skeleton that flashes is worse than none.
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
    } else if s.board.columns {
        out.push(plain(s, k, &all));
    }
    out.push(orchestrator(s, k));
    out.push(if s.board.columns {
        lanes(s, k)
    } else {
        issues(s, k)
    });
    out
}

fn bones(k: &Kit) -> El {
    let one = || {
        let bars = (0..3).map(|_| skeleton(k, 3));
        col().grow(1.0).min_w(0.0).gap(SP_4).children(bars)
    };
    row()
        .key("board-skeleton")
        .busy(true)
        .w_full()
        .gap(SP_4)
        .children((0..3).map(|_| one()))
}

fn plain(s: &State, k: &Kit, all: &[Card]) -> El {
    let i = &s.i18n;
    let sum = summary(all);
    let line = |key: &str, titles: &[String], ink| {
        (!titles.is_empty()).then(|| {
            let said = [
                ("n", titles.len().into()),
                ("what", titles.join(" · ").into()),
            ];
            look::plain_line(k, i.ta(key, &said), ink)
        })
    };
    let idle = sum.doing.is_empty() && sum.ready.is_empty() && sum.need_you.is_empty();
    let small = |said: String| text(said).font(k.ty.text_small).color(k.c.text_muted);
    col()
        .key("board-plain")
        .w_full()
        .gap(SP_1)
        .children(line("plain-doing", &sum.doing, k.c.text_base))
        .children(line("plain-ready", &sum.ready, k.c.success.fg))
        .children(line("plain-need-you", &sum.need_you, k.c.warning.fg))
        .children(idle.then(|| look::plain_line(k, i.t("plain-idle"), k.c.text_muted)))
        .children((sum.done > 0).then(|| {
            let said = i.ta("plain-done", &[("n", sum.done.into())]);
            small(said)
        }))
}

/// Where work is asked for: a line for the orchestrator of the project, and its conversation.
fn orchestrator(s: &State, k: &Kit) -> El {
    let ask = actions::find("board-ask").map(|a| a.name(&s.i18n));
    let ask = ask.unwrap_or_default();
    let field = TextInput::new(&s.board.ask)
        .label(ask.clone())
        .placeholder(s.i18n.t("board-ask-hint"))
        .width(None)
        .on_edit(|s: &mut State| &mut s.board.ask)
        .on_submit(|s: &mut State, tx: &mut Tx| {
            if let Some(a) = actions::find("board-ask") {
                a.press(s, tx);
            }
        });
    let field = field.build(k).key(board::ASK).grow(1.0).min_w(0.0);
    let name = |id| actions::find(id).map(|a| a.name(&s.i18n));
    let open = name("board-orchestrator").unwrap_or_default();
    row()
        .key("board-orchestrator-line")
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(field)
        .children(worded(s, k, "board-ask", ask))
        .children(worded(s, k, "board-orchestrator", open))
}

fn tone(lane: Lane) -> Tone {
    match lane {
        Lane::Building | Lane::Validating => Tone::Accent,
        Lane::NeedsYou => Tone::Warning,
        Lane::Ready | Lane::Done => Tone::Success,
        Lane::Inbox | Lane::Paused => Tone::Neutral,
    }
}

pub(super) fn lane_name(s: &State, lane: Lane) -> String {
    s.i18n.t(&format!("lane-{}", lane.code()))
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
    let (lane, code) = (of.lane, of.lane.code());
    let folds = lane == Lane::Paused;
    let folded = folds && !s.board.paused_open;
    let some = of.count > 0;
    let quiet = matches!(lane, Lane::Inbox | Lane::Paused | Lane::Done);
    let l = LaneLook {
        name: lane_name(s, lane),
        count: of.count,
        tone: tone(lane),
        calls: some && lane == Lane::NeedsYou,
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
    takes(whole, move |s, id| to(s, id).is_some(), to)
}

/// Every card in one list, under the name of its state.
fn issues(s: &State, k: &Kit) -> El {
    let parts = s.model.lanes.iter().map(|of| issues_of(s, k, of));
    col().key("issues").w_full().gap(SP_2).children(parts)
}

fn issues_of(s: &State, k: &Kit, of: &LaneOf) -> El {
    let (lane, code) = (of.lane, of.lane.code());
    let ids = board::found(s, of);
    let looks = !s.board.query.text.trim().is_empty();
    let count = if looks { ids.len() } else { of.count };
    // What is looked for is shown wherever it is.
    let folded = board::is_folded(s, lane) && !looks;
    let some = count > 0;
    let l = LaneLook {
        name: lane_name(s, lane),
        count,
        tone: tone(lane),
        calls: some && lane == Lane::NeedsYou,
        lit: some && !matches!(lane, Lane::Inbox | Lane::Paused | Lane::Done),
        ended: lane == Lane::Done,
        folded: Some(folded),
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
    let head = head.on_press(move |s: &mut State| board::fold(s, lane));
    let older = lane_older(of.count) * usize::from(lane == Lane::Done && !looks);
    let body = (!folded && !ids.is_empty()).then(|| {
        let (kit, keys) = (k.clone(), ids.clone());
        let rows = ids.len() + usize::from(older > 0);
        col()
            .key(format!("issues-of-{code}"))
            .role("list")
            .label(lane_name(s, lane))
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
                    Some(c) => issue(s, &kit, lane, c),
                    None => {
                        let said = s.i18n.ta("lane-older", &[("n", older.into())]);
                        look::lane_more(&kit, said)
                    }
                },
            )
            .virtual_rows_version((drawn_with(s), s.board.query.text.clone()))
    });
    let to = move |s: &State, id| board::over_lane(s, id, lane);
    let whole = col().key(format!("lane-{code}")).w_full().child(head);
    takes(whole.children(body), move |s, id| to(s, id).is_some(), to)
}

fn issue(s: &State, k: &Kit, lane: Lane, c: &Card) -> El {
    let mut look = look_of(s, k, lane, c, true);
    let members = std::mem::take(&mut look.members);
    let id = c.id;
    let line = look::issue(k, &key_of(id), (tone(lane), lane == Lane::Done), look);
    let line = takes(
        wired(k, line, c),
        move |s, from| board::card_takes(s, from, id),
        move |s, from| board::over_card(s, from, id),
    );
    let members = (!members.is_empty()).then(|| look::issue_members(members));
    col().w_full().child(line).children(members)
}

fn list(s: &State, k: &Kit, of: &LaneOf) -> El {
    let code = of.lane.code();
    let area = col()
        .key(format!("lane-list-{code}"))
        .role("list")
        .label(lane_name(s, of.lane))
        .focus_group()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(SP_2)
        .scroll(ScrollSpec::default());
    let looks = !s.board.query.text.trim().is_empty();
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
        .virtual_rows_version((drawn_with(s), s.board.query.text.clone()));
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

/// What a card says of itself in its first line, after its code.
pub(super) fn chips(s: &State, k: &Kit, c: &Card) -> Vec<El> {
    let i = &s.i18n;
    let mut out = Vec::new();
    let mut say = |icon, said: String, tone| out.push(look::chip(k, icon, said, tone));
    let warning = Some(&icons::WARNING_CIRCLE);
    if let Some(n) = c.issue {
        say(None, format!("GitHub #{n}"), Tone::Neutral);
    }
    if c.urgent {
        say(None, i.t("card-urgent"), Tone::Danger);
    }
    if c.orchestrator {
        say(None, i.t("card-orchestrator"), Tone::Accent);
    }
    if let Some(who) = c.person.as_deref() {
        say(
            None,
            i.ta("card-person", &[("who", who.into())]),
            Tone::Accent,
        );
    }
    if let Some(n) = c.queue_place {
        say(
            None,
            i.ta("card-queue-place", &[("n", n.into())]),
            Tone::Accent,
        );
    }
    // It keeps its worker's place while it waits: said, or a full project looks stuck for no reason (card #1156).
    if c.lane == Lane::NeedsYou && c.in_wip() {
        say(None, i.t("card-holds-slot"), Tone::Warning);
    }
    if !c.blockers.is_empty() && c.lane != Lane::Done {
        let deps: Vec<_> = c.blockers.iter().map(|b| code_of(s, b.id)).collect();
        let deps = deps.join(", ");
        say(
            None,
            i.ta("card-waits-for", &[("deps", deps.into())]),
            Tone::Warning,
        );
    }
    if let Some(r) = &c.consequences {
        let badge = r.badge();
        let tone = match badge {
            Badge::Low => Tone::Success,
            Badge::Medium => Tone::Warning,
            Badge::High => Tone::Danger,
        };
        let level = i.t(&format!("consequences-{}", badge.code()));
        say(warning, level, tone);
    }
    if let Some(m) = c.model.as_deref().filter(|m| !m.is_empty()) {
        say(None, model_label(m), Tone::Neutral);
    }
    if c.attempts > 1 {
        let n = i.ta("card-attempt", &[("n", c.attempts.into())]);
        say(None, n, Tone::Neutral);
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

pub(super) fn worker(s: &State, c: &Card) -> Option<look::Worker> {
    let i = &s.i18n;
    let info = worker_of(s, c)?;
    let place = info.place.as_ref();
    let now = unix_now();
    let asleep = place.and_then(|p| p.asleep_until).filter(|at| *at > now);
    let at_work = running(info);
    let minutes = place
        .and_then(|p| p.turn_started)
        .map_or(0, |at| (now - at) / 60);
    let state = match asleep {
        Some(until) => {
            let at = moe_core::sleep::clock(until, None);
            i.ta("sleep-badge", &[("at", at.into())])
        }
        None if info.status == moe_proto::SessionStatus::Connecting => i.t("worker-starting"),
        None if at_work && minutes > 0 => i.ta("worker-working-for", &[("m", minutes.into())]),
        None if at_work => i.t("worker-working"),
        None => i.t("worker-idle"),
    };
    let state = match &c.persona {
        Some(p) => format!("{} · {state}", p.name),
        None => state,
    };
    let done = info.plan.iter().filter(|p| p.status == PlanStatus::Done);
    let (last, failed) = clean_status_line(info.last_message.as_deref().unwrap_or_default());
    Some(look::Worker {
        engine: info.agent.clone(),
        state,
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
    // A chip is one line that is cut: the limit is said where it can take two.
    let mut chips = chips(s, k, c);
    let mut note = Some(c.note.clone()).filter(|n| !n.is_empty());
    if let Some(held) = held(s, c) {
        if note.is_some() {
            chips.push(look::chip(k, None, held, Tone::Neutral));
        } else {
            note = Some(held);
        }
    }
    look::Card {
        code: c.code.clone(),
        title: c.title.clone(),
        note,
        chips,
        about: about(s, k, c),
        worker: worker(s, c),
        bundle,
        members: if c.bundle {
            members(s, k, c)
        } else {
            Vec::new()
        },
        urgent: c.urgent,
        picked: s.board.picked.contains(&c.id),
        drop: dropped(s).filter(|(id, _)| *id == c.id).map(|d| d.1),
        saving,
        said: format!("{} {}, {}", c.code, c.title, lane_name(s, lane)),
        acts: acts(s, k, c, in_line),
        more: more(s, k, c.id),
        ..look::Card::default()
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
fn more(s: &State, k: &Kit, id: i64) -> Option<El> {
    let name = s.i18n.t("rune-more-actions");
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

fn menu(s: &State, k: &Kit, layer: &mut Vec<El>) {
    if s.surface != Some(Surface::CardMenu) {
        return;
    }
    let Some(id) = s.board.at else { return };
    // Under a bundle it is a line, not a card.
    let pack = s.model.card_of(id).and_then(|c| c.pack_id);
    let part = match pack.and_then(|p| s.model.card_of(p)) {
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
    e.on_drag_payload(move |_: &State| Some(DragPayload::new(Carried(id))))
        .drag_preview(move |_: &State| look::carried(&kit, code.clone(), title.clone()))
        .on_payload_drag_end(|s: &mut State, _, _: &mut Tx| s.board.over = None)
        .on_press_with(Mods::CMD, move |s: &mut State| board::pick(s, id))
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
