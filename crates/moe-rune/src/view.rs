//! The screen: the sessions on the left, one conversation on the right. It only puts the kit's parts together and reads the [`Model`].

use std::borrow::Cow;

use moe_core::code;
use moe_kit::button::button;
use moe_kit::containers::{ListRow, empty, failure as failed, header, list_row};
use moe_kit::dialog::dialog;
use moe_kit::feedback::skeleton;
use moe_kit::floating::{Glass, floating};
use moe_kit::menu::{Choice, pick_one};
use moe_kit::motion::Moves;
use moe_kit::{
    BUBBLE_W, FLOAT_STRIP, LINE, MESSAGE_H, RAD_LG, ROW_TWO, SIDEBAR_W, SP_2, SP_4, TALK_W,
    code_pill, icons,
};
use moe_proto::{Item, SessionInfo, SessionStatus};
use rune::{Cx, El, GrowthSpec, Link, PillStyle, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, Kit, Markdown, root};

use crate::app::State;
use crate::cards::{self, Card, Cards};
use crate::load::{Load, LoadError};
use crate::model::{Event, Filter, Patience, Read};

const RELOAD: &str = "reload";
const FILTER: &str = "filter";
const LATEST: &str = "latest";

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    if s.reduce_motion {
        cx.reduced_motion(true);
    }
    let moves = Moves {
        feel: s.feel,
        reduced: s.reduce_motion || cx.is_reduced_motion(),
    };
    let k = moe_kit::kit(cx.system_dark(), moves);
    let glass = Glass::pick(
        cx.system_reduced_transparency(),
        s.lens,
        cfg!(target_os = "macos"),
    );
    let mut layer = Vec::new();
    let base = row()
        .key("window")
        .w_full()
        .h_full()
        .fill(k.c.bg_base)
        .child(sidebar(s, &k, &mut layer))
        .child(conversation(s, &k, glass));
    card_dialog(s, &k, &mut layer, cx.window_size());
    root(base, layer)
}

/// The card whose code was clicked: its title, its code, its state and its project.
fn card_dialog(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let card = s
        .card_open
        .and_then(|id| s.model.cards.shown()?.get(&id).cloned());
    let title = card.as_ref().map_or("", |c| c.title.as_str());
    dialog(k, layer, window, "card", title, card.is_some(), |d| {
        let about = card.as_ref().map(|c| {
            let lane = s.i18n.t(&format!("lane-{}", c.lane.code()));
            format!("{} · {lane} · {}", c.code, folder(&c.project))
        });
        let shut = |s: &mut State| s.card_open = None;
        let close = Button::new(s.i18n.t("rune-close")).on_press(shut);
        d.description(about.unwrap_or_default())
            .footer(button(k, "card-close", close))
            .on_close(shut)
    });
}

fn folder(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}

fn again(s: &State, k: &Kit, key: &'static str, read: Read) -> El {
    button(
        k,
        key,
        Button::new(s.i18n.t("u-retry")).on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Again(read.clone()));
        }),
    )
}

fn sidebar(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let t = |id: &str| s.i18n.t(id);
    let label = |f: Filter| {
        t(match f {
            Filter::All => "rune-filter-all",
            Filter::Running => "rune-filter-running",
            Filter::Idle => "rune-filter-idle",
        })
    };
    let choices = Filter::ALL.map(|f| Choice {
        key: match f {
            Filter::All => "filter-all",
            Filter::Running => "filter-running",
            Filter::Idle => "filter-idle",
        },
        label: label(f),
        on: s.model.filter == f,
    });
    let trigger = button(
        k,
        FILTER,
        Button::new(label(s.model.filter)).on_press(|s: &mut State| s.filter_open = !s.filter_open),
    );
    let filter = pick_one(
        k,
        layer,
        "filter-menu",
        trigger,
        s.filter_open,
        choices.into(),
        |s: &mut State, i| {
            s.model.filter = Filter::ALL[i];
            s.filter_open = false;
        },
        |s: &mut State| s.filter_open = false,
    );
    let reload = button(
        k,
        RELOAD,
        Button::new(t("set-rules-reload")).on_press(|s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Again(Read::Sessions));
        }),
    );
    let head = col()
        .w_full()
        .px(SP_4)
        // The same as over the conversation, so the two titles are on one line.
        .py(SP_2)
        .gap(SP_2)
        .child(header(k, &t("rune-sessions"), []))
        .child(row().w_full().gap(SP_2).child(filter).child(reload));
    let sessions = &s.model.sessions;
    let slow = sessions.patience == Patience::Slow;
    let body = match &sessions.load {
        Load::Idle => skeleton_list(k),
        Load::Loading { .. } if slow => waiting(
            s,
            k,
            "sessions-waiting",
            "rune-wait-sessions",
            Read::Sessions,
        ),
        Load::Loading { .. } => skeleton_list(k),
        Load::Ready(_) => session_list(s, k),
        Load::Refreshing { .. } if slow => col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(waiting(
                s,
                k,
                "sessions-waiting",
                "rune-wait-sessions",
                Read::Sessions,
            ))
            .child(session_list(s, k)),
        Load::Refreshing { .. } => session_list(s, k),
        Load::Failed { error, shown } => {
            let error = failure(
                s,
                k,
                "sessions-failed",
                "rune-failed-sessions",
                error,
                Read::Sessions,
            );
            let body = col().w_full().grow(1.0).min_h(0.0).child(error);
            if shown.is_some() {
                body.child(session_list(s, k))
            } else {
                body
            }
        }
    };
    col()
        .key("sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .fill(k.c.bg_deep)
        .child(head)
        .children(crate::connection::bar(s, k))
        .child(body)
}

