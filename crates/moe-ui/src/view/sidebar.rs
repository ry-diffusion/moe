//! The sidebar: what can be done with the list, the tree of projects and sessions, and what stays when it is hidden.

use std::borrow::Cow;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use moe_core::code;
use moe_core::grade::GRADES;
use moe_kit::button::{quiet, quiet_icon};
use moe_kit::columns::side;
use moe_kit::controls::Tone;
use moe_kit::feedback::loading;
use moe_kit::motion::still;
use moe_kit::overview::At;
use moe_kit::tree::{
    Drop, Glyph, Of, Sign, Tile, TreeRow, caret_button, group_tile, off_hover, on_hover,
    project_mark, tree_note, tree_row, working_dot,
};
use moe_kit::{
    BAR_GAP, BAR_H, BAR_LEFT, GCOL_GAP, GCOL_RULE, GCOL_W, GLYPH_MD, IC_MD, IC_SM, LIGHTS_H, LINE,
    PROJECT_ICON, ROW_GAP, ROW_LIST, ROW_MAIN, SIDEBAR_W, SP_1, SP_2, SP_3, SP_4, Width, above,
    bar_h, code_pill, icons, roles, width,
};
use rune::{
    El, GrowthSpec, Key, KeyEvent, KeyPlatform, Mods, PayloadHover, ScrollSpec, Tx, col, el, icon,
    memo, row, text,
};
use rune_kit::{Button, IconButton, Kit};

use super::board::board_in;
use super::project::{branch_button, branch_of, more_button, more_of};
use super::session::{new_button, new_in, selection};
use super::{failure, going_name, mark_name, waiting, waiting_over};
use crate::actions;
use crate::app::{State, Surface};
use crate::columns::{Place, open_place};
use crate::commands::{account, action_button, action_menu};
use crate::files::Shelf;
use crate::held::Health;
use crate::load::{Load, LoadError};
use crate::model::{Event, Model, Patience, Read};
use crate::project;
use crate::session;
use crate::tree::{Filter, Going, Mark, Part, Row, Times, Tool, ViewId, drop_on, folder, unix_now};
use crate::views;

const FILTER: &str = "filter";
/// How much of the name of a machine a row has room for.
const MACHINE_NAME: usize = 14;
const TREE: &str = "sessions";

/// From the top: the window's bar, the search, the name of the list, the list and the person. The order, the parts and the measures are the
/// ones of `moe-ui` (`chrome.rs`, `sidebar.rs`, `sidebar_footer.rs`).
pub(super) fn sidebar(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    // In the place of the page there is nothing to hide or to go back to.
    let bar = if super::alone(s) {
        let name = text(s.i18n.t("nav-list")).font(k.ty.ui_medium);
        row()
            .h(bar_h(k))
            .pt(above(k))
            .px(SP_4)
            .items_center()
            .child(name.color(k.c.text_base))
            .child(el().grow(1.0))
    } else {
        controls(s, k, layer)
    };
    let bar = bar.w_full();
    let content = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(SP_2)
        .gap(SP_1)
        .child(
            row()
                .w_full()
                .px(SP_2)
                .gap(SP_2)
                .items_center()
                .children(find(s, k))
                .children(new_button(s, k, layer)),
        )
        .children(crate::connection::trouble(s, k))
        .child(name(s, k, layer))
        .child(list(s, k))
        .children(selection(s, k).map(|bar| row().w_full().px(SP_2).pb(SP_2).child(bar)));
    let foot = row()
        .w_full()
        .h(BAR_H)
        .px(SP_1)
        .gap(SP_1)
        .items_center()
        .child(row().grow(1.0).min_w(0.0).child(account(s, k, layer)));
    let whole = col();
    let whole = if super::alone(s) {
        whole.grow(1.0).min_w(0.0)
    } else {
        whole.w(SIDEBAR_W)
    };
    let whole = whole.key("sidebar").h_full();
    whole
        .child(bar)
        .child(content)
        .child(row().w_full().px(SP_2).child(foot))
}

/// Only a Mac has the window's own buttons over the column of the projects. Anywhere else the button that hides the list stands there, at the
/// corner, and not after an empty place (an iPad, card MOE-1366).
fn at_corner(k: &Kit) -> bool {
    !cfg!(target_os = "macos") && width(k) == Width::Expanded
}

/// With no list beside it the column is narrower than a Mac's three buttons in a row, which were over the page: there they stand in it.
pub(super) const fn lights_stand(alone: bool) -> bool {
    cfg!(target_os = "macos") && alone
}

/// The start of the window's bar: over the sidebar, or before the title when that is hidden. Then the search, which is in the sidebar, has a
/// button here.
pub(super) fn controls(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let hidden = super::alone(s);
    let search = hidden.then(|| action_button(s, k, "search", &icons::MAGNIFYING_GLASS));
    let new = hidden.then(|| new_button(s, k, layer)).flatten();
    let space = (!hidden).then(|| el().grow(1.0));
    row()
        .h(BAR_H)
        // The column, when it is there, is already under the window's own buttons.
        .pl(if lights_stand(hidden) {
            SP_2
        } else {
            (BAR_LEFT - GCOL_W).max(SP_2)
        })
        .pr(SP_2)
        .gap(BAR_GAP)
        .items_center()
        .window_drag()
        .children((!at_corner(k)).then(|| toggle(s, k)).flatten())
        .children(new)
        .children(search.flatten())
        .children(action_button(s, k, "nav-back", &icons::CARET_LEFT))
        .children(action_button(s, k, "nav-forward", &icons::CARET_RIGHT))
        .children(space)
}

fn toggle(s: &State, k: &Kit) -> Option<El> {
    action_button(s, k, "sidebar", &icons::SIDEBAR_SIMPLE)
}

