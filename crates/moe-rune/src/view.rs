//! The screen: the sessions on the left, one conversation on the right. It only puts the kit's parts together and reads the [`Model`].

use std::borrow::Cow;

use moe_proto::{Item, SessionInfo, SessionStatus};
use rune::{Cx, El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, Kit, Markdown, Skeleton, root};

use crate::app::State;
use crate::kit::floating::{Glass, floating};
use crate::kit::menu::{Choice, pick_one};
use crate::kit::{self, GAP, LINE, PAD, button::button};
use crate::load::{Load, LoadError};
use crate::model::{Event, Filter, Patience, Read};

const RELOAD: &str = "reload";
const FILTER: &str = "filter";
const LATEST: &str = "latest";

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    if s.reduce_motion {
        cx.reduced_motion(true);
    }
    let k = kit::kit(cx.system_dark());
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
    root(base, layer)
}

fn held(s: &State, key: &'static str) -> bool {
    s.pressed == Some(key)
}

/// A button of this screen: keyed, and telling the state when it is held (see [`button`]).
pub(crate) fn press(s: &State, k: &Kit, key: &'static str, b: Button) -> El {
    button(k, b, held(s, key))
        .key(key)
        .on_pressing_change(move |s: &mut State, down, _| s.pressed = down.then_some(key))
}

fn again(s: &State, k: &Kit, key: &'static str, read: Read) -> El {
    press(
        s,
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
    let trigger = press(
        s,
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
    let reload = press(
        s,
        k,
        RELOAD,
        Button::new(t("set-rules-reload")).on_press(|s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Again(Read::Sessions));
        }),
    );
    let head = col()
        .w_full()
        .padding(PAD)
        .gap(GAP)
        .child(
            text(t("rune-sessions"))
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(row().w_full().gap(GAP).child(filter).child(reload));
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
            let failed = failure(
                s,
                k,
                "sessions-failed",
                "rune-failed-sessions",
                error,
                Read::Sessions,
            );
            let body = col().w_full().grow(1.0).min_h(0.0).child(failed);
            if shown.is_some() {
                body.child(session_list(s, k))
            } else {
                body
            }
        }
    };
    col()
        .key("sidebar")
        .w(kit::SIDEBAR_W)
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
        return note(k, "sessions-empty", s.i18n.t(id));
    }
    let (kit, rows) = (k.clone(), visible.clone());
    let list = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        visible.len(),
        kit::SESSION_H,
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
        .scroll(ScrollSpec::default())
        .child(list)
}

fn listed(s: &State, i: usize) -> Option<&SessionInfo> {
    s.model.sessions.load.shown()?.get(i)
}

fn session_row(s: &State, k: &Kit, info: &SessionInfo) -> El {
    let open = s.model.open.as_deref() == Some(info.session_id.as_str());
    let key = info.session_id.clone();
    let folder = info
        .cwd
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_string();
    let dot = if info.status == SessionStatus::Running {
        k.c.text_accent
    } else {
        k.c.border_base
    };
    row()
        .w_full()
        .h(kit::SESSION_H)
        .px(PAD)
        .gap(GAP)
        .items_center()
        .role("button")
        .label(info.title.clone())
        .a11y_selected(open)
        .fill(if open { k.c.layer_02 } else { k.c.bg_deep })
        .hover_fill(k.c.layer_01)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Open(key.clone()));
        })
        .child(el().size(GAP, GAP).radius(GAP / 2.0).fill(dot))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .child(
                    text(info.title.clone())
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(folder)
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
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
        return area.child(note(k, "conversation-none", s.i18n.t("rune-pick")));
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
            row().w_full().padding(PAD).child(
                text(title)
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .truncate(),
            ),
        )
        .child(el().w_full().h(LINE).fill(k.c.border_base));
    let wait = |area: El| {
        area.child(waiting(
            s,
            k,
            "conversation-waiting",
            "rune-wait-conversation",
            read.clone(),
        ))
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
            let area = area.child(failure(
                s,
                k,
                "conversation-failed",
                "rune-failed-conversation",
                error,
                read.clone(),
            ));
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
        return note(k, "conversation-empty", s.i18n.t("rune-empty"));
    }
    let (base, kit) = (c.base, k.clone());
    let rows = col()
        .w_full()
        .max_w(kit::TALK_W)
        .growth(GrowthSpec::default())
        .virtual_rows(
            c.items.len(),
            kit::MESSAGE_H,
            move |_: &State, i| Cow::Owned(format!("item-{}", base + i)),
            move |s: &State, i| {
                s.model
                    .conversation()
                    .and_then(|(_, f)| f.load.shown()?.items.get(i))
                    .map_or_else(el, |item| message(&kit, item))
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
        .children(older)
        .child(rows)
}

/// One item of the transcript. Stage 3 draws tools, diffs, images and forms; here they are one line each.
fn message(k: &Kit, item: &Item) -> El {
    let line = |s: &str, color| {
        text(s.to_string())
            .font(k.ty.small)
            .color(color)
            .w_full()
            .truncate()
    };
    let quiet = |s: &str| line(s, k.c.text_muted);
    let markdown = |s: &str| Markdown::new(s).build(k).w_full();
    let body = match item {
        Item::User {
            text: said,
            system: None,
            ..
        } => {
            let bubble = text(said.clone())
                .font(k.ty.ui)
                .color(k.c.text_base)
                .wrap()
                .max_w(kit::TALK_W * 0.8)
                .px(PAD)
                .py(GAP)
                .radius(PAD)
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
    col().w_full().px(PAD).py(GAP).child(body)
}

/// Floats over the end of the conversation: a strip with no height of its own, whose child hangs above it.
fn to_latest(s: &State, k: &Kit, glass: Glass, key: &str) -> El {
    let target = talk_key(key);
    let go = press(
        s,
        k,
        LATEST,
        Button::new(s.i18n.t("chat-latest"))
            .on_press(move |_: &mut State, tx: &mut Tx| tx.scroll_to_bottom(target.clone())),
    );
    row().w_full().h(0.0).justify_center().items_end().child(
        floating(k, glass, el().padding(GAP).child(go))
            .key("floating")
            .mb(PAD),
    )
}

fn note(k: &Kit, key: &'static str, words: String) -> El {
    row().key(key).w_full().padding(PAD).child(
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
        .padding(PAD)
        .gap(GAP)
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
    let said = text(s.i18n.t(words))
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
        .w_full();
    let why = text(crate::connection::why(s, error))
        .font(k.ty.small)
        .color(k.c.danger.fg)
        .wrap()
        .w_full();
    col()
        .key(key)
        .w_full()
        .padding(PAD)
        .gap(GAP)
        .child(said)
        .child(why)
        .child(row().child(again(s, k, retry_key(&read), read)))
}

fn retry_key(read: &Read) -> &'static str {
    match read {
        Read::Sessions => "sessions-retry",
        Read::Conversation(_) => "conversation-retry",
    }
}

fn skeleton_list(k: &Kit) -> El {
    let bars = (0..8).map(|_| Skeleton::new().lines(2).build(k));
    col()
        .key("sessions-skeleton")
        .busy(true)
        .w_full()
        .padding(PAD)
        .gap(PAD)
        .children(bars)
}

fn skeleton_talk(k: &Kit) -> El {
    let bars = (0..5).map(|_| Skeleton::new().lines(3).build(k));
    col()
        .key("conversation-skeleton")
        .busy(true)
        .w_full()
        .max_w(kit::TALK_W)
        .self_center()
        .padding(PAD)
        .gap(PAD)
        .children(bars)
}
