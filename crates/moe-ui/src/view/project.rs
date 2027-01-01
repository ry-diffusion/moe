//! What can be done to a project or a group, on screen: the ⋯ of a row and its menu, the branch, the sheets, the dialogs and the past notices.

use std::time::UNIX_EPOCH;

use moe_core::notice::{Color as Ink, Notification};
use moe_core::sidebar_layout::LayoutRefusal;
use moe_kit::button::{button, quiet, quiet_icon};
use moe_kit::containers::{ListRow, list_row};
use moe_kit::controls::{Tone, field};
use moe_kit::dialog::{Notice, dialog, notice_action, notice_body, notice_close};
use moe_kit::feedback::loading;
use moe_kit::menu::Anchor;
use moe_kit::tree::tree_note;
use moe_kit::{
    BRANCH_LEAST, BRANCH_W, DIALOG_PROJECT_W, GIVES_WAY, GLYPH_MD, LINE, SP_1, SP_2, SP_3, icons,
};
use moe_proto::{Command, Slot};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use super::session::{Ask, question};
use super::{failure, waiting};
use crate::app::{State, Surface};
use crate::commands::menu_at;
use crate::model::{Event, Fetch, Patience, Read};
use crate::project;
use crate::tree::{Row, folder, project_key, section_key};

const PROJECT_MORE: &str = "project-more";
const GROUP_MORE: &str = "group-more";

/// The button that has the menu of this row, and whether that menu is open. Rows that are no project of the list and no group have none.
pub(super) fn more_of(s: &State, line: &Row) -> Option<(&'static str, String, bool)> {
    let open = |surface| s.surface == Some(surface);
    match line {
        Row::Project { path, .. } if project::listed(s, path) => {
            let held = open(Surface::Project) && s.asked.project.as_ref() == Some(path);
            Some((PROJECT_MORE, format!("{PROJECT_MORE}-{path}"), held))
        }
        Row::Section {
            slot: Some(Slot::Group(i)),
            ..
        } => {
            let held = open(Surface::Group) && s.asked.group == Some(*i);
            Some((GROUP_MORE, format!("{GROUP_MORE}-{i}"), held))
        }
        _ => None,
    }
}

/// The ⋯ at the end of a row. The keyboard has Shift+F10 on the row, and the search.
pub(super) fn more_button(s: &State, k: &Kit, line: &Row) -> Option<El> {
    let (menu, key, held) = more_of(s, line)?;
    let of = line.key();
    let name = s.i18n.t("ui-more-actions");
    let look = IconButton::new(&icons::DOTS_THREE)
        .label(name.clone())
        .on_press(move |s: &mut State| project::ask(s, &of, None));
    let button = quiet_icon(k, &key, look).size(GLYPH_MD, GLYPH_MD);
    let place = row().child(button.focus_group_item(false).help(name));
    // The menu opens under the part with this key.
    Some(if held {
        place.key(format!("{menu}-menu-trigger"))
    } else {
        place
    })
}

/// The branch of the project under the pointer or the keyboard; `None` until it is known, and for a folder with none.
pub(super) fn branch_of<'a>(s: &'a State, path: &str) -> Option<&'a str> {
    s.over.as_ref().filter(|over| *over == path)?;
    let known = s.model.branches.get(path)?.load.shown()?;
    known.current.as_deref()
}

/// Its name on the row, which opens the choice of another.
pub(super) fn branch_button(s: &State, k: &Kit, path: &str, branch: &str) -> El {
    let (of, words) = (project_key(path), branch.to_string());
    let small = k.ty.small;
    let look = Button::new(branch)
        .label_with(move |_, ink| text(words).font(small).color(ink).truncate())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.at_row = Some(of.clone());
            s.from_keys = false;
            project::show(s, tx.clock(), Surface::Branch);
        });
    quiet(k, &format!("branch-{path}"), look)
        .h(GLYPH_MD)
        .px(SP_1)
        .max_w(BRANCH_W)
        .min_w(BRANCH_LEAST)
        // Before the name of the project loses a letter.
        .shrink_by(GIVES_WAY)
        .focus_group_item(false)
        .help(s.i18n.t("act-project-branch"))
}