/// The column of the projects at the left of the sidebar, under the window's bar: all of them, then each in the order of the list, with a rule
/// between its sections, and the way to add one. A press narrows the list to that project.
pub(super) fn rail(s: &State, k: &Kit, alone: bool) -> Option<El> {
    if width(k) == Width::Compact {
        return None;
    }
    let i = &s.i18n;
    let in_hub = crate::hub::is_open(s);
    let now = (!in_hub).then(|| s.model.focused());
    let home = Tile {
        name: i.t("gcol-all"),
        glyph: Glyph::Icon(&icons::HOUSE),
        on: now == Some(None),
        waits: None,
    };
    let mut tiles = vec![group_tile(k, "rail-home", home, |b| {
        b.on_press(|s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Focus(None));
            s.home = true;
        })
    })];
    if let Some(mark) = crate::hub::mark(s) {
        let hub = Tile {
            name: match mark.waits {
                0 => i.t("hub-name"),
                n => i.ta(
                    "ui-tab-waiting",
                    &[("name", i.t("hub-name").into()), ("n", n.into())],
                ),
            },
            glyph: Glyph::Icon(&icons::CHAT_CIRCLE),
            on: in_hub,
            waits: (mark.waits + mark.new > 0).then_some(mark.waits > 0),
        };
        tiles.push(group_tile(k, "rail-hub", hub, |b| {
            b.on_press(crate::hub::open)
        }));
    }
    let rule = || {
        el().w(GCOL_RULE)
            .h(LINE)
            .fill(k.c.border_muted)
            .a11y_hidden()
    };
    for (n, m) in s.machines() {
        let here = n == s.in_use();
        let has = |p: &moe_proto::ProjectsReply| p.projects.iter().any(|p| !m.is_away(p));
        if s.many() && m.grouped().is_some_and(has) {
            // Where the projects of each begin. Its name is in each of them.
            let mark = icon(crate::connection::mark(s, n), IC_SM).color(k.c.text_faint);
            tiles.push(rule());
            tiles.push(row().key(format!("rail-of-{n}")).child(mark.a11y_hidden()));
        }
        if let Some((id, mark)) = crate::hub::of(m).filter(|_| !here) {
            let name = crate::connection::at(s, n, i.t("hub-name"));
            let hub = Tile {
                name: match mark.waits {
                    0 => name,
                    n => i.ta("ui-tab-waiting", &[("name", name.into()), ("n", n.into())]),
                },
                glyph: Glyph::Icon(&icons::CHAT_CIRCLE),
                on: false,
                waits: (mark.waits + mark.new > 0).then_some(mark.waits > 0),
            };
            let id = id.to_string();
            tiles.push(group_tile(k, &key_in(s, n, "rail-hub"), hub, |b| {
                b.on_press(move |s: &mut State, tx: &mut Tx| {
                    (s.home, s.list, s.surface) = (false, false, None);
                    s.open_at(tx.clock(), n, id.clone());
                })
            }));
        }
        let projects = m.grouped();
        let layout = projects.and_then(|p| p.layout.clone()).unwrap_or_default();
        let listed = projects.map(|p| p.projects.as_slice()).unwrap_or_default();
        let sections = layout.sections(listed).into_iter();
        let sections = sections.filter(|s| !s.projects.is_empty()).enumerate();
        let paths = sections.flat_map(|(i, s)| {
            let all = s.projects.into_iter().enumerate();
            all.map(move |(at, path)| (at == 0, i == 0, path))
        });
        // One that is on more machines has one mark, where its conversations start.
        for (starts, first, path) in paths.filter(|p| !m.is_away(&p.2)) {
            // The mark of the machine has one over it already.
            if starts && !(first && s.many()) {
                tiles.push(rule());
            }
            let (waits, works) = crate::twins::counts(s, n, &path);
            let works = works > 0;
            let name = crate::tree::project_name(&path, projects);
            let name = crate::connection::at(s, n, name);
            let tile = Tile {
                name: match waits {
                    0 => name,
                    n => i.ta("ui-tab-waiting", &[("name", name.into()), ("n", n.into())]),
                },
                glyph: Glyph::Project(folder(&path), logo_in(s, m, &path)),
                on: now.is_some() && crate::twins::is_focused(s, n, &path),
                waits: (waits > 0 || works).then_some(waits > 0),
            };
            let key = key_in(s, n, &format!("rail-{path}"));
            let of = crate::tree::project_key(&path);
            let (to, beside, middle) = (path.clone(), path.clone(), path.clone());
            tiles.push(group_tile(k, &key, tile, |b| {
                b.on_press(move |s: &mut State, tx: &mut Tx| {
                    s.take_up(tx.clock(), n);
                    crate::kept::go(s, tx, &to);
                })
                .on_press_with(Mods::CMD, move |s: &mut State, tx: &mut Tx| {
                    s.take_up(tx.clock(), n);
                    project_aside(s, tx, &beside);
                })
                .on_middle_press(move |s: &mut State, tx: &mut Tx| {
                    s.take_up(tx.clock(), n);
                    project_aside(s, tx, &middle);
                })
                .on_secondary_press(move |s: &mut State, at, tx: &mut Tx| {
                    s.take_up(tx.clock(), n);
                    project::ask(s, &of, Some((at.x, at.y)));
                })
            }));
        }
    }
    if let Some(a) = actions::find("project-add").filter(|a| a.blocked(s).is_none()) {
        let add = Tile {
            name: a.name(i),
            glyph: Glyph::Icon(&icons::PLUS),
            on: false,
            waits: None,
        };
        tiles.push(rule());
        tiles.push(group_tile(k, "rail-add", add, |b| {
            b.on_press(|s: &mut State, tx: &mut Tx| {
                s.from_keys = false;
                a.press(s, tx);
            })
        }));
    }
    let inner = col()
        .key("rail-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(SP_2)
        .gap(GCOL_GAP)
        .items_center()
        .scroll(ScrollSpec::default())
        .children(tiles);
    Some(
        col()
            .key("rail")
            .w(GCOL_W)
            .h_full()
            .min_h(0.0)
            .child(
                row()
                    .w_full()
                    .h(if lights_stand(alone) { LIGHTS_H } else { BAR_H })
                    .center()
                    .window_drag()
                    .children(at_corner(k).then(|| toggle(s, k)).flatten()),
            )
            .child(inner),
    )
}

/// The search, where the current interface has its field.
fn find(s: &State, k: &Kit) -> Option<El> {
    let a = actions::find("search")?;
    let name = a.name(&s.i18n);
    let mut keys = a.keycaps(KeyPlatform::current()).concat();
    if width(k) == Width::Compact {
        keys.clear();
    }
    // The keys of some systems are long: the bar says the short word, and its name the whole.
    let (label, small, faint) = (s.i18n.t("nav-search"), k.ty.small, k.c.text_faint);
    let look = Button::new(name)
        .label_with(move |font, ink| {
            let glass = icon(&icons::MAGNIFYING_GLASS, IC_MD).color(ink);
            let words = text(label).font(font).color(faint).truncate();
            row()
                .grow(1.0)
                .min_w(0.0)
                .gap(SP_2)
                .items_center()
                .child(row().size(GLYPH_MD, GLYPH_MD).center().child(glass))
                .child(words.grow(1.0).shrink())
                .child(text(keys).font(small).color(faint))
        })
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press(s, tx);
        });
    let line = quiet(k, a.path.last()?, look);
    // The search bar of Material: a filled pill.
    let line = line.grow(1.0).shrink().min_w(0.0).h(ROW_MAIN).px(SP_2);
    Some(line.fill(roles(k).container_highest))
}

/// The name of the list, which opens the choice of what it shows, and how many are at work.
fn name(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let i = &s.i18n;
    let of = s.model.focused();
    let mut words = match of {
        None => i.t("projects"),
        Some(path) => crate::connection::at(s, s.in_use(), project::name(s, path)),
    };
    let mark = of.map(|p| project_mark(k, folder(p), logo_of(s, p), PROJECT_ICON));
    let only = match s.model.filter {
        Filter::All => None,
        Filter::Waiting => Some("ui-only-waiting"),
        Filter::Running => Some("ui-only-running"),
        Filter::Idle => Some("ui-only-idle"),
        Filter::Archived => Some("ui-only-archived"),
    };
    if let Some(only) = only {
        words = format!("{words} · {}", i.t(only));
    }
    let title = text(words)
        .font(if of.is_some() {
            k.ty.ui_medium
        } else {
            k.ty.text_small
        })
        .color(if of.is_some() {
            k.c.text_base
        } else {
            k.c.text_muted
        })
        .truncate()
        .shrink()
        .px(SP_1);
    let set = of.map(|path| {
        let (of, name) = (path.to_string(), i.t("project-set-up"));
        let look = IconButton::new(&icons::GEAR_SIX)
            .label(name.clone())
            .on_press(move |s: &mut State, tx: &mut Tx| crate::board::set_up(s, tx.clock(), &of));
        let look = quiet_icon(k, "project-set-up", look);
        look.size(GLYPH_MD, GLYPH_MD).help(name)
    });
    let filter = IconButton::new(&icons::DOTS_THREE)
        .label(i.t("ui-filter"))
        .on_press(|s: &mut State| s.toggle(Surface::Filter));
    let filter = quiet_icon(k, FILTER, filter)
        .size(GLYPH_MD, GLYPH_MD)
        .help(i.t("ui-filter"));
    let works: usize = match is_of_all(s) {
        true => {
            let all = s.machines().into_iter();
            let all = all.flat_map(|(_, m)| m.in_projects());
            all.map(|g| g.works.len()).sum()
        }
        false => of.map_or(0, |of| s.model.glance(of).works.len()),
    };
    let at_work = (works > 0).then(|| {
        let words = i.ta("sb-running", &[("n", works.into())]);
        let words = text(words).font(k.ty.small).color(k.c.text_faint).nowrap();
        row()
            .gap(SP_1)
            .items_center()
            .child(working_dot(k))
            .child(words)
    });
    // Of one project the line says it, with what waits for the person.
    let one = of.filter(|_| !s.overview.off && !is_of_all(s));
    let at_work = at_work.filter(|_| one.is_none());
    let line = one.and_then(|of| super::overview::line(s, k, of, At::List));
    let line = line.map(|line| {
        let line = row().w_full().px(SP_2 + SP_1).pb(SP_1).child(line);
        line.key("list-overview")
    });
    // The button has a space of its own around the words, so they start where the rows do.
    let name = row()
        .w_full()
        .pl(SP_2 + SP_1)
        .pr(SP_2 + SP_2)
        .pt(SP_2)
        .pb(SP_1)
        .items_center()
        .children(mark)
        .child(title)
        .child(el().grow(1.0))
        .children(at_work)
        .child(action_menu(s, k, layer, Surface::Filter, FILTER, filter))
        .children(set)
        // The bar of a phone is over the conversation only, and this list is its page of the project.
        .children(
            (width(k) == Width::Compact)
                .then(|| super::team::turn(s, k))
                .flatten(),
        );
    col().w_full().child(name).children(line)
}

