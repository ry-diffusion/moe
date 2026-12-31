//! One conversation: its head, its words and the way back to its end.

use std::borrow::Cow;

use moe_kit::button::{button, quiet};
use moe_kit::chat_kit;
use moe_kit::containers::empty;
use moe_kit::feedback::loading;
use moe_kit::floating::{Glass, edge, floating, floats, on_glass, over_page, toolbar};
use moe_kit::motion::{self, still};
use moe_kit::nav::tight;
use moe_kit::{
    BAR_PROJECT_W, MESSAGE_H, NEAR_TOP, SP_1, SP_2, SP_3, SP_5, TALK_W, Width, above, bar_h, icons,
    width,
};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::talk::{Known, before_the_first, find_bar, is_group, row_of};
use super::{failure, waiting, waiting_over};
use crate::actions;
use crate::app::{State, Surface};
use crate::commands::{action_button, action_menu, menu_button};
use crate::load::{Load, LoadError};
use crate::model::{Conversation, Fetch, Patience, Read};
use crate::tree::{in_chats, project_name, project_of};

const LATEST: &str = "latest";
/// The box and what is around it, over the end of the conversation.
pub(super) const OVER: &str = "over-talk";

/// What floats over the conversation: its surface, and the heights the layout gave to [`OVER`] and to what is under the box.
#[derive(Clone, Copy)]
pub(super) struct Float {
    pub glass: Glass,
    pub high: f32,
    pub under: f32,
}

/// The window's bar over the conversation, as in `moe-ui` (`chrome.rs`): the project, the title and the menu beside it. It starts with what the
/// sidebar's part of the bar has when that is hidden.
fn bar(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let info = s.model.open.as_deref().and_then(|id| s.model.session(id));
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let of = s.model.grouped();
    let project = info.filter(|i| !in_chats(i)).map(|i| {
        let name = project_name(&project_of(i, of), of);
        [
            words(name, k.c.text_muted).max_w(BAR_PROJECT_W),
            words("/".into(), k.c.text_faint),
        ]
    });
    let title = info.map(|i| {
        // The Hub has one name, and it is not renamed.
        if i.place.as_ref().is_some_and(|p| p.hub.is_some()) {
            return words(s.i18n.t("hub-name"), k.c.text_base).key("title");
        }
        super::session::title_field(s, k).unwrap_or_else(|| {
            words(i.title.clone(), k.c.text_base)
                .key("title")
                .shrink()
                .on_double_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(a) = actions::find("session-rename") {
                        a.press(s, tx);
                    }
                })
        })
    });
    let said = project.into_iter().flatten().chain(title).collect();
    let said = (said, talk_menu(s, k, layer));
    let ends = ways(s, k, layer).into_iter();
    let wide = width(k) != Width::Compact && !tight(k);
    let wide = wide && !crate::hub::is_open(s);
    let folder = wide.then(|| super::session::folder(s, k, layer));
    let ends = ends.chain(folder.flatten()).collect();
    let some = width(k) != Width::Compact;
    let plugins = some.then(|| super::plugins::tools(s, k, layer));
    let bar = bar_with(s, k, layer, said, plugins.flatten(), ends);
    edge(chat_kit(k, &s.model.chat_style()).c.bg_base, bar)
}

/// The bar over a page of the app: what it says, and what is at its end.
pub(super) fn bar_of(s: &State, k: &Kit, layer: &mut Vec<El>, said: Vec<El>, ends: Vec<El>) -> El {
    edge(
        k.c.bg_base,
        bar_with(s, &over_page(k), layer, (said, None), None, ends),
    )
}

/// A page of the app. It is as the conversation is: what it shows passes under a bar that is only the pieces that float over it. What scrolls in
/// `inside` starts with [`BAR_H`] of room for it.
pub(super) fn framed(s: &State, k: &Kit, key: &str, bar: El, inside: El) -> El {
    // With no sidebar to say it, the trouble with the connection is said here.
    let trouble = super::alone(s, k).then(|| crate::connection::trouble(s, k));
    let trouble = trouble.flatten().map(|t| t.pt(SP_2));
    let head = col()
        .key("head")
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .child(bar)
        .children(trouble);
    col()
        .key(key.to_string())
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .child(inside)
        .child(head)
}