fn session_list(s: &State, k: &Kit) -> El {
    let visible = s.model.visible();
    if visible.is_empty() {
        let id = if s.model.filter == Filter::All {
            "set-connect-sessions-none"
        } else {
            "rune-filter-none"
        };
        return empty(k, "sessions-empty", &icons::CHAT_CIRCLE, s.i18n.t(id), None);
    }
    let (kit, rows) = (k.clone(), visible.clone());
    let list = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        visible.len(),
        ROW_TWO,
        move |s: &State, i| match listed(s, visible[i]) {
            Some(info) => Cow::Owned(format!("session-{}", info.session_id)),
            None => Cow::Owned(format!("gone-{i}")),
        },
        move |s: &State, i| listed(s, rows[i]).map_or_else(el, |info| session_row(s, &kit, info)),
    );
    col()
        .key("sessions")
        .role("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_2)
        .scroll(ScrollSpec::default())
        .child(list)
}

fn listed(s: &State, i: usize) -> Option<&SessionInfo> {
    s.model.sessions.load.shown()?.get(i)
}

fn session_row(s: &State, k: &Kit, info: &SessionInfo) -> El {
    let open = s.model.open.as_deref() == Some(info.session_id.as_str());
    let key = info.session_id.clone();
    let dot = if info.status == SessionStatus::Running {
        k.c.text_accent
    } else {
        k.c.icon_muted
    };
    let look = ListRow {
        title: info.title.clone(),
        detail: Some(folder(&info.cwd).to_string()),
        dot: Some(dot),
        selected: open,
        ..ListRow::default()
    };
    list_row(k, "sessions", &format!("session-{key}"), look).on_press(
        move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Open(key.clone()));
        },
    )
}

fn conversation(s: &State, k: &Kit, glass: Glass) -> El {
    let area = col()
        .key("conversation")
        .grow(1.0)
        .shrink()
        .h_full()
        .min_h(0.0);
    let Some((key, fetch)) = s.model.conversation() else {
        return area.child(nothing(k, "conversation-none", s.i18n.t("rune-pick")));
    };
    let read = Read::Conversation(key.to_string());
    let title = s
        .model
        .sessions
        .load
        .shown()
        .and_then(|l| l.iter().find(|i| i.session_id == key))
        .map(|i| i.title.clone())
        .unwrap_or_default();
    let area = area
        .child(
            col()
                .w_full()
                .px(SP_4)
                .py(SP_2)
                .child(header(k, &title, [])),
        )
        .child(el().w_full().h(LINE).fill(k.c.border_base));
    // Over the words, or where they will be.
    let column = |said: El| row().w_full().justify_center().child(said.max_w(TALK_W));
    let wait = |area: El| {
        area.child(column(waiting(
            s,
            k,
            "conversation-waiting",
            "rune-wait-conversation",
            read.clone(),
        )))
    };
    let talk = |area: El| {
        area.child(transcript(s, k, key))
            .child(to_latest(s, k, glass, key))
    };
    match (&fetch.load, fetch.patience) {
        // Under 120 ms the area stays empty: a skeleton that flashes is worse than none.
        (Load::Idle, _) | (Load::Loading { .. }, Patience::Quiet) => area,
        (Load::Loading { .. }, Patience::Waiting) => area.child(skeleton_talk(k)),
        (Load::Loading { .. }, Patience::Slow) => wait(area),
        (Load::Ready(_), _) | (Load::Refreshing { .. }, Patience::Quiet | Patience::Waiting) => {
            talk(area)
        }
        (Load::Refreshing { .. }, Patience::Slow) => talk(wait(area)),
        (Load::Failed { error, shown }, _) => {
            let area = area.child(column(failure(
                s,
                k,
                "conversation-failed",
                "rune-failed-conversation",
                error,
                read.clone(),
            )));
            if shown.is_some() { talk(area) } else { area }
        }
    }
}