/// The tree, or why there is none yet. What is already shown stays under any trouble with a newer answer.
fn list(s: &State, k: &Kit) -> El {
    let (sessions, projects) = (&s.model.sessions, &s.model.projects);
    let area = col().w_full().grow(1.0).min_h(0.0);
    let wait = |area: El, read: Read| {
        let words = match read {
            Read::Projects => ("projects-waiting", "ui-wait-projects"),
            _ => ("sessions-waiting", "ui-wait-sessions"),
        };
        area.child(waiting_over(s, k, words.0, words.1, read))
    };
    // Each machine says by its name what is with it, and one that did not answer does not hide the others.
    let some = s
        .machines()
        .iter()
        .any(|(_, m)| m.sessions.load.shown().is_some());
    if is_of_all(s) && some {
        let slow = sessions.load.waiting_for().is_some() && sessions.patience == Patience::Slow;
        let area = if slow {
            wait(area, Read::Sessions)
        } else {
            area
        };
        let failed = |load: &Option<LoadError>, key, words, read| {
            let error = load.as_ref().filter(|e| **e != LoadError::Offline)?;
            Some(failure(s, k, key, words, error, read))
        };
        let of = (
            sessions.load.error().cloned(),
            projects.load.error().cloned(),
        );
        let (list, groups) = (
            ("sessions-failed", "ui-failed-sessions"),
            ("projects-failed", "ui-failed-projects"),
        );
        return area
            .children(failed(&of.0, list.0, list.1, Read::Sessions))
            .children(failed(&of.1, groups.0, groups.1, Read::Projects))
            .child(all_rows(s, k));
    }
    if sessions.load.shown().is_none() {
        return match &sessions.load {
            Load::Failed {
                error: LoadError::Offline,
                ..
            } => area.child(loading_list(&still(k))),
            Load::Failed { error, .. } => area.child(failure(
                s,
                k,
                "sessions-failed",
                "ui-failed-sessions",
                error,
                Read::Sessions,
            )),
            _ if sessions.patience == Patience::Slow => {
                let (key, words) = ("sessions-waiting", "ui-wait-sessions");
                area.child(waiting(s, k, key, words, Read::Sessions))
            }
            _ => area.child(loading_list(k)),
        };
    }
    // The sessions without their projects would be drawn twice, each time in another place.
    if matches!(projects.load, Load::Idle | Load::Loading { .. })
        && projects.patience != Patience::Slow
    {
        return area.child(loading_list(k));
    }
    let slow = |waits: bool, patience| waits && patience == Patience::Slow;
    let area = if slow(sessions.load.waiting_for().is_some(), sessions.patience) {
        wait(area, Read::Sessions)
    } else if slow(projects.load.waiting_for().is_some(), projects.patience) {
        wait(area, Read::Projects)
    } else {
        area
    };
    let trouble = |load: Option<&LoadError>, key, words, read| {
        let error = load.filter(|e| **e != LoadError::Offline)?;
        Some(failure(s, k, key, words, error, read))
    };
    area.children(trouble(
        sessions.load.error(),
        "sessions-failed",
        "ui-failed-sessions",
        Read::Sessions,
    ))
    .children(trouble(
        projects.load.error(),
        "projects-failed",
        "ui-failed-projects",
        Read::Projects,
    ))
    .child(rows(s, k))
}

/// A line of the list: the name of a machine, a row of it, or a conversation of it that is under the row its project has in the list of another.
#[derive(Clone)]
enum Line {
    Machine(usize),
    Row(usize, usize),
    Under(usize, String, usize),
    /// What waits for its machine to start, by its own number.
    Waits(u64),
}

/// The key of a row of this machine. Two of them may have the same folder, so the ones that are held say whose the row is.
pub(crate) fn key_in(s: &State, n: usize, key: &str) -> String {
    if n == s.in_use() {
        key.into()
    } else {
        format!("m{n}-{key}")
    }
}

/// What is under a project besides its rows on this machine: what waits to start in it, and its conversations on the others.
fn under(s: &State, n: usize, project: &str) -> Vec<Line> {
    let waits = crate::twins::waits_in(s, n, project);
    let waits = waits.into_iter().map(Line::Waits);
    let others = crate::twins::places(s, n, project).into_iter();
    let others = others
        .filter(|(of, ..)| *of != n)
        .flat_map(|(of, path, _)| {
            let talks = s.machine(of).and_then(|m| m.talks.get(&path));
            let count = talks.map_or(0, |t| t.1.len());
            (0..count).map(move |at| Line::Under(of, path.clone(), at))
        });
    waits.chain(others).collect()
}

/// The rows of a machine, with what each open project has on the others at its end.
fn lines_of(s: &State, n: usize, m: &Model) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut more: Vec<Line> = Vec::new();
    for (at, row) in m.rows.iter().enumerate() {
        if matches!(row, Row::Project { .. } | Row::Section { .. }) {
            lines.append(&mut more);
        }
        // There is something in it after all.
        if !(matches!(row, Row::Nothing { .. }) && !more.is_empty()) {
            lines.push(Line::Row(n, at));
        }
        match row {
            Row::Project {
                path,
                folded: false,
                ..
            } => more = under(s, n, path),
            // In the list of one project they are with its conversations.
            Row::Part {
                part: Part::Talks,
                folded: true,
                ..
            } => more.clear(),
            _ => {}
        }
    }
    lines.extend(more);
    // A filter that finds nothing on this machine may find it on another.
    if let Some(of) = m.focused().filter(|_| n == s.in_use() && m.rows.is_empty()) {
        lines = under(s, n, of);
    }
    lines
}

/// What is on every machine, each under its name. The order does not change with the one in use.
fn all_rows(s: &State, k: &Kit) -> El {
    let (mut lines, mut version) = (Vec::new(), DefaultHasher::new());
    for (n, m) in s.machines() {
        lines.push(Line::Machine(n));
        lines.extend(lines_of(s, n, m));
        if n == 0 {
            let alone = crate::twins::waits_alone(s);
            lines.extend(alone.into_iter().map(Line::Waits));
        }
        (n, m.rows_rev, m.rows.len(), machine_says(s, n)).hash(&mut version);
    }
    listed(s, k, lines, version)
}

