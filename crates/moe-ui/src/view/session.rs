//! What can be done to a session, on screen: the "+", the title that becomes a field, the folder's button, the bar of the selection and the
//! questions before what does not come back.

use moe_kit::button::{button, danger, quiet_icon};
use moe_kit::dialog::dialog;
use moe_kit::tree::selection_bar;
use moe_kit::{GLYPH_MD, IC_SM, IC_XS, RENAME_W, SP_2, SP_5, icons};
use rune::{El, Icon, Key, KeyEvent, KeyPlatform, Tx, icon, row};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use crate::actions;
use crate::app::{State, Surface};
use crate::commands::{action_button, menu_button};
use crate::session;

/// Beside the search, or in the bar when the sidebar is hidden: what can be started.
pub(super) fn new_button(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let any = actions::menu("new").iter().any(|a| a.is_listed(s));
    let name = s.i18n.t("new-menu");
    let look = IconButton::new(&icons::PLUS)
        .label(name.clone())
        .on_press(|s: &mut State| s.toggle(Surface::New));
    let button = moe_kit::button::fab(k, "new", look).help(name);
    any.then(|| crate::commands::action_menu(s, k, layer, Surface::New, "new", button))
}

/// The "+" of a project's row, which starts a conversation in it. The keyboard has the action's own shortcut on that row.
pub(super) fn new_in(s: &State, k: &Kit, project: &str) -> Option<El> {
    let a = actions::find("session-new")?;
    let path = project.to_string();
    let look = IconButton::new(&icons::PLUS)
        .label(s.i18n.t("new-session"))
        .disabled(a.blocked(s).is_some())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            session::start(s, tx, Some(path.clone()));
        });
    let button = quiet_icon(k, &format!("new-in-{project}"), look).size(GLYPH_MD, GLYPH_MD);
    Some(button.focus_group_item(false).help(s.i18n.t("new-session")))
}

/// Return and leaving the field keep the new title; Escape keeps the old one.
pub(super) fn title_field(s: &State, k: &Kit) -> Option<El> {
    let (id, edit) = s.renaming.as_ref()?;
    if s.model.open.as_ref() != Some(id) {
        return None;
    }
    let done = |s: &mut State, tx: &mut Tx, keep| {
        session::renamed(s, tx, keep);
        tx.focus("talk-more", true);
    };
    let field = TextInput::new(edit)
        .label(actions::find("session-rename")?.name(&s.i18n))
        .width(None)
        .select_all_on_focus(true)
        .on_edit(|s: &mut State| match &mut s.renaming {
            Some((_, edit)) => edit,
            None => &mut s.query,
        })
        .on_submit(move |s: &mut State, tx: &mut Tx| done(s, tx, true))
        .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx| {
            let out = ev.key == Key::Escape;
            if out {
                done(s, tx, false);
            }
            out
        })
        .on_focus_change(|s: &mut State, there, tx: &mut Tx| {
            if !there {
                session::renamed(s, tx, true);
            }
        })
        .build(k)
        .w_full();
    Some(row().key("rename").w(RENAME_W).shrink().child(field))
}

/// At the end of the bar: opens the folder where it was opened last, and the choice of where.
pub(super) fn folder(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    s.model.open.as_ref()?;
    let again = action_button(s, k, "folder-open", &icons::FOLDER_SIMPLE)?;
    let again = match actions::find("folder-open")?.blocked(s) {
        Some(why) => again.help(why),
        None => again,
    };
    let others = menu_button(
        s,
        k,
        layer,
        Surface::OpenIn,
        "open-in",
        "m-open-in",
        &icons::CARET_DOWN,
    );
    Some(row().items_center().child(again).children(others))
}