/// The bar of Material Expressive: the name of what is on screen, what the app has to say and what is done here, each on a toolbar of its own. It has
/// no ground, and what is under it passes between them.
fn bar_with(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    // What is on screen, and the menu of what is done to it.
    (mut said, menu): (Vec<El>, Option<El>),
    plugins: Option<El>,
    mut ends: Vec<El>,
) -> El {
    let narrow = width(k) != Width::Expanded;
    let up = narrow.then(|| super::phone::lead(s, k)).flatten();
    // A phone says where it is, not the way there: that is the arrow.
    let way = if said.len() > 2 && width(k) == Width::Compact {
        2
    } else {
        0
    };
    said.drain(..way);
    let some = !said.is_empty();
    // A button has its own room around its icon: with the one of the words too, the end of the piece looks empty.
    let end = if menu.is_some() { SP_1 } else { SP_3 };
    let name = row().min_w(0.0).pl(SP_3).pr(end).gap(SP_2).items_center();
    let name = name.shrink().children(said);
    let name = some.then(|| {
        let named = s.i18n.t("bar-name");
        let all = std::iter::once(name).chain(menu).collect();
        toolbar(k, "bar-name", named, all).min_w(0.0).shrink()
    });
    let up = up.map(|b| toolbar(k, "bar-up", s.i18n.t("nav-up"), vec![b]));
    let said = row().grow(1.0).min_w(0.0).pl(SP_2).children(name);
    // What the app has to say floats like the rest, or the words that pass under it would be read with its own.
    let float = |chip: Option<El>, key| {
        chip.map(|chip| toolbar(k, key, s.i18n.t("bar-notices"), vec![chip]))
    };
    let name = s.i18n.t("bar-tools");
    let aside = (width(k) != Width::Compact).then(|| super::team::turn(s, k));
    ends.extend(aside.flatten());
    let tools = (!ends.is_empty()).then(|| toolbar(k, "bar-tools", name, ends));
    row()
        .key("bar")
        .w_full()
        .h(bar_h(k))
        .pt(above(k))
        .gap(SP_2)
        .pr(SP_2)
        .items_center()
        .window_drag()
        .children((super::alone(s, k) && !narrow).then(|| super::sidebar::controls(s, k, layer)))
        .children(up.map(|b| row().pl(SP_2).child(b)))
        .child(said)
        .children(float(super::progress::chip(s, k, layer), "bar-progress"))
        .children(float(super::slow_io::chip(s, k, layer), "bar-slow-io"))
        .children(plugins)
        .children(tools)
}

/// The search, the plan and how much is drawn open.
fn ways(s: &State, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    // The box of the new name needs their place in a small window.
    if s.model.open.is_none() || s.renaming.is_some() {
        return Vec::new();
    }
    let find = action_button(s, k, "conversation-find", &icons::MAGNIFYING_GLASS);
    // The Hub has no plan, no detail, no panes and no folder of its own: only its search and who is in it.
    if crate::hub::is_open(s) {
        return find.into_iter().chain(members(s, k)).collect();
    }
    // The rest is in the menu of the title and in the search.
    if width(k) == Width::Compact {
        return find.into_iter().collect();
    }
    let plan = actions::find("conversation-plan").and_then(|a| {
        let button = action_button(s, k, a.id, &icons::LIST_CHECKS)?;
        Some(match a.blocked(s) {
            Some(why) => button.help(why),
            None => button,
        })
    });
    let look =
        Button::new(s.i18n.t("detail-menu")).on_press(|s: &mut State| s.toggle(Surface::Detail));
    let look = quiet(k, "detail", look);
    let detail = action_menu(s, k, layer, Surface::Detail, "detail", look);
    let tight = tight(k);
    let panels = menu_button(
        s,
        k,
        layer,
        Surface::Panels,
        "panels",
        "panels-open",
        &icons::COLUMNS,
    );
    let members = members(s, k);
    // Both are in the menu of the title too.
    let plan = plan.filter(|_| !tight);
    let detail = (!tight).then_some(detail);
    let all = find.into_iter().chain(plan).chain(members);
    all.chain(detail).chain(panels).collect()
}

/// The way to the column of who is in a group chat, with how many they are.
fn members(s: &State, k: &Kit) -> Option<El> {
    s.model.members().and_then(|m| {
        let n = m.shown().map_or(0, |g| g.members.len() as u64);
        let words = match n {
            0 => s.i18n.t("act-group-members"),
            n => s.i18n.ta("group-members", &[("n", n.into())]),
        };
        super::board::worded(s, k, "group-members", words)
    })
}