fn listed(s: &State, k: &Kit, lines: Vec<Line>, mut version: DefaultHasher) -> El {
    for w in &s.twins.waits {
        (w.id, &w.words, w.failed, w.is_going()).hash(&mut version);
    }
    lines.len().hash(&mut version);
    let here = (
        s.in_use(),
        crate::panel::page(s).map(crate::panel::slug),
        crate::panel::covered(s),
    );
    here.hash(&mut version);
    let open = s.model.open.as_deref().map(crate::tree::session_key);
    let (kit, lines) = (k.clone(), Rc::new(lines));
    let (count, keys) = (lines.len(), lines.clone());
    let of = |s: &State, line: &Line| {
        let (n, row) = match line {
            Line::Row(n, at) => (*n, s.machine(*n)?.rows.get(*at)?),
            Line::Under(n, project, at) => (*n, s.machine(*n)?.talks.get(project)?.1.get(*at)?),
            Line::Machine(_) | Line::Waits(_) => return None,
        };
        Some((n, row.clone()))
    };
    let key = move |s: &State, i: usize| match &keys[i] {
        Line::Machine(n) => format!("machine-{n}"),
        Line::Waits(at) => format!("waits-{at}"),
        line => of(s, line).map_or_else(String::new, |(n, r)| key_in(s, n, &r.key())),
    };
    let list = col()
        .w_full()
        .gap(ROW_GAP)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_LIST,
            move |s: &State, i| Cow::Owned(key(s, i)),
            move |s: &State, i| match &lines[i] {
                Line::Machine(n) => machine_line(s, &kit, *n),
                Line::Waits(at) => super::twins::line(s, &kit, *at),
                line => match of(s, line) {
                    Some((n, row)) if n == s.in_use() => tree_line(s, &kit, &row),
                    Some((n, row)) => far_line(s, &kit, n, &row),
                    None => el(),
                },
            },
        )
        .virtual_rows_version(version.finish())
        .virtual_selected_row(open.as_deref());
    tree(s, list)
}

/// What is said beside the name of a machine: that it is not there, or that it is on its way.
fn machine_says(s: &State, n: usize) -> Option<&'static str> {
    let m = s.machine(n)?;
    match s.health(n) {
        Health::Off => Some("machine-disconnected"),
        Health::Connecting => Some("machine-connecting"),
        Health::On if m.sessions.load.shown().is_some() => None,
        Health::On if m.sessions.load.error().is_some() => Some("machine-list-failed"),
        Health::On => Some("machine-connecting"),
    }
}

/// The name of a machine, over what is on it. A press puts it in use, and the way out of its trouble is there then.
fn machine_line(s: &State, k: &Kit, n: usize) -> El {
    let name = crate::connection::names(s).get(n).cloned();
    let name = name.unwrap_or_default();
    let says = machine_says(s, n).map(|id| s.i18n.t(id));
    let mark = crate::connection::mark(s, n);
    let off = s.health(n) == Health::Off;
    let ink = if off { k.c.text_faint } else { k.c.text_muted };
    let key = format!("machine-{n}");
    let said = says
        .iter()
        .fold(name.clone(), |all, w| format!("{all}, {w}"));
    let words = text(name).font(k.ty.ui_medium).color(ink).truncate();
    let says = says.map(|w| text(w).font(k.ty.small).color(k.c.text_faint).nowrap());
    let line = row()
        .key(key)
        .role("treeitem")
        .label(said)
        .w_full()
        .h(ROW_MAIN)
        .px(SP_2)
        .gap(SP_2)
        .items_center()
        .focusable(true)
        .child(icon(mark, IC_MD).color(ink).a11y_hidden())
        .child(words.grow(1.0).shrink().min_w(0.0))
        .children(says)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.take_up(tx.clock(), n);
        });
    col().w_full().pt(SP_2).child(line)
}

/// A row of a machine that is not in use: the same look, without what only the one in use can do. A press puts its machine in use.
fn far_line(s: &State, k: &Kit, n: usize, line: &Row) -> El {
    let Some(m) = s.machine(n) else { return el() };
    let said = match line {
        Row::Session { times, .. } | Row::Project { times, .. } => clock(*times, unix_now()),
        _ => Default::default(),
    };
    let logo = match line {
        Row::Project { path, .. } => logo_in(s, m, path),
        _ => None,
    };
    let key = key_in(s, n, &line.key());
    let theme = (k.dark, s.feel, s.reduce_motion, s.i18n.lang.code());
    memo(
        format!("memo-{key}"),
        (line, said.clone(), logo.is_some(), theme),
        || {
            built();
            let drawn = draw(
                s,
                k,
                line,
                Some(n),
                (false, false),
                false,
                None,
                &said,
                logo,
            );
            match line {
                Row::Section { .. } | Row::Part { .. } => col().w_full().pt(SP_2).child(drawn),
                _ => drawn,
            }
        },
    )
}

/// What a row of a machine that is not in use does.
fn wired_far(e: El, line: &Row, n: usize) -> El {
    let key = line.key();
    let (folds, asked) = (key.clone(), key.clone());
    let e = e
        // What the menu moves and closes is of the one in use.
        .on_focus_change(|s: &mut State, there, _: &mut Tx| {
            if there {
                s.at_row = None;
            }
        })
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods.cmd || ev.mods.alt || ev.mods.shift || ev.mods.ctrl {
                return false;
            }
            let row = s
                .machine(n)
                .and_then(|m| m.rows.iter().find(|r| r.key() == folds));
            let turns = matches!(
                (&ev.key, row.and_then(Row::folded)),
                (Key::Left, Some(false)) | (Key::Right, Some(true))
            );
            if turns {
                s.send_to(tx.clock(), n, Event::Fold(folds.clone()));
            }
            turns
        });
    let to_row = move |tx: &mut Tx, key: &str| tx.focus(key.to_string(), false);
    match line {
        Row::Session { id, .. } => {
            let (id, of) = (id.clone(), id.clone());
            e.on_secondary_press(move |s: &mut State, at, tx: &mut Tx| {
                s.take_up(tx.clock(), n);
                s.at_row = Some(asked.clone());
                crate::session::ask(s, &of, (at.x, at.y));
            })
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.open_at(tx.clock(), n, id.clone());
                s.anchor = Some(id.clone());
                to_row(tx, &key);
            })
        }
        Row::Project { path, .. } => {
            let path = path.clone();
            e.on_secondary_press(move |s: &mut State, at, tx: &mut Tx| {
                s.take_up(tx.clock(), n);
                project::ask(s, &asked, Some((at.x, at.y)));
            })
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if s.machine(n).is_some_and(|m| m.lists(&path)) {
                    s.take_up(tx.clock(), n);
                    crate::settings::form::close(s);
                    project::open(s, tx.clock(), &path);
                    to_row(tx, &key);
                } else {
                    s.send_to(tx.clock(), n, Event::Fold(key.clone()));
                }
            })
        }
        Row::View { id, .. } => {
            let id = *id;
            e.on_press(move |s: &mut State, tx: &mut Tx| {
                s.take_up(tx.clock(), n);
                views::show(s, tx.clock(), id);
            })
        }
        _ => e.on_press(move |s: &mut State, tx: &mut Tx| {
            s.send_to(tx.clock(), n, Event::Fold(key.clone()));
        }),
    }
}

fn tree(s: &State, list: El) -> El {
    col()
        .key(TREE)
        .role("tree")
        .label(s.i18n.t("ui-sessions"))
        .focus_group()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_2)
        .pb(SP_3)
        .scroll(ScrollSpec::default())
        .child(list)
}

/// The list is of every machine: there are others, and it is not of one project.
fn is_of_all(s: &State) -> bool {
    s.many() && s.model.focused().is_none()
}

fn rows(s: &State, k: &Kit) -> El {
    // It has conversations on another machine too, or one that waits.
    let here = s.in_use();
    let one = s.model.focused();
    if one.is_some_and(|of| !under(s, here, of).is_empty()) {
        let mut version = DefaultHasher::new();
        for (n, m) in s.machines() {
            (n, m.rows_rev).hash(&mut version);
        }
        return listed(s, k, lines_of(s, here, &s.model), version);
    }
    let rows = s.model.rows.clone();
    if rows.is_empty() {
        let id = match s.model.filter {
            Filter::All => "set-connect-sessions-none",
            Filter::Waiting => "ui-waiting-none",
            _ => "ui-filter-none",
        };
        let words = text(s.i18n.t(id)).font(k.ty.text_small);
        let words = words.color(k.c.text_faint).wrap().w_full();
        let place = row().key("sessions-empty").w_full();
        return place.px(SP_2 + SP_3).py(SP_2).child(words);
    }
    let open = s.model.open.as_deref().map(crate::tree::session_key);
    let kit = k.clone();
    let count = rows.len();
    let keys = rows.clone();
    let list = col()
        .w_full()
        .gap(ROW_GAP)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_LIST,
            move |_: &State, i| Cow::Owned(keys[i].key()),
            move |s: &State, i| tree_line(s, &kit, &rows[i]),
        )
        .virtual_rows_version((
            s.model.rows_rev,
            crate::panel::page(s).map(crate::panel::slug),
            crate::panel::covered(s),
        ))
        .virtual_selected_row(open.as_deref());
    tree(s, list)
}

