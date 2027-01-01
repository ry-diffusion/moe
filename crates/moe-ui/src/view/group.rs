//! Who is in a group chat and who is typing there, and the dialog that starts a conversation by calling a bot (`moe-ui`: `group_view.rs`).

use std::path::Path;

use moe_core::group_chat::{FUJOSHI, FUJOSHI_NAME, hue_of, participant_id, project_of};
use moe_kit::board::notice;
use moe_kit::button::{button, small};
use moe_kit::containers::failure as failed;
use moe_kit::controls::field;
use moe_kit::create as words;
use moe_kit::dialog::dialog;
use moe_kit::feedback::loading;
use moe_kit::group as look;
use moe_kit::motion::still;
use moe_kit::talk::group::{Author, Voice};
use moe_kit::{MEMBERS_LEAVE, MEMBERS_W, SP_1, SP_2};
use moe_proto::GroupMember;
use rune::{El, Tx, col, row};
use rune_kit::{Button, Kit, TextInput};

use super::{failure, waiting, waiting_over};
use crate::app::{State, Surface};
use crate::group;
use crate::load::{Load, LoadError};
use crate::model::{Patience, Read};

pub(super) fn is_open_group(s: &State) -> bool {
    let open = s.model.open.as_deref().and_then(|id| s.model.session(id));
    open.is_some_and(super::is_group)
}

/// Whether the window has room for the column beside the conversation.
pub(super) fn wide(s: &State, window: (f32, f32)) -> bool {
    // The columns would move each time the active one is a group, or is not.
    if !s.model.columns.all.is_empty() {
        return false;
    }
    let side = crate::panel::side_width(s, window.0);
    window.0 - side - MEMBERS_W >= MEMBERS_LEAVE
}

/// Who takes part in a group, by their id (`moe_core::group_chat`).
pub(super) fn author(s: &State, id: &str, name: String) -> Author {
    let voice = match id {
        "you" => Voice::You,
        "fujoshi" => Voice::Fujoshi,
        id => project_of(id).map_or(Voice::Other, |path: std::path::PathBuf| {
            Voice::Project(folder(&path))
        }),
    };
    let photo = (voice == Voice::You)
        .then(|| crate::commands::own_photo(s))
        .flatten();
    let logo = project_of(id)
        .and_then(|path| super::sidebar::logo_of(s, &path.to_string_lossy()).cloned());
    Author {
        logo,
        photo,
        name,
        voice,
        hue: hue_of(id),
    }
}

/// Everybody a message may call with "@", with the id each takes part by. The person goes by their whole name and by the first.
pub(super) fn people(s: &State) -> Vec<(Author, String)> {
    let projects = s.model.grouped().map(|p| p.projects.as_slice());
    let projects = projects.unwrap_or_default().iter();
    let projects = projects.map(|p| (participant_id(Path::new(p)), crate::project::name(s, p)));
    let own = crate::commands::own_names(s);
    let own = own.into_iter().map(|name| ("you".to_string(), name));
    let all = projects.chain([(FUJOSHI.to_string(), FUJOSHI_NAME.to_string())]);
    all.chain(own)
        .map(|(id, name)| (author(s, &id, name), id))
        .collect()
}

/// Goes to who was called: the conversation of a project, and the box to answer in for who has none here.
pub(super) fn show(s: &mut State, tx: &mut Tx, id: &str) {
    let talk = project_of(id).and_then(|path| {
        let talk = crate::project::orchestrator(s, &path.to_string_lossy());
        talk.map(|i| i.session_id.clone())
    });
    match talk {
        Some(talk) => group::open_member(s, tx, talk),
        None => super::composer::focus_box(s, tx),
    }
}

fn folder(path: &Path) -> String {
    crate::tree::folder(&path.to_string_lossy()).to_string()
}

fn member(s: &State, k: &Kit, at: usize, m: &GroupMember) -> El {
    let state = if m.working {
        "group-working"
    } else {
        "group-free"
    };
    let line = look::member(
        k,
        format!("who-{at}"),
        &author(s, &m.id, m.name.clone()),
        m.working,
        s.i18n.t(state),
        m.session_id.is_some(),
    );
    match m.session_id.clone() {
        Some(id) => {
            line.on_press(move |s: &mut State, tx: &mut Tx| group::open_member(s, tx, id.clone()))
        }
        None => line,
    }
}