pub(super) fn conversation(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    float: Float,
    window: (f32, f32),
) -> El {
    // With no sidebar to say it, the trouble with the connection is said here.
    let trouble = super::alone(s, k).then(|| crate::connection::trouble(s, k));
    let trouble = trouble.flatten().map(|t| t.pt(SP_2));
    if let Some(pane) = crate::panel::page(s)
        && let Some((key, _)) = s.model.conversation()
    {
        let wide = crate::panel::area(s, window).0 - super::group::column_w(s, window);
        return page(s, k, layer, key, (pane, wide));
    }
    // The bar has no ground: the words pass between its pieces, each of which floats over them.
    let glass = floats(k, float.glass);
    let head = col()
        .pin(Some(0.0), Some(0.0), Some(0.0), None)
        .child(bar(s, &on_glass(&glass), layer))
        .children(trouble);
    let area = col()
        .key("conversation")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h_full()
        .min_h(0.0);
    let Some((key, fetch)) = s.model.conversation() else {
        let none = nothing(k, "conversation-none", s.i18n.t("rune-pick"));
        return area.child(none).child(head);
    };
    // The box is there however the words come: what was being written must be in sight.
    let words = col().w_full().grow(1.0).shrink().min_h(0.0);
    // The style of the chat changes the conversation and its box; the bar and the panes keep the app's kit.
    let chat = chat_kit(k, &s.model.chat_style());
    let words = words_of(s, &chat, float.high, key, fetch, words).children(find_bar(s, k));
    let talk = col()
        .key("talk-column")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(words)
        // Under the bar a group's words fade out instead of ending on a hard line.
        .children(s.model.session(key).is_some_and(is_group).then(|| {
            let strip = el().pin(Some(0.0), Some(bar_h(k)), Some(0.0), None).h(SP_5);
            edge(chat.c.bg_base, strip)
        }))
        .child(over_talk(
            s,
            &floats(&chat, float.glass),
            layer,
            key,
            float.under,
        ));
    let talk = match chat.c.bg_base == k.c.bg_base {
        true => talk,
        false => talk.fill(chat.c.bg_base),
    };
    // The members of a group chat keep their column, and the panes share what is left.
    let (w, h) = crate::panel::area(s, window);
    let room = (w - super::group::column_w(s, window), h);
    let beside = super::panel::beside(s, k, layer, key, room, talk);
    area.child(row().w_full().grow(1.0).shrink().min_h(0.0).child(beside))
        .child(head)
        .children(super::panel::floating(s, k, layer, key, room))
}

/// The open conversation beside a page of the app, under its name. The bar is the one of that page.
pub(super) fn aside(s: &State, k: &Kit, layer: &mut Vec<El>, float: Float) -> El {
    let area = col().key("talk-aside").h_full().min_h(0.0).min_w(0.0);
    let area = area.pt(bar_h(k));
    let Some((key, fetch)) = s.model.conversation() else {
        return area.child(nothing(k, "conversation-none", s.i18n.t("code-talk-none")));
    };
    let name = s.model.session(key).map(|i| i.title.clone());
    let name = name.map(|n| text(n).font(k.ty.ui).color(k.c.text_base).truncate());
    let chat = chat_kit(k, &s.model.chat_style());
    let words = col().w_full().grow(1.0).shrink().min_h(0.0);
    let words = words_of(s, &chat, float.high, key, fetch, words);
    let over = over_talk(s, &floats(&chat, float.glass), layer, key, float.under);
    let talk = col().key("talk-column").w_full().grow(1.0).min_h(0.0);
    let name = row().w_full().px(SP_3).pb(SP_1).children(name);
    area.child(name).child(talk.child(words).child(over))
}

/// A page of the project in the place of the conversation: the project, the page and its closing in the bar.
fn page(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    key: &str,
    (pane, wide): (moe_core::tiles::Pane, f32),
) -> El {
    let info = s.model.session(key);
    let of = s.model.grouped();
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let project = info.map(|i| project_name(&project_of(i, of), of));
    let name = crate::panel::about_pane(pane).map(|(a, _)| a.name(&s.i18n));
    let project = project.into_iter().flat_map(|name| {
        [
            words(name, k.c.text_muted).max_w(BAR_PROJECT_W),
            words("/".into(), k.c.text_faint),
        ]
    });
    let said = project.chain(name.map(|n| words(n, k.c.text_base)));
    let said = said.collect();
    let close = super::panel::page_close(s, k, pane);
    let bar = bar_of(s, k, layer, said, vec![close]);
    let inside = super::panel::page(s, k, layer, key, (pane, wide));
    framed(s, k, "project-page", bar, inside)
}