/// One row. It is built again only when something in it changes: `memo` compares what it is made of.
fn tree_line(s: &State, k: &Kit, line: &Row) -> El {
    let key = line.key();
    let (saving, drop) = (
        s.model
            .saving(&key)
            .is_some_and(|p| p.patience != Patience::Quiet),
        s.drop.as_ref().filter(|d| d.0 == key).map(|d| d.1),
    );
    // The row of a project is its orchestrator, so it is the open one with it.
    let shows = match line {
        Row::Session { id, .. } => Some(id),
        Row::Project { orchestrator, .. } => orchestrator.as_ref(),
        _ => None,
    };
    let branch = match line {
        Row::Project { path, .. } => branch_of(s, path),
        _ => None,
    };
    // Said here, so a row is drawn again when the words for its time change.
    let said = match line {
        Row::Session { times, .. } | Row::Project { times, .. } => clock(*times, unix_now()),
        _ => Default::default(),
    };
    let over = match line {
        Row::Project { path, .. } => s.over.as_ref() == Some(path),
        _ => false,
    };
    let logo = match line {
        Row::Project { path, .. } => logo_of(s, path),
        _ => None,
    };
    let look = (
        line,
        // A page of the project is over the conversation, and has a row of its own.
        shows.is_some()
            && s.model.open.as_ref() == shows
            && crate::panel::page(s).is_none()
            && !crate::panel::covered(s),
        saving,
        drop,
        matches!(line, Row::Session { id, .. } if s.picked.contains(id)),
        // The "+" of a project is off while a conversation starts.
        matches!(line, Row::Project { .. })
            && actions::find("session-new").is_some_and(|a| a.blocked(s).is_some()),
        more_of(s, line).is_some_and(|m| m.2),
        branch,
        said.clone(),
        over,
        logo.is_some(),
        match line {
            Row::Tool { tool, .. } => shows_tool(s, *tool),
            Row::View { id, .. } => shows_view(s, *id),
            Row::AllResults { .. } => s.views.page && s.views.results && !s.views.inside(),
            _ => false,
        },
    );
    let (open_here, picked) = (look.1 || look.11, look.4);
    let alone = s.model.focused().is_some();
    let theme = (k.dark, s.feel, s.reduce_motion, s.i18n.lang.code(), alone);
    memo(format!("memo-{key}"), (look, theme), || {
        built();
        let here = (open_here, picked);
        let drawn = draw(s, k, line, None, here, saving, drop, &said, logo);
        match line {
            Row::Section { .. } | Row::Part { .. } => col().w_full().pt(SP_2).child(drawn),
            _ => drawn,
        }
    })
}

pub(super) fn tool_name(s: &State, tool: Tool) -> String {
    match tool {
        Tool::Inbox => s.i18n.t("inbox"),
        Tool::Board => s.i18n.t("board-title"),
        Tool::Shelf(shelf) => s.i18n.t(&format!("shelf-{}", shelf.slug())),
        Tool::Pane(pane) => {
            let name = crate::panel::about_pane(pane).map(|a| a.0.name(&s.i18n));
            name.unwrap_or_default()
        }
    }
}

pub(super) fn tool_icon(tool: Tool) -> &'static str {
    match tool {
        Tool::Inbox => "archive",
        Tool::Board => "check-circle",
        Tool::Shelf(Shelf::Overview) => "eye",
        Tool::Shelf(Shelf::Source) => "code",
        Tool::Shelf(Shelf::Symbols) => "graph",
        Tool::Shelf(Shelf::Skills) => "lightning",
        Tool::Shelf(Shelf::Servers) => "wrench",
        Tool::Shelf(Shelf::Decisions) => "bookmark-simple",
        Tool::Shelf(Shelf::Logbook) => "clock",
        Tool::Shelf(Shelf::Machines) => "arrows-left-right",
        Tool::Pane(pane) => {
            let icon = crate::panel::about_pane(pane).map(|a| a.1);
            let mut all = icons::ALL.iter();
            let of = all.find(|(_, i)| icon.is_some_and(|icon| std::ptr::eq(*i, icon)));
            of.map_or("file-text", |(name, _)| name)
        }
    }
}

/// Whether what this row goes to is on screen.
pub(super) fn shows_tool(s: &State, tool: Tool) -> bool {
    match tool {
        Tool::Inbox => s.inbox,
        Tool::Board => {
            s.model.board.is_some() && !s.inbox && !s.views.page && s.files.shelf.is_none()
        }
        Tool::Shelf(shelf) => s.files.shelf == Some(shelf),
        Tool::Pane(pane) => crate::panel::is_visible(s, pane),
    }
}

fn shows_view(s: &State, id: ViewId) -> bool {
    let v = &s.views;
    v.page
        && match id {
            ViewId::Live(no) => v.open == Some(no),
            ViewId::Saved(id) => v.saved.as_ref().is_some_and(|v| v.id == id),
        }
}

/// Goes to a place of this project. A pane is beside a conversation: without one on screen, the orchestrator comes first.
pub(crate) fn go_to(s: &mut State, tx: &mut Tx, tool: Tool, project: &str) {
    let views = std::mem::take(&mut s.views.page);
    match tool {
        Tool::Inbox => {
            crate::board::leave(s);
            crate::settings::form::close(s);
            s.files.shelf = None;
            s.inbox = !s.inbox;
            s.home = false;
        }
        Tool::Shelf(shelf) => crate::files::open(s, tx.clock(), shelf),
        Tool::Board if views || s.inbox || s.files.shelf.is_some() => {
            crate::board::open(s, tx.clock(), project.into())
        }
        // Its card is over it.
        Tool::Board if s.model.board.is_some() && crate::board::leave(s) => {}
        Tool::Board if s.model.board.is_some() => {
            s.send(tx.clock(), Event::Back);
        }
        Tool::Board => crate::board::open(s, tx.clock(), project.into()),
        Tool::Pane(pane) => {
            let talk = project::orchestrator(s, project).map(|i| i.session_id.clone());
            let tab = s.model.tab_key().map(String::from);
            let there = |id: &String| s.model.columns.has(id) && tab.as_ref() != Some(id);
            let away = views || s.model.open.is_none() || crate::panel::covered(s);
            // Its conversation is in another tab and stays there: this one shows the page.
            if let Some(id) = talk.filter(there).filter(|_| away) {
                s.send(tx.clock(), Event::About(id));
                s.files.shelf = None;
                crate::panel::show(s, pane);
            } else if away {
                project::open(s, tx.clock(), project);
                crate::panel::show(s, pane);
            } else {
                crate::panel::toggle(s, pane);
            }
        }
    }
}

/// How long ago something happened in a row, and when its usage limit ends, as words.
type Said = (Option<String>, Option<String>);

fn clock(times: Times, now: i64) -> Said {
    let ago = times
        .last
        .map(|at| moe_core::text::elapsed(u64::try_from(now - at).unwrap_or(0)));
    let reset = times
        .asleep_until
        .filter(|&until| until > now)
        .map(|until| moe_core::sleep::clock(until, None));
    (ago, reset)
}

/// The logo of a project, once it was read and decoded.
pub(super) fn logo_of<'a>(s: &'a State, path: &str) -> Option<&'a rune::Image> {
    logo_in(s, &s.model, path)
}

/// The same of a project of this machine.
pub(super) fn logo_in<'a>(s: &'a State, m: &Model, path: &str) -> Option<&'a rune::Image> {
    let sha = m.grouped()?.icons.get(path)?;
    let image = s.images.get(&crate::talk::Picture::Content(sha.clone()))?;
    image.is_ready().then_some(image)
}