/// The menus, the sheets, the dialogs and the question about a project or a group: at most one is open.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let of = match s.surface {
        Some(Surface::Group) => s.asked.group.map(|i| section_key(Some(Slot::Group(i)))),
        Some(Surface::Project) => s.asked.project.as_deref().map(project_key),
        _ => None,
    };
    for (surface, menu) in [
        (Surface::Project, PROJECT_MORE),
        (Surface::Group, GROUP_MORE),
    ] {
        if let Some(row) = of.clone().filter(|_| s.surface == Some(surface)) {
            let from = match s.asked.at {
                Some(at) => Anchor::Point(at, row),
                None => Anchor::Part(row),
            };
            menu_at(s, k, layer, surface, menu, from);
        }
    }
    let project = project::project(s);
    let name = project.as_deref().map(|p| project::name(s, p));
    let name = name.unwrap_or_default();
    sheet(
        s,
        k,
        layer,
        window,
        Surface::Move,
        "act-project-move",
        || places(s, k),
    );
    sheet(
        s,
        k,
        layer,
        window,
        Surface::Branch,
        "act-project-branch",
        || branches(s, k, project.as_deref()),
    );
    sheet(s, k, layer, window, Surface::Notices, "act-notices", || {
        past(s, k)
    });
    edit_dialog(s, k, layer, window, project.as_deref());
    group_dialog(s, k, layer, window);
    let removes = Ask {
        surface: Surface::RemoveProject,
        key: "remove-project",
        title: s
            .i18n
            .ta("ask-remove-project", &[("name", name.as_str().into())]),
        lost: s.i18n.t("ask-remove-project-lost"),
        yes: s.i18n.t("act-project-remove"),
        act: |s, tx| project::remove(s, tx.clock()),
        danger: true,
    };
    question(
        s,
        k,
        layer,
        window,
        removes,
        project.is_some(),
        project::back_to(s),
    );
}

/// A list to pick from, over the window.
fn sheet(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    window: (f32, f32),
    surface: Surface,
    title: &str,
    body: impl FnOnce() -> El,
) {
    let key = match surface {
        Surface::Move => "move-sheet",
        Surface::Branch => "branch-sheet",
        _ => "notices-sheet",
    };
    let open = s.surface == Some(surface);
    // In a menu the name says with three dots that more is asked; here it is asked.
    let title = s.i18n.t(title);
    let title = title.trim_end_matches('…');
    dialog(k, layer, window, key, title, open, |d| {
        let d = match &s.asked.project {
            Some(p) if surface != Surface::Notices => d.description(project::name(s, p)),
            _ => d,
        };
        d.body_padded(true)
            .body_scrollable(true)
            .child(body())
            .focus_return(project::back_to(s))
            .close_label(s.i18n.t("act-close"))
            .on_close(|s: &mut State| s.surface = None)
    });
}

/// Every part of the list a project can be in: what dragging does, without the pointer.
fn places(s: &State, k: &Kit) -> El {
    let layout = project::layout(s);
    let now = s.asked.project.as_ref().map(|p| layout.slot_of(p));
    let named = |(i, g): (usize, &moe_core::sidebar_layout::ProjectGroup)| {
        (Slot::Group(i), format!("move-group-{i}"), g.name.clone())
    };
    let pinned = (Slot::Pinned, "move-pinned".into(), s.i18n.t("grp-pinned"));
    let none = (Slot::Ungrouped, "move-none".into(), s.i18n.t("grp-none"));
    let all = [pinned]
        .into_iter()
        .chain(layout.groups.iter().enumerate().map(named))
        .chain([none]);
    let rows = all.map(|(slot, key, title)| {
        let look = ListRow {
            title,
            selected: now == Some(slot),
            ..ListRow::default()
        };
        list_row(k, "move", &key, look).on_press(move |s: &mut State, tx: &mut Tx| {
            project::put(s, tx.clock(), slot);
        })
    });
    col().w_full().gap(LINE).children(rows)
}

/// What a sheet has of `read`: what it shows, or why there is nothing yet. An older answer stays under any trouble with a newer one.
pub(super) fn of_read<T>(
    s: &State,
    k: &Kit,
    asked: Option<&Fetch<T>>,
    (failed, waits): (&'static str, &'static str),
    read: Read,
    draw: impl FnOnce(&T) -> El,
) -> El {
    let shown = asked.and_then(|f| f.load.shown()).map(draw);
    let trouble = match asked {
        Some(f) if f.load.error().is_some() => f
            .load
            .error()
            .map(|e| failure(s, k, "sheet-failed", failed, e, read)),
        Some(f) if f.patience == Patience::Slow => {
            Some(waiting(s, k, "sheet-waiting", waits, read))
        }
        _ if shown.is_none() => Some(loading(k).key("sheet-loading")),
        _ => None,
    };
    col().w_full().gap(SP_2).children(trouble).children(shown)
}