pub(super) fn selection(s: &State, k: &Kit) -> Option<El> {
    let n = session::picked(s).len();
    let small = |key: &str, id: &str, drawn: &'static Icon, size, red: bool| {
        let a = actions::find(id)?;
        let off = a.blocked(s);
        let name = a.name(&s.i18n);
        let ink = if red { k.c.danger.fg } else { k.c.icon_muted };
        let look = IconButton::from_el(icon(drawn, size).color(ink))
            .label(name.clone())
            .disabled(off.is_some())
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.from_keys = false;
                a.press(s, tx);
            });
        let button = quiet_icon(k, key, look).size(SP_5, SP_5);
        let button = button.help(off.unwrap_or(name));
        Some(button.help_keys(a.keycaps(KeyPlatform::current())))
    };
    let all_out = actions::find("session-archive")?.blocked(s).is_some();
    let archive = if all_out {
        "session-unarchive"
    } else {
        "session-archive"
    };
    let ends = [
        small(
            "bulk-archive",
            archive,
            &icons::BOOKMARK_SIMPLE,
            IC_SM,
            false,
        ),
        small("bulk-delete", "session-delete", &icons::X, IC_SM, true),
        small(
            "bulk-clear",
            "selection-clear",
            &icons::ARROW_CLOCKWISE,
            IC_XS,
            false,
        ),
    ];
    let words = s.i18n.ta("sel-count", &[("n", n.into())]);
    (n > 0).then(|| selection_bar(k, words, ends.into_iter().flatten()))
}

/// What a question has besides its words.
pub(super) struct Ask {
    pub surface: Surface,
    pub key: &'static str,
    pub title: String,
    pub lost: String,
    pub yes: String,
    pub act: fn(&mut State, &mut Tx),
    /// It ends something that does not come back.
    pub danger: bool,
}

pub(super) fn questions(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let these = session::subject(s);
    let first = these.first().map_or("", |i| i.title.as_str());
    let rival = session::rival(s).map_or("", |i| i.title.as_str());
    let title = if these.len() > 1 {
        i.ta("ask-delete-many", &[("n", these.len().into())])
    } else {
        i.ta("ask-delete", &[("title", first.into())])
    };
    let all = [
        Ask {
            surface: Surface::Delete,
            key: "delete",
            title,
            lost: i.ta("ask-delete-lost", &[("n", these.len().into())]),
            yes: i.t("act-session-delete"),
            act: |s, tx| session::delete(s, tx),
            danger: true,
        },
        Ask {
            surface: Surface::Replace,
            key: "replace",
            title: i.t("ask-replace"),
            lost: i.ta(
                "ask-replace-lost",
                &[("old", rival.into()), ("new", first.into())],
            ),
            yes: i.t("ask-replace-yes"),
            act: session::replace,
            danger: true,
        },
    ];
    for ask in all {
        let back = s.at_row.clone().unwrap_or("talk-more".into());
        question(s, k, layer, window, ask, !these.is_empty(), back);
    }
    let what = s.stops.as_ref().map_or("", |(_, what)| what);
    let lines = what.lines().map(|l| format!("\n• {l}"));
    let ask = Ask {
        surface: Surface::Stops,
        key: "stops",
        title: i.t("ask-stops"),
        lost: i.t("ask-stops-lost") + &lines.collect::<String>(),
        yes: i.t("ask-stops-yes"),
        act: session::stop_and_change,
        danger: true,
    };
    question(
        s,
        k,
        layer,
        window,
        ask,
        s.stops.is_some(),
        "talk-more".into(),
    );
}

/// One of them, open while its surface is and there is what it is about. `back` has the focus again when it closes.
pub(super) fn question(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    window: (f32, f32),
    ask: Ask,
    about: bool,
    back: String,
) {
    let i = &s.i18n;
    let open = s.surface == Some(ask.surface) && about;
    let shut = |s: &mut State| crate::board::shut(s);
    dialog(k, layer, window, ask.key, &ask.title, open, |d| {
        let no = Button::new(i.t("ask-cancel")).on_press(shut);
        let yes = Button::new(ask.yes).on_press(ask.act);
        let key = format!("{}-yes", ask.key);
        let yes = if ask.danger {
            danger(k, &key, yes)
        } else {
            button(k, &key, yes.variant(ButtonVariant::Submit))
        };
        let ends = row()
            .gap(SP_2)
            .child(button(k, &format!("{}-no", ask.key), no).press_on_return())
            .child(yes.press_on_return());
        d.role("alertdialog")
            .description(ask.lost)
            .footer(ends)
            .focus_return(back)
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}