/// The box with what is around it, and over that the way back to the end, which takes no place.
fn over_talk(s: &State, k: &Kit, layer: &mut Vec<El>, key: &str, under: f32) -> El {
    let over = col().key(OVER).w_full();
    col()
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
        .wheel_scrolls(talk_key(key))
        .children(to_latest(s, k))
        .child(over.children(super::composer::composer(s, k, layer, key, under)))
}

/// The words of the conversation, or what there is in their place. They pass under what floats, and `end` is the room it takes at their end.
fn words_of(s: &State, k: &Kit, end: f32, key: &str, fetch: &Fetch<Conversation>, area: El) -> El {
    let read = Read::Conversation(key.to_string());
    // Over the words, or where they will be.
    let column = |said: El| {
        let said = said.max_w(TALK_W);
        row().w_full().pt(bar_h(k)).justify_center().child(said)
    };
    let waits = ("conversation-waiting", "rune-wait-conversation");
    let talk = |area: El| area.child(transcript(s, k, key, end));
    let above = |area: El| area.pb(end);
    match (&fetch.load, fetch.patience) {
        // Under 120 ms the area stays empty: a loader that flashes is worse than none.
        (Load::Idle, _) | (Load::Loading { .. }, Patience::Quiet) => area,
        (Load::Loading { .. }, Patience::Waiting) => above(area).child(loading_talk(k)),
        (Load::Loading { .. }, Patience::Slow) => {
            above(area).child(waiting(s, k, waits.0, waits.1, read))
        }
        (Load::Ready(_), _) | (Load::Refreshing { .. }, Patience::Quiet | Patience::Waiting) => {
            talk(area)
        }
        (Load::Refreshing { .. }, Patience::Slow) => {
            talk(area.child(column(waiting_over(s, k, waits.0, waits.1, read))))
        }
        // The connection says so itself, once; this waits for it without a word.
        (
            Load::Failed {
                error: LoadError::Offline,
                shown,
            },
            _,
        ) => {
            if shown.is_some() {
                talk(area)
            } else {
                above(area).child(loading_talk(&still(k)))
            }
        }
        (Load::Failed { error, shown }, _) => {
            let area = area.child(column(failure(
                s,
                k,
                "conversation-failed",
                "rune-failed-conversation",
                error,
                read.clone(),
            )));
            if shown.is_some() {
                talk(area)
            } else {
                above(area)
            }
        }
    }
}

pub(crate) fn talk_key(key: &str) -> String {
    format!("talk-{key}")
}

/// The list of the rows of a conversation, to ask which one is at the top.
pub(crate) fn rows_key(key: &str) -> String {
    format!("rows-{key}")
}