fn branches(s: &State, k: &Kit, project: Option<&str>) -> El {
    let Some(project) = project else {
        return col();
    };
    let words = ("ui-branches-failed", "ui-branches-wait");
    let read = Read::Branches(project.into());
    of_read(s, k, s.model.branches.get(project), words, read, |known| {
        if known.branches.is_empty() {
            return tree_note(k, s.i18n.t("ui-branches-none")).key("branches-none");
        }
        let rows = known.branches.iter().map(|b| {
            let look = ListRow {
                title: b.clone(),
                selected: known.current.as_ref() == Some(b),
                ..ListRow::default()
            };
            let to = b.clone();
            let pick = move |s: &mut State, tx: &mut Tx| {
                project::switch(s, tx.clock(), to.clone());
            };
            list_row(k, "branches", &format!("switch-{b}"), look).on_press(pick)
        });
        col().w_full().gap(LINE).children(rows)
    })
}

/// What the Host told, the last one first. What is still open can be answered and closed here.
fn past(s: &State, k: &Kit) -> El {
    let words = ("ui-notices-failed", "ui-notices-wait");
    of_read(s, k, Some(&s.model.told), words, Read::Notices, |all| {
        if all.is_empty() {
            return tree_note(k, s.i18n.t("ui-notices-none")).key("notices-none");
        }
        let mut all: Vec<_> = all.iter().collect();
        all.sort_by_key(|n| std::cmp::Reverse(n.at));
        col().w_full().gap(SP_3).children(
            all.into_iter()
                .map(|n| of_host(s, k, n, "told", Some(ago(s, n.at)))),
        )
    })
}