fn talk_key(key: &str) -> String {
    format!("talk-{key}")
}

fn transcript(s: &State, k: &Kit, key: &str) -> El {
    let Some(c) = s.model.conversation().and_then(|(_, f)| f.load.shown()) else {
        return el();
    };
    if c.items.is_empty() {
        return nothing(k, "conversation-empty", s.i18n.t("rune-empty"));
    }
    let (base, kit) = (c.base, k.clone());
    let known = Known::new(s, key);
    let rows = col()
        .w_full()
        .max_w(TALK_W)
        .growth(GrowthSpec::default())
        .virtual_rows(
            c.items.len(),
            MESSAGE_H,
            move |_: &State, i| Cow::Owned(format!("item-{}", base + i)),
            move |s: &State, i| {
                s.model
                    .conversation()
                    .and_then(|(_, f)| f.load.shown()?.items.get(i))
                    .map_or_else(el, |item| message(&kit, &known, item))
            },
        )
        // The keys are the Host's indices, so new items only ever go at the end; without this every commit asks for all the keys again.
        .virtual_rows_version((key, base))
        .virtual_rows_append_only();
    let older = (base > 0).then(|| {
        note(
            k,
            "conversation-older",
            s.i18n.ta("rune-older", &[("n", base.into())]),
        )
    });
    // Keyed by session: another conversation is another viewport, and opens at its end.
    col()
        .key(talk_key(key))
        .role("log")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec::stick_bottom())
        .on_at_bottom(|s: &mut State, at| s.at_end = at)
        .children(older)
        .child(rows)
}

/// The cards the words of a conversation may name.
struct Known {
    cards: Cards,
    project: Option<String>,
    rev: u64,
}

impl Known {
    fn new(s: &State, key: &str) -> Self {
        let cards = s.model.cards.shown().cloned().unwrap_or_default();
        let sessions = s.model.sessions.load.shown();
        let info = sessions.and_then(|l| l.iter().find(|i| i.session_id == key));
        Self {
            project: info.and_then(|i| cards::project_of(&cards, i)),
            cards,
            rev: s.model.cards_rev,
        }
    }
}

fn card_pill(k: &Kit, card: &Card) -> PillStyle {
    code_pill(
        k.dark,
        code::colour_of(&card.project, moe_kit::PROJECT_INKS),
    )
}

fn follow(s: &mut State, target: &str, tx: &mut Tx) {
    if let Some(id) = cards::id_of(target) {
        s.card_open = Some(id);
    } else if let Err(error) = tx.open_url(target) {
        tracing::warn!(%error, "a link did not open");
    }
}

/// An agent's words. A card's code is a link drawn as a chip; Rune leaves code and written links alone.
fn markdown(k: &Kit, known: &Known, said: &str) -> El {
    let (cards, project) = (known.cards.clone(), known.project.clone());
    let (named, painted, kit) = (known.cards.clone(), known.cards.clone(), k.clone());
    Markdown::new(said)
        .text_links((known.rev, project.clone()), move |run: &str| {
            cards::text_links(&cards, project.as_deref(), run)
        })
        .link_pill(move |url| {
            let card = painted.get(&cards::id_of(url)?)?;
            Some((card_pill(&kit, card), None))
        })
        .link_pill_key((known.rev, k.dark))
        .link_help(move |url| Some(named.get(&cards::id_of(url)?)?.title.clone()))
        .link_help_key(known.rev)
        .on_link_tx(follow)
        .build(k)
        .w_full()
}

/// A person's words, as they were typed, with the same chips.
fn typed(k: &Kit, known: &Known, said: &str) -> El {
    let named = cards::links(&known.cards, known.project.as_deref(), said);
    let words = text(said.to_string());
    let words = named.into_iter().fold(words, |words, (at, id)| {
        let card = &known.cards[&id];
        let link = Link::new(at.clone(), cards::target(id)).help(card.title.clone());
        words.pill(at, card_pill(k, card)).link(link)
    });
    words.on_link(follow)
}