/// The file of the icon of a pane.
fn sign_of(mark: Mark) -> Option<Sign> {
    match mark {
        Mark::Quiet => None,
        Mark::Finished => Some(Sign::Check),
        Mark::Working => Some(Sign::Working),
        Mark::Waiting => Some(Sign::Dot(Tone::Warning)),
    }
}

/// `far`: the machine it is of, when that is not the one in use.
#[expect(
    clippy::too_many_arguments,
    reason = "what a row is drawn from, each of them once"
)]
fn draw(
    s: &State,
    k: &Kit,
    line: &Row,
    far: Option<usize>,
    (selected, picked): (bool, bool),
    saving: bool,
    drop: Option<Drop>,
    (ago, reset): &Said,
    logo: Option<&rune::Image>,
) -> El {
    let i = &s.i18n;
    let key = line.key();
    // An open row leaves its sign to the ones under it.
    let shut = |folded: &bool, mark: &Mark| sign_of(*mark).filter(|_| *folded);
    let in_words = |mark: Mark| (mark != Mark::Quiet).then(|| mark_name(s, mark));
    let (mut end, mut fold) = (Vec::new(), None);
    let mut said = Vec::new();
    let mut look = match line {
        Row::Part { part, project, .. } => {
            let words = match part {
                Part::Code => "side-code",
                Part::Docs => "side-docs",
                Part::Views => "view-title",
                Part::Results => "results-title",
                Part::Talks => "side-talks",
            };
            if *part == Part::Talks {
                end.extend(new_in(s, k, project));
            }
            if *part == Part::Views {
                let plus = IconButton::new(&icons::PLUS)
                    .label(i.t("view-new"))
                    .on_press(|s: &mut State, tx: &mut Tx| views::new(s, tx));
                let plus = quiet_icon(k, "view-new-in", plus).size(GLYPH_MD, GLYPH_MD);
                end.push(plus.focus_group_item(false).help(i.t("view-new")));
            }
            TreeRow::new(Of::Section, i.t(words))
        }
        Row::Tool { tool, waits, .. } => {
            let (words, icon) = (tool_name(s, *tool), tool_icon(*tool));
            TreeRow {
                calls: (*waits > 0).then(|| waits.to_string()),
                ..TreeRow::new(Of::Place(icon), words)
            }
        }
        Row::View {
            id,
            title,
            app,
            works,
            failed,
            ..
        } => {
            let icon = match id {
                ViewId::Live(_) if *app => "package",
                ViewId::Live(_) => "globe-simple",
                ViewId::Saved(..) => "list-checks",
            };
            let sign = match (works, failed) {
                (true, _) => Some((Sign::Working, "view-agent")),
                (_, true) => Some((Sign::Dot(Tone::Danger), "view-step-failed")),
                _ => None,
            };
            said.extend(sign.as_ref().map(|(_, words)| i.t(words)));
            TreeRow {
                sign: sign.map(|s| s.0),
                ..TreeRow::new(Of::Place(icon), title.clone())
            }
        }
        Row::AllResults { count, .. } => {
            let words = i.ta("view-all-of", &[("n", (*count).into())]);
            TreeRow::new(Of::More, words)
        }
        Row::Section {
            slot,
            name,
            count,
            folded,
            mark,
        } => {
            let title = name.clone().unwrap_or_else(|| {
                i.t(match slot {
                    Some(moe_proto::Slot::Pinned) => "ui-pinned",
                    Some(_) => "ui-ungrouped",
                    None => "ui-elsewhere",
                })
            });
            said.extend(in_words(*mark));
            end.extend(far.is_none().then(|| more_button(s, k, line)).flatten());
            TreeRow {
                sign: shut(folded, mark),
                note: (*folded && *count > 0).then(|| count.to_string()),
                ..TreeRow::new(Of::Section, title)
            }
        }
        Row::Project {
            path,
            name,
            code,
            folded,
            mark,
            own,
            times,
            alone,
            ..
        } => {
            said.extend(in_words(*mark));
            said.extend(code.clone());
            let branch = branch_of(s, path).filter(|_| far.is_none());
            said.extend(branch.map(String::from));
            // Close to the buttons.
            let branch = branch.map(|b| on_hover(branch_button(s, k, path, b)).mr(-SP_2));
            let ways = far.is_none().then(|| {
                [
                    board_in(s, k, path).map(on_hover),
                    new_in(s, k, path).map(on_hover),
                ]
            });
            let ways = ways.into_iter().flatten().flatten();
            let ways = row().items_center().children(ways);
            let more = far.is_none().then(|| more_button(s, k, line)).flatten();
            let over = far.is_none() && s.over.as_ref() == Some(path);
            // At work, its dot says so; at rest, the time does (`moe-ui`, `sidebar.rs`, `project_row`).
            let ago = ago.clone().filter(|_| *own != Mark::Working).map(|words| {
                let ago = text(words).font(k.ty.small).color(k.c.text_faint).nowrap();
                // Under the pointer the buttons come in at the end and the time stays before them. Reached by the keyboard only, the
                // buttons are over the time, which gives way.
                if over || far.is_some() {
                    ago
                } else {
                    off_hover(ago)
                }
            });
            if over {
                let actions = row().items_center().child(ways).children(more);
                end.extend(ago.into_iter().chain(branch).chain([actions]));
            } else {
                // The ⋯ is always there, so the time has a place before it; only what comes with the pointer is over the time.
                let rest = row().items_center().justify_end().children(ago);
                let rest = rest.child(ways.pin(None, Some(0.0), Some(0.0), Some(0.0)));
                end.push(row().items_center().child(rest).children(more));
            }
            let of = key.clone();
            let folds = i.t(if *folded {
                "proj-expand"
            } else {
                "proj-collapse"
            });
            let n = far.unwrap_or(s.in_use());
            let caret = key_in(s, n, &format!("fold-{path}"));
            let caret = caret_button(k, &caret, *folded, folds);
            let caret = caret.focus_group_item(false);
            fold = (!alone).then(|| {
                caret.on_press(move |s: &mut State, tx: &mut Tx| {
                    s.send_to(tx.clock(), n, Event::Fold(of.clone()));
                })
            });
            let (of, title) = if *alone {
                (Of::Place("tree-structure"), i.t("orchestrator"))
            } else {
                (Of::Project(folder(path).into()), name.clone())
            };
            TreeRow {
                reset: reset.clone(),
                failed: times.failed && *own != Mark::Working,
                sign: shut(folded, mark).or(sign_of(*own)),
                ..TreeRow::new(of, title)
            }
        }
        Row::Workers {
            count,
            folded,
            mark,
            ..
        } => {
            said.extend(in_words(*mark).filter(|_| *folded));
            let words = if *folded {
                i.ta("agents-more", &[("n", (*count).into())])
            } else {
                i.t("agents-less")
            };
            TreeRow {
                sign: shut(folded, mark),
                ..TreeRow::new(Of::More, words)
            }
        }
        Row::Session {
            title,
            project,
            card,
            worker,
            mate,
            grade,
            agent,
            fresh,
            model,
            times,
            mark,
            archived,
            on,
            going,
            ..
        } => {
            let words = match going {
                Some(going) => going_name(s, going),
                None => mark_name(s, *mark),
            };
            let leads = on.as_ref().is_some_and(|o| o.leads);
            let title = if leads {
                i.t("orchestrator")
            } else {
                title.clone()
            };
            if let Some((code, of)) = card {
                let ink = code::colour_of(of, moe_kit::PROJECT_INKS);
                let pill = text(code.clone())
                    .font(k.ty.small)
                    .pill(0..code.len(), code_pill(k.dark, ink));
                end.push(pill);
            }
            said.push(words.clone());
            said.extend(card.as_ref().map(|c| c.0.clone()));
            // The line has no room for it beside the words that call or the limit; the name read out keeps it.
            let model = model.as_deref().map(moe_core::text::model_label);
            let kind = mate.then(|| i.t("kind-mate"));
            // The line says how strong it is, which is short; the name read out has the model of today too.
            let grade = grade
                .as_deref()
                .filter(|g| GRADES.iter().any(|(name, _)| name == g));
            let grade = grade.map(|g| i.t(&format!("grade-{g}")));
            // Its project is in the list of another machine, so it says where it runs.
            let runs = on.as_ref().map(|o| o.machine.clone());
            let whole = kind.iter().chain(&grade).chain(&model).chain(&runs);
            said.extend(whole.cloned());
            // The agent of a card has a second line for it. In the one line of the others it gives way to the words that call, and a long
            // name to the title.
            let (second, note) = if *worker { (runs, None) } else { (None, runs) };
            let note = note.map(|name| moe_core::text::cut_chars(&name, MACHINE_NAME));
            let model = kind.into_iter().chain(grade.or(model)).chain(second);
            let model: Vec<String> = model.collect();
            let model = (!model.is_empty()).then(|| model.join(" · "));
            if *archived {
                said.push(i.t("ui-archived"));
            }
            let of = match (project, worker) {
                (None, _) => Of::Chat,
                (_, false) => Of::Session(agent.clone()),
                (_, true) => Of::Agent(agent.clone()),
            };
            let waits = *mark == Mark::Waiting;
            // One that is still says whether it has done anything, as in the current interface.
            let still = if *fresh { Tone::Neutral } else { Tone::Success };
            if times.failed {
                said.push(i.t("ui-failed-mark"));
            }
            // Red says more than the check of what finished; what waits for the person says more than red.
            let sign = match mark {
                Mark::Working | Mark::Waiting => sign_of(*mark),
                _ if times.failed => Some(Sign::Dot(Tone::Danger)),
                _ => sign_of(*mark),
            };
            // The second line of a card's agent writes only what asks for an action, as the current one does; the dot says the rest,
            // and the name read out keeps the word.
            let failed = *worker && times.failed && !matches!(mark, Mark::Working | Mark::Waiting);
            // In the list of one project the part it is in says so already.
            let calls = (waits && (going.is_some() || s.model.focused().is_none()))
                .then(|| words.clone())
                .or_else(|| failed.then(|| i.t("ui-failed-mark")));
            // It goes on by itself, or at another computer, whose name says enough.
            let (goes, note) = match going {
                Some(Going::Goes | Going::Came) => (Some(words), None),
                Some(Going::Went(name)) => (None, Some(name.clone())),
                _ => (None, note),
            };
            let away = matches!(going, Some(Going::Went(_)));
            let note = note.filter(|_| calls.is_none() && reset.is_none());
            TreeRow {
                failed,
                sign: sign.or(Some(Sign::Dot(still))).filter(|_| !away),
                model,
                reset: reset.clone(),
                ago: ago.clone().filter(|_| going.is_none()),
                note,
                calls,
                goes,
                away,
                ..TreeRow::new(of, title)
            }
        }
        Row::Nothing { of } => {
            let group = of.starts_with("section-");
            let words = if group {
                "ui-group-empty"
            } else if of == crate::tree::PART_VIEWS {
                "view-part-none"
            } else {
                "set-connect-sessions-none"
            };
            let key = far.map_or(key.clone(), |n| key_in(s, n, &key));
            return tree_note(k, i.t(words)).key(key);
        }
    };
    if saving {
        said.push(i.t("ui-saving"));
    }
    said.insert(0, look.title.clone());
    look = TreeRow {
        folded: line.folded(),
        selected,
        picked,
        saving,
        drop,
        said: said.join(", "),
        ..look
    };
    match far {
        None => wired(tree_row(k, TREE, &key, &look, fold, logo, end), line, key),
        Some(n) => {
            let key = key_in(s, n, &key);
            wired_far(tree_row(k, TREE, &key, &look, fold, logo, end), line, n)
        }
    }
}