/// The members, or what there is in their place.
fn list(s: &State, k: &Kit) -> El {
    let Some(fetch) = s.model.members() else {
        // Never asked: there was no connection to ask on.
        let waits = s
            .model
            .cut_off()
            .then(|| col().key("members-loading").child(loading(&still(k))));
        let title = s.i18n.t("act-group-members");
        return look::members(k, title, waits.into_iter().collect());
    };
    let Some((key, _)) = &s.model.chat.members else {
        return look::members(k, s.i18n.t("act-group-members"), Vec::new());
    };
    let read = Read::Group(key.clone());
    let shown = fetch.shown().map(|g| g.members.as_slice());
    let n = shown.map_or(0, <[_]>::len);
    let title = match shown {
        Some(_) => s.i18n.ta("group-members", &[("n", (n as u64).into())]),
        None => s.i18n.t("act-group-members"),
    };
    let mut rows = Vec::new();
    match (&fetch.load, fetch.patience) {
        (Load::Loading { .. }, Patience::Waiting) => {
            rows.push(col().key("members-loading").busy(true).child(loading(k)));
        }
        (Load::Loading { .. } | Load::Refreshing { .. }, Patience::Slow) => {
            let read = read.clone();
            let wait = if shown.is_some() {
                waiting_over
            } else {
                waiting
            };
            rows.push(wait(s, k, "members-waiting", "sb-loading", read));
        }
        // The connection says so itself; this waits for it.
        (
            Load::Failed {
                error: LoadError::Offline,
                shown: None,
            },
            _,
        ) => rows.push(col().key("members-loading").child(loading(&still(k)))),
        (Load::Failed { error, .. }, _) if *error != LoadError::Offline => {
            rows.push(failure(
                s,
                k,
                "members-failed",
                "group-members-failed",
                error,
                read,
            ));
        }
        _ => {}
    }
    let all = shown.unwrap_or_default();
    rows.extend(all.iter().enumerate().map(|(at, m)| member(s, k, at, m)));
    let alone = shown.is_some() && !all.iter().any(|m| project_of(&m.id).is_some());
    if alone {
        let hint = words::said(k, s.i18n.t("group-members-alone")).px(SP_2);
        rows.push(row().key("members-alone").w_full().child(hint));
    }
    look::members(k, title, rows)
}

/// The column at the right of a group chat, while there is room for it and it was not turned away.
pub(super) fn column(s: &State, k: &Kit, window: (f32, f32)) -> Option<El> {
    if super::team::shows(s, window) {
        return Some(super::team::column(s, k));
    }
    has_column(s, window).then(|| list(s, k))
}

fn has_column(s: &State, window: (f32, f32)) -> bool {
    is_open_group(s) && !crate::panel::covered(s) && wide(s, window) && !s.bot.turned
}

/// What the column takes from the conversation and the panes beside it.
pub(super) fn column_w(s: &State, window: (f32, f32)) -> f32 {
    if has_column(s, window) || super::team::shows(s, window) {
        MEMBERS_W
    } else {
        0.0
    }
}

/// In a narrow window the same list is asked for, and comes over the conversation.
pub(super) fn over_narrow(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let open = is_open_group(s) && !wide(s, window) && s.bot.turned && s.surface.is_none();
    let title = s.i18n.t("act-group-members");
    dialog(k, layer, window, "members-sheet", &title, open, |d| {
        d.body_padded(true)
            .body_scrollable(true)
            .child(list(s, k))
            .close_label(s.i18n.t("act-close"))
            .on_close(|s: &mut State| s.bot.turned = false)
    });
}

/// "Name is typing…", while a member of the open group chat is at work.
pub(super) fn typing(s: &State, k: &Kit) -> Option<El> {
    let group = s.model.members()?.shown()?;
    let names: Vec<_> = group.members.iter().filter(|m| m.working).collect();
    let said = match names.as_slice() {
        [] => return None,
        [one] => s
            .i18n
            .ta("group-typing-one", &[("name", one.name.as_str().into())]),
        [a, b] => s.i18n.ta(
            "group-typing-two",
            &[("a", a.name.as_str().into()), ("b", b.name.as_str().into())],
        ),
        _ => s.i18n.t("group-typing-many"),
    };
    Some(look::typing(k, said))
}