/// A notice of the Host. `at` is the first part of its keys: the same one may be in the list and in the corner.
pub(super) fn of_host(
    s: &State,
    k: &Kit,
    n: &moe_proto::Notice,
    at: &str,
    when: Option<String>,
) -> El {
    let i = &s.i18n;
    let Notification {
        title,
        body,
        color,
        buttons,
        ..
    } = &n.notice;
    let tone = match color {
        Ink::Accent => Tone::Accent,
        Ink::Red => Tone::Danger,
        Ink::Amber => Tone::Warning,
        Ink::Green => Tone::Success,
        Ink::Muted => Tone::Neutral,
    };
    let detail: Vec<String> = [when, body.clone()].into_iter().flatten().collect();
    let said = Notice {
        title: title.clone(),
        detail: (!detail.is_empty()).then(|| detail.join(" · ")),
        tone,
    };
    let key = format!("{}-{}", n.owner, n.id);
    let corner = at == "said";
    let send = |command: Command| {
        move |s: &mut State, tx: &mut Tx| {
            // In the corner it is of the computer of this window, whichever is in use.
            let n = if corner { 0 } else { s.in_use() };
            s.send_to(tx.clock(), n, Event::Write(command.clone()));
        }
    };
    let acts = buttons.iter().map(|b| {
        let act = Command::ActNotice {
            owner: n.owner.clone(),
            id: n.id.clone(),
            action: b.action.clone(),
        };
        let part = format!("{at}-{}-{key}", b.action);
        notice_action(k, &part, b.label.clone(), tone).on_press(send(act))
    });
    let dismiss = Command::DismissNotice {
        owner: n.owner.clone(),
        id: n.id.clone(),
    };
    let close = notice_close(k, &format!("{at}-close-{key}"), i.t("ui-notice-close"));
    let ends = acts.chain([close.on_press(send(dismiss))]);
    let ends = ends.filter(|_| n.open).collect::<Vec<_>>();
    notice_body(k, said, ends).key(format!("{at}-{key}"))
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// How long ago this was, in the words of the current interface.
pub(super) fn ago(s: &State, at: i64) -> String {
    let now = moe_core::transcript::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(at, |d| i64::try_from(d.as_secs()).unwrap_or(at));
    let past = (now - at).max(0);
    let many = |id: &str, n: i64| s.i18n.ta(id, &[("n", n.into())]);
    match past {
        ..MINUTE => s.i18n.t("set-remote-ago-now"),
        MINUTE..HOUR => many("set-remote-ago-min", past / MINUTE),
        HOUR..DAY => many("set-remote-ago-h", past / HOUR),
        _ if past < DAY + DAY => s.i18n.t("set-remote-ago-yesterday"),
        _ => many("set-remote-ago-days", past / DAY),
    }
}

fn shut(s: &mut State) {
    crate::board::shut(s);
}

/// Cancel and the button that saves, which is off while there is a reason not to.
pub(super) fn ends(s: &State, k: &Kit, of: &str, off: bool, save: fn(&mut State, &mut Tx)) -> El {
    let no = Button::new(s.i18n.t("proj-cancel"))
        .variant(ButtonVariant::Ghost)
        .on_press(shut);
    let yes = Button::new(s.i18n.t("proj-save"))
        .variant(ButtonVariant::Submit)
        .disabled(off)
        .on_press(save);
    row()
        .gap(SP_2)
        .child(button(k, &format!("{of}-cancel"), no).press_on_return())
        .child(button(k, &format!("{of}-save"), yes).press_on_return())
}

fn edit_dialog(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32), project: Option<&str>) {
    let i = &s.i18n;
    let save = |s: &mut State, tx: &mut Tx| project::save(s, tx.clock());
    let open = s.surface == Some(Surface::EditProject) && project.is_some();
    let title = i.t("proj-edit");
    dialog(k, layer, window, "edit-project", &title, open, |d| {
        let wrong = project::code_refusal(s);
        let off = wrong.is_some();
        let name = TextInput::new(&s.asked.name)
            .placeholder(folder(project.unwrap_or_default()))
            .autofocus()
            .select_all_on_focus(true)
            .on_edit(|s: &mut State| &mut s.asked.name)
            .on_submit(save);
        let code = TextInput::new(&s.asked.code)
            .on_edit(|s: &mut State| &mut s.asked.code)
            .on_submit(save);
        let small = |words: String| {
            let words = text(words).font(k.ty.small).color(k.c.text_muted);
            words.wrap().w_full()
        };
        let picked = match s.asked.icon.as_deref() {
            None => i.t("ui-icon-hint"),
            Some("") => i.t("proj-icon-auto"),
            Some(path) => folder(path).to_string(),
        };
        let pick = Button::new(i.t("proj-icon-pick"))
            .on_press(|s: &mut State, tx: &mut Tx| project::pick_icon(s, tx));
        let auto = Button::new(i.t("proj-icon-auto"))
            .on_press(|s: &mut State| s.asked.icon = Some(String::new()));
        let icon = col()
            .w_full()
            .gap(SP_1)
            .child(
                text(i.t("proj-icon"))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(
                row()
                    .gap(SP_2)
                    .child(button(k, "project-icon-pick", pick).press_on_return())
                    .child(button(k, "project-icon-auto", auto).press_on_return()),
            )
            .child(small(picked).key("project-icon-picked"));
        let code = col()
            .w_full()
            .gap(SP_1)
            .child(field(k, &i.t("proj-code"), code, wrong))
            .child(small(i.t("proj-code-hint")));
        let name = field(k, &i.t("proj-name"), name, None);
        let form = col()
            .w_full()
            .gap(SP_3)
            .child(row().key("project-name").w_full().child(name))
            .child(row().key("project-code").w_full().child(code))
            .child(icon);
        d.width(DIALOG_PROJECT_W)
            .body_padded(true)
            .child(form)
            .footer(ends(s, k, "project", off, save))
            .focus_return(project::back_to(s))
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

fn group_dialog(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let save = |s: &mut State, tx: &mut Tx| project::save_group(s, tx.clock());
    let open = s.surface == Some(Surface::NameGroup);
    let title = i.t(if s.asked.group.is_some() {
        "grp-rename-title"
    } else {
        "grp-new-title"
    });
    dialog(k, layer, window, "name-group", &title, open, |d| {
        let wrong = project::name_refusal(s);
        let off = wrong.is_some();
        // An empty one was not typed yet: the button that is off says enough.
        let said = match wrong {
            Some(LayoutRefusal::NameTaken) => Some(i.t("why-name-taken")),
            Some(LayoutRefusal::NoSuchGroup) => Some(i.t("why-group-gone")),
            Some(LayoutRefusal::EmptyName) | None => None,
        };
        let name = TextInput::new(&s.asked.name)
            .autofocus()
            .select_all_on_focus(true)
            .on_edit(|s: &mut State| &mut s.asked.name)
            .on_submit(save);
        let name = field(k, &i.t("grp-name"), name, said);
        d.body_padded(true)
            .child(row().key("group-name").w_full().child(name))
            .footer(ends(s, k, "group", off, save))
            .focus_return(project::back_to(s))
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}