fn transcript(s: &State, k: &Kit, key: &str, end: f32) -> El {
    let Some(c) = s.model.conversation().and_then(|(_, f)| f.load.shown()) else {
        return el();
    };
    let (kit, known) = (k.clone(), Known::new(s, key));
    if c.items.is_empty() {
        let hub = s
            .model
            .session(key)
            .is_some_and(|i| i.place.as_ref().is_some_and(|p| p.hub.is_some()));
        let words = if hub { "hub-empty" } else { "rune-empty" };
        let empty = || nothing(k, "conversation-empty", s.i18n.t(words));
        // An agent that starts says so in its place.
        let empty = (!s.model.starts()).then(empty);
        let waits = before_the_first(s, k, &known);
        let waits = waits.map(|e| row().w_full().justify_center().child(e.max_w(TALK_W)));
        let area = col().w_full().grow(1.0).min_h(0.0).pt(bar_h(k)).pb(end);
        return area.children(empty).children(waits);
    }
    let rows = col().w_full();
    let rows = if s.model.session(key).is_some_and(is_group) {
        rows
    } else {
        rows.max_w(TALK_W)
    };
    let here = s.model.listed().iter();
    let helpers = here.filter(|h| crate::tree::helper(h) && h.parent.as_deref() == Some(key));
    let helpers = helpers.count();
    let rows = rows
        .key(rows_key(key))
        .growth(GrowthSpec::default())
        .virtual_rows(
            c.rows().len(),
            MESSAGE_H,
            |s: &State, n| {
                let c = s.model.conversation().and_then(|(_, f)| f.load.shown());
                let row = c.and_then(|c| c.rows().get(n));
                Cow::Owned(row.map_or_else(String::new, |(from, _)| format!("item-{from}")))
            },
            move |s: &State, n| row_of(s, &kit, &known, n),
        )
        // The keys are the Host's indices and new rows only go at the end; the revision moves when anything else happened to them.
        // An agent that a step started comes after the step, and is a line under it.
        .virtual_rows_version((key, c.rev(), s.model.chat_style(), helpers))
        .virtual_rows_append_only()
        // What a row needs (its pictures) is asked for by the tick after this, so a frame is only wanted when there is something to ask.
        .on_visible_rows(|s: &mut State, seen| {
            s.model.seen = seen;
            s.model.wants()
        });
    // Keyed by session: another conversation is another viewport, and opens at its end.
    let area = col()
        .key(talk_key(key))
        .role("log")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        // What is looked for stops clear of what floats.
        .scroll_margin(end)
        .on_scroll_offset_state({
            let key = key.to_string();
            move |s: &mut State, pos, tx: &mut Tx| {
                // Nothing else that is drawn changes with it. The movement is asked for: a change that no press made lands at once, and
                // `on_at_bottom` has no way to ask.
                if ends(s, crate::reading::at_end(&pos)) {
                    tx.animated();
                } else {
                    tx.live_only();
                }
                crate::reading::scrolled(s, &key, pos, tx);
            }
        })
        .on_near_top_if(NEAR_TOP, |s: &mut State, near| {
            s.model.near_top = near;
            s.model.wants()
        })
        .children(older(s, k, key, c.has_older()))
        .child(rows)
        .pb(end);
    // A group's names are at the left, where the pieces of the bar float: its words end under the bar instead of passing behind them.
    if s.model.session(key).is_some_and(is_group) {
        area.mt(bar_h(k))
    } else {
        area.pt(bar_h(k))
    }
}

/// Over the first row that is here: the ones before it are on their way, or did not come.
fn older(s: &State, k: &Kit, key: &str, there_are: bool) -> Option<El> {
    if !there_are {
        return None;
    }
    let load = s.model.older.get(key);
    let failed = load
        .and_then(Load::error)
        .filter(|e| **e != LoadError::Offline);
    let Some(error) = failed else {
        return Some(
            moe_kit::feedback::loading_line(k, s.i18n.t("rune-older")).key("conversation-older"),
        );
    };
    let base = s.model.conversation()?.1.load.shown()?.base;
    let read = Read::Older(key.to_string(), base);
    let said = failure(s, k, "older-failed", "rune-older-failed", error, read);
    Some(row().w_full().justify_center().child(said.max_w(TALK_W)))
}

/// Whether the end of the conversation is in sight, when that is news.
fn ends(s: &mut State, at: bool) -> bool {
    s.model.at_end = at;
    std::mem::replace(&mut s.at_end, at) != at
}

/// The way back to the end, only while the end is out of sight. The surface it is on has the only outline.
fn to_latest(s: &State, k: &Kit) -> Option<El> {
    let a = actions::find("conversation-latest").filter(|a| a.blocked(s).is_none())?;
    let b = Button::new(a.name(&s.i18n))
        .icon(&icons::ARROW_DOWN)
        .variant(ButtonVariant::Ghost)
        .on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx));
    let go = floating(k, button(k, LATEST, b)).key("floating");
    let line = row().key("to-latest").w_full().justify_center().child(go);
    Some(motion::rises(k, line))
}

/// What is done to the conversation is asked for in its own head.
fn talk_menu(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    menu_button(
        s,
        k,
        layer,
        Surface::Talk,
        "talk-more",
        "session-menu",
        &icons::DOTS_THREE,
    )
}

/// The conversation's area with nothing in it: why, in the middle.
fn nothing(k: &Kit, key: &str, words: String) -> El {
    col()
        .w_full()
        .grow(1.0)
        .justify_center()
        .child(empty(k, key, &icons::CHAT_CIRCLE, words, None))
}

fn loading_talk(k: &Kit) -> El {
    col()
        .key("conversation-loading")
        .busy(true)
        .w_full()
        .max_w(TALK_W)
        .self_center()
        .grow(1.0)
        .child(loading(k))
}
