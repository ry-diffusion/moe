//! What is drawn of a project that is on more than one machine (MOE-1609): what waits for a machine that is off, the form that asks for it, and
//! the choice of where its new conversations start. What they do is in `crate::twins`.

use moe_kit::board::part;
use moe_kit::button::{button, danger};
use moe_kit::containers::{ListRow, list_row};
use moe_kit::dialog::dialog;
use moe_kit::tree::{Of, TreeRow, tree_row};
use moe_kit::{LINE, SP_1, SP_2, Width, width};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, State as Look, TextArea};

use crate::app::{State, Surface};
use crate::connection;
use crate::held::Health;
use crate::project;
use crate::tree::project_name;
use crate::twins;

/// How tall the words may be before they scroll.
const LINES: usize = 8;

fn name_of(s: &State, n: usize) -> String {
    connection::names(s).get(n).cloned().unwrap_or_default()
}

fn says(s: &State, w: &twins::Wait) -> String {
    if w.failed {
        return s.i18n.t("waits-failed-short");
    }
    if w.is_going() {
        return s.i18n.t("waits-going");
    }
    let name = twins::machine_of(s, w);
    s.i18n.ta("waits-for", &[("name", name.into())])
}

/// One that waits, in the list: a press opens it again.
pub(super) fn line(s: &State, k: &Kit, id: u64) -> El {
    let Some(w) = s.twins.wait(id) else {
        return rune::el();
    };
    let first = w.words.lines().next().unwrap_or_default().to_string();
    let says = says(s, w);
    let look = TreeRow {
        said: format!("{}, {says}", w.words),
        calls: Some(says),
        ..TreeRow::new(Of::Waits, first)
    };
    let line = tree_row(
        k,
        "sessions",
        &format!("waits-{id}"),
        &look,
        None,
        None,
        vec![],
    );
    line.on_press(move |s: &mut State, _: &mut Tx| twins::look(s, id))
}

/// The same on a phone: on the page of this project, or on the one of all of them, where the ones of no project that is there are.
pub(super) fn part_of(s: &State, k: &Kit, project: Option<&str>) -> Option<El> {
    let all = match project {
        Some(of) => twins::waits_in(s, s.in_use(), of),
        None => twins::waits_alone(s),
    };
    let rows = all.into_iter().filter_map(|id| {
        let w = s.twins.wait(id)?;
        let row = ListRow {
            title: w.words.lines().next().unwrap_or_default().to_string(),
            detail: Some(says(s, w)),
            dot: Some(k.c.warning.fg),
            ..ListRow::default()
        };
        let row = list_row(k, "projects-waits", &format!("projects-waits-{id}"), row);
        Some(row.on_press(move |s: &mut State, _: &mut Tx| twins::look(s, id)))
    });
    let rows: Vec<El> = rows.collect();
    let rows = (!rows.is_empty()).then(|| col().w_full().gap(SP_1).children(rows))?;
    Some(part(k, "projects-waiting", s.i18n.t("waits-title"), [rows]))
}

pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    form(s, k, layer, window);
    runs_on(s, k, layer, window);
}

/// What the person wants from a machine that is not there: it waits for it, or starts on another one now.
fn form(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let Some(f) = s.twins.form.as_ref() else {
        return;
    };
    let waits = f.of.and_then(|of| s.twins.wait(of));
    let failed = waits.is_some_and(|w| w.failed);
    let machine = waits.map_or_else(|| name_of(s, f.n), |w| twins::machine_of(s, w));
    let of = s.machine(f.n).and_then(|m| m.grouped());
    let (name, project) = (
        ("name", machine.as_str().into()),
        ("project", project_name(&f.project, of).into()),
    );
    let (title, about) = if failed {
        ("waits-failed", "waits-failed-about")
    } else {
        ("waits-off", "waits-off-about")
    };
    let (title, about) = (
        i.ta(title, std::slice::from_ref(&name)),
        i.ta(about, &[name, project]),
    );
    let open = s.surface == Some(Surface::Waits);
    dialog(k, layer, window, "waits", &title, open, |d| {
        let off = f.words.text.trim().is_empty();
        let save = |s: &mut State, _: &mut Tx| twins::wait(s);
        let words = TextArea::new(&f.words)
            .label(i.t("waits-words"))
            .placeholder(i.t("waits-words"))
            .auto_grow(3, LINES)
            .width(None)
            .autofocus()
            .on_edit(|s: &mut State| &mut s.twins.words().words)
            .on_submit(save)
            .build(k)
            .key("waits-words")
            .w_full();
        let forget = f.of.map(|_| {
            let b = Button::new(i.t("waits-forget"));
            danger(k, "waits-forget", b.on_press(twins::forget))
        });
        let here = twins::instead(s, f).into_iter().map(|(n, path)| {
            let own = s.connections[n].open_host.is_some();
            let words = if own {
                i.t("waits-here")
            } else {
                i.ta("waits-on", &[("name", name_of(s, n).into())])
            };
            let b = Button::new(words)
                .variant(ButtonVariant::Ghost)
                .disabled(off);
            let go = move |s: &mut State, tx: &mut Tx| twins::start_on(s, tx, n, path.clone());
            button(k, &format!("waits-on-{n}"), b.on_press(go))
        });
        let wait = Button::new(i.t(if failed { "waits-again" } else { "waits-wait" }))
            .variant(ButtonVariant::Submit)
            .disabled(off)
            .on_press(save);
        let ends = forget.into_iter().chain(here);
        let ends = ends.chain([button(k, "waits-wait", wait)]);
        // Three of them side by side are wider than a phone.
        let ends = match width(k) {
            Width::Compact => col().w_full().children(ends.map(El::w_full)),
            _ => row().children(ends),
        };
        d.description(about)
            .body_padded(true)
            .child(words)
            .footer(ends.gap(SP_2))
            .close_label(i.t("act-close"))
            .on_close(|s: &mut State| {
                s.surface = None;
                s.twins.form = None;
            })
    });
}

/// Where the new conversations of the project start.
fn runs_on(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let open = s.surface == Some(Surface::RunsOn);
    let title = i.t("runs-on");
    dialog(k, layer, window, "runs-on", &title, open, |d| {
        let of = s.asked.project.clone().unwrap_or_default();
        let all = twins::places(s, s.in_use(), &of).into_iter();
        let rows = all.map(|(n, path, is)| {
            let off = s.health(n) != Health::On;
            let look = ListRow {
                title: name_of(s, n),
                detail: Some(if off {
                    i.t("machine-disconnected")
                } else {
                    path.clone()
                }),
                icon: Some(connection::mark(s, n)),
                selected: is,
                state: if off { Look::Disabled } else { Look::default() },
                ..ListRow::default()
            };
            let line = list_row(k, "runs-on", &format!("runs-on-{n}"), look);
            line.disabled(off)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.surface = None;
                    if !is {
                        twins::choose(s, tx.clock(), n, path.clone());
                    }
                })
        });
        let hint = text(i.t("runs-on-hint")).font(k.ty.small);
        d.description(project::name(s, &of))
            .body_padded(true)
            .body_scrollable(true)
            .child(col().w_full().gap(LINE).children(rows))
            .child(hint.color(k.c.text_muted).wrap().w_full().pt(SP_2))
            .focus_return(project::back_to(s))
            .close_label(i.t("act-close"))
            .on_close(|s: &mut State| s.surface = None)
    });
}