/// One item of the transcript. Stage 3 draws tools, diffs, images and forms; here they are one line each.
fn message(k: &Kit, known: &Known, item: &Item) -> El {
    let line = |s: &str, color| {
        text(s.to_string())
            .font(k.ty.small)
            .color(color)
            .w_full()
            .truncate()
    };
    let quiet = |s: &str| line(s, k.c.text_muted);
    let markdown = |s: &str| markdown(k, known, s);
    let body = match item {
        Item::User {
            text: said,
            system: None,
            ..
        } => {
            let bubble = typed(k, known, said)
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .max_w(BUBBLE_W)
                .px(SP_4)
                .py(SP_2)
                .radius(RAD_LG)
                .fill(k.c.layer_02);
            row().w_full().justify_end().child(bubble)
        }
        Item::User {
            text,
            system: Some(_),
            ..
        }
        | Item::Thought { text, .. } => quiet(text),
        Item::Agent { text, .. } => markdown(text),
        Item::BotReply { name, text, .. } => {
            col().w_full().child(quiet(name)).child(markdown(text))
        }
        Item::Tool(tool) => quiet(&tool.title),
        Item::Chapter { title } => text(title.clone())
            .font(k.ty.ui_medium)
            .color(k.c.text_base),
        Item::Error { text } => line(text, k.c.danger.fg),
        Item::Files { caption, .. } => quiet(caption),
        Item::Migrated { from, to } => quiet(&format!("{from} → {to}")),
        Item::Plan(_)
        | Item::Permission(_)
        | Item::Orchestrator { .. }
        | Item::Artifact { .. }
        | Item::Compact { .. }
        | Item::TurnEnd { .. }
        | Item::Unknown => return el(),
    };
    col().w_full().px(SP_4).py(SP_2).child(body)
}

/// The way back to the end, only while the end is out of sight. Its strip is always there, so it neither covers a word nor moves one.
fn to_latest(s: &State, k: &Kit, glass: Glass, key: &str) -> El {
    let target = talk_key(key);
    let go = (!s.at_end).then(|| {
        let b = Button::new(s.i18n.t("chat-latest"))
            .icon(&icons::ARROW_DOWN)
            .on_press(move |_: &mut State, tx: &mut Tx| tx.scroll_to_bottom(target.clone()));
        floating(k, glass, button(k, LATEST, b)).key("floating")
    });
    row()
        .w_full()
        .h(FLOAT_STRIP)
        .justify_center()
        .items_center()
        .children(go)
}

/// The conversation's area with nothing in it: why, in the middle.
fn nothing(k: &Kit, key: &str, words: String) -> El {
    col()
        .w_full()
        .grow(1.0)
        .justify_center()
        .child(empty(k, key, &icons::CHAT_CIRCLE, words, None))
}

fn note(k: &Kit, key: &'static str, words: String) -> El {
    row().key(key).w_full().padding(SP_4).child(
        text(words)
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap()
            .w_full(),
    )
}

fn waiting(s: &State, k: &Kit, key: &'static str, words: &str, read: Read) -> El {
    let said = text(s.i18n.t(words))
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .wrap()
        .w_full();
    col()
        .key(key)
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .child(said)
        .child(row().child(again(s, k, retry_key(&read), read)))
}

fn failure(
    s: &State,
    k: &Kit,
    key: &'static str,
    words: &str,
    error: &LoadError,
    read: Read,
) -> El {
    failed(
        k,
        key,
        s.i18n.t(words),
        crate::connection::why(s, error),
        again(s, k, retry_key(&read), read),
    )
}

fn retry_key(read: &Read) -> &'static str {
    match read {
        Read::Sessions => "sessions-retry",
        Read::Conversation(_) => "conversation-retry",
        Read::Cards => "cards-retry",
    }
}

fn skeleton_list(k: &Kit) -> El {
    col()
        .key("sessions-skeleton")
        .busy(true)
        .w_full()
        .padding(SP_4)
        .gap(SP_4)
        .children((0..8).map(|_| skeleton(k, 2)))
}

fn skeleton_talk(k: &Kit) -> El {
    col()
        .key("conversation-skeleton")
        .busy(true)
        .w_full()
        .max_w(TALK_W)
        .self_center()
        .padding(SP_4)
        .gap(SP_4)
        .children((0..5).map(|_| skeleton(k, 3)))
}