/// What is carried while a row is dragged: its key.
struct Dragged(String);

/// The conversation that a row of this key is of, when it may have a column.
fn carried(s: &State, row: &str) -> Option<String> {
    let of = s.model.rows.iter().find(|r| r.key() == row)?;
    match of {
        Row::Session { id, .. } => Some(id.clone()),
        Row::Project { orchestrator, .. } => orchestrator.clone(),
        _ => None,
    }
}

/// Cmd or Ctrl and a press: in a new tab. On a phone there is none, and it is opened.
fn aside(s: &mut State, tx: &mut Tx, id: &str) {
    s.peek = None;
    s.picked.clear();
    crate::columns::beside(s, tx, id.into());
}

/// The orchestrator of a project in a new tab, or its start where it has none.
pub(super) fn project_aside(s: &mut State, tx: &mut Tx, path: &str) {
    match project::orchestrator(s, path).map(|i| i.session_id.clone()) {
        Some(id) => aside(s, tx, &id),
        None => project::open(s, tx.clock(), path),
    }
}

/// A row carried over the edge of the column of `key` opens beside it, at that side.
pub(super) fn takes_rows(e: El, key: &str) -> El {
    let (over, onto) = (key.to_string(), key.to_string());
    e.on_payload_hover(move |s: &mut State, h: &PayloadHover, _: &mut Tx| {
        let at = h.point().filter(|_| !h.left()).and_then(|p| {
            carried(s, &h.downcast_ref::<Dragged>()?.0)?;
            side(p.x / p.w)
        });
        if at.is_some() || s.lands.as_ref().is_some_and(|l| l.0 == over) {
            s.lands = at.map(|side| (over.clone(), side));
        }
    })
    .on_payload_drop_as(move |s: &mut State, from: &Dragged, p, tx: &mut Tx| {
        s.lands = None;
        let id = carried(s, &from.0);
        if let (Some(id), Some(right)) = (id, side(p.x / p.w)) {
            crate::columns::put(s, tx, id, &onto, right);
        }
    })
}

/// What opens a place opens it in a new tab with Cmd, with the button in the middle, and with the menu of the other button or of a finger that
/// stays. `part` is its key, which the menu is of.
pub(super) fn opens(e: El, place: Place, part: String) -> El {
    let (cmd, middle) = (place.clone(), place.clone());
    e.on_press_with(Mods::CMD, move |s: &mut State, tx: &mut Tx| {
        open_place(s, tx, cmd.clone());
    })
    .on_middle_press(move |s: &mut State, tx: &mut Tx| open_place(s, tx, middle.clone()))
    .on_secondary_press(move |s: &mut State, at, _: &mut Tx| {
        crate::columns::ask(s, place.clone(), (at.x, at.y), part.clone());
    })
}