fn bots(s: &State, k: &Kit) -> El {
    let fetch = &s.model.chat.bots;
    if let Some(all) = fetch.shown() {
        if all.is_empty() {
            return words::said(k, s.i18n.t("bot-none"));
        }
        let chips = all.iter().enumerate().map(|(at, bot)| {
            let name = bot.name.clone();
            small(k, &format!("bot-pick-{at}"), format!("@{name}"), |b| {
                b.on_press(move |s: &mut State| group::call(s, &name))
            })
        });
        return words::line(chips.collect()).key("bots");
    }
    match (&fetch.load, fetch.patience) {
        (Load::Failed { error, .. }, _) if *error != LoadError::Offline => failed(
            k,
            "bots-failed",
            s.i18n.t("bots-failed"),
            crate::connection::why(s, error),
            button(
                k,
                "bot-retry",
                Button::new(s.i18n.t("u-retry")).on_press(|s: &mut State, tx: &mut Tx| {
                    s.send(tx.clock(), crate::model::Event::Again(Read::Bots));
                }),
            ),
        ),
        (_, Patience::Slow) => waiting(s, k, "bots-waiting", "sb-loading", Read::Bots),
        (_, Patience::Waiting) => col().key("bots-loading").busy(true).child(loading(k)),
        _ => col().key("bots"),
    }
}

/// The dialog that calls a bot in a new conversation.
pub(super) fn ask(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let open = s.surface == Some(Surface::Bot);
    let title = s.i18n.t("bot-title");
    dialog(k, layer, window, "bot-sheet", &title, open, |d| {
        let place = match group::place(s) {
            Some(p) => {
                let name = crate::project::name(s, &p);
                s.i18n.ta("bot-place-project", &[("project", name.into())])
            }
            None => s.i18n.t("bot-place-group"),
        };
        let input = TextInput::new(&s.bot.message)
            .autofocus()
            .on_edit(|s: &mut State| &mut s.bot.message)
            .on_submit(group::start);
        let message = field(k, &s.i18n.t("bot-message"), input, None).key("bot-message");
        let send = Button::new(s.i18n.t("bot-send"))
            .disabled(!group::may_start(s) || s.model.cut_off())
            .on_press(group::start);
        let offline = s
            .model
            .cut_off()
            .then(|| words::said(k, s.i18n.t("create-offline")));
        let body = col()
            .w_full()
            .gap(SP_2)
            // The chips' edge is not cut by the scrolling body.
            .pt(SP_1)
            .child(bots(s, k))
            .child(message)
            .child(words::said(k, place))
            .children(offline)
            .child(words::line(vec![button(k, "bot-send", send)]));
        d.body_padded(true)
            .body_scrollable(true)
            .child(body)
            .close_label(s.i18n.t("act-close"))
            .on_close(|s: &mut State| s.surface = None)
    });
}

/// The conversations about no project from before the Hub: they are read and continued, and none is started any more.
pub(super) fn old_chats(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let open = s.surface == Some(Surface::OldChats);
    let title = s.i18n.t("hub-old-chats");
    dialog(k, layer, window, "old-chats", &title, open, |d| {
        let rows = crate::hub::old_chats(s).into_iter().map(|i| {
            let id = i.session_id.clone();
            let last = i.last_message.as_deref().unwrap_or_default();
            let last = moe_core::text::clean_status_line(last).0;
            let key = format!("old-chat-{id}");
            notice(k, &key, i.title.clone(), last, rune::el())
                .on_press(move |s: &mut State, tx: &mut Tx| crate::hub::open_old(s, tx, id.clone()))
        });
        let rows: Vec<El> = rows.collect();
        let none = rows
            .is_empty()
            .then(|| words::said(k, s.i18n.t("hub-old-none")));
        let body = col().w_full().gap(SP_1).children(rows).children(none);
        d.body_padded(true)
            .body_scrollable(true)
            .child(body)
            .close_label(s.i18n.t("act-close"))
            .on_close(|s: &mut State| s.surface = None)
    });
}