/// What a row does.
fn wired(e: El, line: &Row, key: String) -> El {
    if let Row::Tool { tool, project, .. } = line {
        let (tool, project) = (*tool, project.clone());
        let e = e.on_key(move |s: &mut State, ev, tx: &mut Tx| arrows(s, &key, ev, tx));
        let named = format!("go-{}", tool.slug());
        // What waits for the person is over the whole window, and has no tab.
        let e = match tool {
            Tool::Inbox => e,
            _ => opens(e, Place::Tool(tool, project.clone()), named),
        };
        return e.on_press(move |s: &mut State, tx: &mut Tx| match tool {
            Tool::OVERVIEW => crate::overview::go(s, tx, project.clone()),
            _ => go_to(s, tx, tool, &project),
        });
    }
    if let Row::View { id, project, .. } = line {
        let id = *id;
        let e = opens(e, Place::View(Some(id), project.clone()), key.clone());
        let e = e.on_key(move |s: &mut State, ev, tx: &mut Tx| arrows(s, &key, ev, tx));
        return e.on_press(move |s: &mut State, tx: &mut Tx| views::show(s, tx.clock(), id));
    }
    if let Row::AllResults { project, .. } = line {
        let e = opens(e, Place::View(None, project.clone()), key.clone());
        let e = e.on_key(move |s: &mut State, ev, tx: &mut Tx| arrows(s, &key, ev, tx));
        return e.on_press(|s: &mut State, tx: &mut Tx| views::results(s, tx.clock()));
    }
    if let Row::Part { .. } = line {
        let of = key.clone();
        let e = e.on_key(move |s: &mut State, ev, tx: &mut Tx| arrows(s, &key, ev, tx));
        return e.on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Fold(of.clone()));
        });
    }
    let (at, keyed, hovered, dropped) = (key.clone(), key.clone(), key.clone(), key.clone());
    let left = key.clone();
    let e = e
        .on_focus_change(move |s: &mut State, there, tx: &mut Tx| {
            if there {
                s.at_row = Some(at.clone());
                // A press, or a menu that closed, gives the focus too: nothing shows for it, so nothing may take room for it.
                let path = at.strip_prefix(crate::tree::PROJECT);
                if let Some(path) = path.filter(|_| tx.focus_visible()) {
                    s.over_by_keys = s.over.as_deref() != Some(path);
                    look_at_branch(s, tx.clock(), path);
                }
            }
        })
        .on_focus_within_change(move |s: &mut State, there, _: &mut Tx| {
            let path = left.strip_prefix(crate::tree::PROJECT);
            if !there && s.over_by_keys && s.over.as_deref() == path {
                s.over = None;
            }
        })
        .on_key(move |s: &mut State, ev, tx: &mut Tx| arrows(s, &keyed, ev, tx))
        .on_payload_hover(move |s: &mut State, h: &PayloadHover, _: &mut Tx| {
            let place = h.point().filter(|_| !h.left()).and_then(|p| {
                let from = &h.downcast_ref::<Dragged>()?.0;
                place(s, from, &hovered, p.y + p.y > p.h)
            });
            if place.is_some() || s.drop.as_ref().is_some_and(|d| d.0 == hovered) {
                s.drop = place.map(|p| (hovered.clone(), p));
            }
        })
        .on_payload_drop_as(move |s: &mut State, from: &Dragged, p, tx: &mut Tx| {
            s.drop = None;
            if !s.model.local {
                return;
            }
            let (rows, all) = (&s.model.rows, s.model.listed());
            if let Some(cmd) = drop_on(rows, all, &from.0, &dropped, p.y + p.y > p.h) {
                s.send(tx.clock(), Event::Write(cmd));
            }
        });
    // Only the computer that has the order can change it, and there a session of the board stays where its card is.
    let moves = matches!(
        line,
        Row::Project { slot: Some(_), .. } | Row::Session { .. }
    );
    let e = if moves {
        let from = key.clone();
        e.on_drag_payload(move |s: &State| {
            // Where its order is not this window's to change it is still carried to a column.
            let some = s.model.local || (!s.phone.get() && carried(s, &from).is_some());
            some.then(|| rune::DragPayload::new(Dragged(from.clone())))
        })
        .on_payload_drag_end(|s: &mut State, _, _: &mut Tx| (s.drop, s.lands) = (None, None))
    } else {
        e
    };
    let e = match line {
        Row::Session { .. } => e,
        _ => {
            let of = key.clone();
            e.on_secondary_press(move |s: &mut State, at, _: &mut Tx| {
                project::ask(s, &of, Some((at.x, at.y)));
            })
        }
    };
    if let Row::Project { path, .. } = line {
        let (path, rested, beside) = (path.clone(), path.clone(), path.clone());
        let middle = path.clone();
        return e
            .on_press_with(Mods::CMD, move |s: &mut State, tx: &mut Tx| {
                project_aside(s, tx, &beside);
            })
            .on_middle_press(move |s: &mut State, tx: &mut Tx| project_aside(s, tx, &middle))
            .on_press(move |s: &mut State, tx: &mut Tx| {
                // A folder that is in no list has no orchestrator to open.
                if project::listed(s, &path) {
                    s.picked.clear();
                    project::open(s, tx.clock(), &path);
                } else {
                    s.send(tx.clock(), Event::Fold(key.clone()));
                }
            })
            .on_hover_change(move |s: &mut State, over, tx: &mut Tx| {
                if over {
                    s.over_by_keys = false;
                    look_at_branch(s, tx.clock(), &rested);
                } else if s.over.as_ref() == Some(&rested) {
                    s.over = None;
                }
            });
    }
    let Row::Session { id, .. } = line else {
        return e.on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Fold(key.clone()));
        });
    };
    let (id, rested) = (id.clone(), id.clone());
    let (one, upto, asked, asked_key) = (id.clone(), id.clone(), id.clone(), key.clone());
    let (beside, middle) = (id.clone(), id.clone());
    e.on_press_with(Mods::CMD, move |s: &mut State, tx: &mut Tx| {
        aside(s, tx, &beside);
    })
    .on_middle_press(move |s: &mut State, tx: &mut Tx| aside(s, tx, &middle))
    // Several are picked one by one with both: with Cmd alone a row opens beside.
    .on_press_with(Mods::CMD | Mods::SHIFT, move |s: &mut State| {
        session::pick(s, &one);
    })
    .on_press_with(Mods::SHIFT, move |s: &mut State| {
        session::pick_to(s, &upto);
    })
    .on_secondary_press(move |s: &mut State, at, _: &mut Tx| {
        s.at_row = Some(asked_key.clone());
        session::ask(s, &asked, (at.x, at.y));
    })
    .on_press(move |s: &mut State, tx: &mut Tx| {
        s.peek = None;
        s.picked.clear();
        s.anchor = Some(id.clone());
        s.send(tx.clock(), Event::Open(id.clone()));
    })
    .on_hover_change(move |s: &mut State, over, tx: &mut Tx| {
        if over {
            s.look_at(tx.clock(), &rested, key.clone());
        } else if s.peek.as_ref().is_some_and(|p| p.1 == key) {
            s.peek = None;
        }
    })
}

/// The branch shows on the row the pointer or the keyboard is on; the Host is asked for it the first time.
fn look_at_branch(s: &mut State, now: f64, path: &str) {
    if project::listed(s, path) {
        s.over = Some(path.into());
        s.send(now, Event::Look(path.into()));
    }
}

fn place(s: &State, from: &str, onto: &str, after: bool) -> Option<Drop> {
    if !s.model.local {
        return None;
    }
    drop_on(&s.model.rows, s.model.listed(), from, onto, after)?;
    Some(match (onto.starts_with("section-"), after) {
        (true, _) => Drop::Into,
        (false, true) => Drop::After,
        (false, false) => Drop::Before,
    })
}

/// Left closes a row, or goes to the one it is under; right opens it. Up and down are the list's own.
pub(crate) fn arrows(s: &mut State, key: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // On a project's row a new conversation is one in that project.
    let new = actions::find("session-new").filter(|a| a.keybind().matches_tx(ev, tx));
    if let (Some(a), Some(project)) = (new, key.strip_prefix(crate::tree::PROJECT)) {
        if a.blocked(s).is_none() {
            session::start(s, tx, Some(project.to_string()));
        }
        return true;
    }
    if ev.mods.cmd || ev.mods.alt || ev.mods.shift || ev.mods.ctrl {
        return false;
    }
    let rows = s.model.rows.clone();
    let Some(at) = rows.iter().position(|r| r.key() == key) else {
        return false;
    };
    match (&ev.key, rows[at].folded()) {
        (Key::Left, Some(false)) | (Key::Right, Some(true)) => {
            s.send(tx.clock(), Event::Fold(key.to_string()));
        }
        (Key::Left, _) => {
            let up = rows[..at].iter().rev().find(|r| match (r, &rows[at]) {
                (Row::Project { .. }, line) => !matches!(line, Row::Project { .. }),
                (Row::Section { .. }, _) => true,
                _ => false,
            });
            if let Some(up) = up {
                tx.scroll_into_view(up.key());
                tx.focus(up.key(), true);
            }
        }
        (Key::Right, _) => {}
        _ => return false,
    }
    true
}

fn loading_list(k: &Kit) -> El {
    col()
        .key("sessions-loading")
        .busy(true)
        .w_full()
        .grow(1.0)
        .child(loading(k))
}

#[cfg(not(test))]
fn built() {}

#[cfg(test)]
fn built() {
    tests::BUILT.with(|b| b.set(b.get() + 1));
}

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
