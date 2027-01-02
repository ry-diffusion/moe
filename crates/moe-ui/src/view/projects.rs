//! The projects on a phone, where no list is beside the page: all of them, then one with what there is to do in it and its conversations
//! (card MOE-1342).

use moe_kit::board::part;
use moe_kit::button::button;
use moe_kit::containers::{ListRow, list_row};
use moe_kit::home as look;
use moe_kit::{RAD_MD, SP_1, SP_5, above, bar_h, icons};
use moe_proto::{Lane, SessionInfo};
use rune::{Color, El, Icon, ScrollSpec, Tx, col, text};
use rune_kit::{Button, ButtonVariant, Kit};

use super::conversation::{bar_of, framed};
use super::sidebar::opens;
use crate::app::State;
use crate::board;
use crate::columns::Place;
use crate::files::{self, Shelf};
use crate::model::Event;
use crate::project;
use crate::tree::{Mark, Tool, archived, hidden, in_chats, mark, project_of, times_of};

/// The conversations of a project, before the search has the rest.
const TALKS: usize = 40;

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>, within: Option<&str>) -> El {
    match within {
        Some(of) => one(s, k, layer, of),
        None => all(s, k),
    }
}

fn body(key: &'static str, top: f32, inside: El) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SP_5)
        .pt(top)
        .pb(SP_5)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(inside)
}

fn all(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let all = s.machines();
    let works = all.iter().flat_map(|(_, m)| m.in_projects());
    let works = works.filter(|g| !g.works.is_empty());
    let said = if all.iter().any(|(_, m)| m.grouped().is_some()) {
        i.ta("projects-now", &[("n", works.count().into())])
    } else {
        i.t("home-looking")
    };
    let head = look::hello(k, i.t("home-projects"), said, false);
    let inside = look::column()
        .child(head)
        .children(crate::connection::missing(s, k))
        .children(super::first_wait(s, k))
        .children(super::twins::part_of(s, k, None))
        .children(super::home::cards(s, k, "projects-one"))
        .children(hubs(s, k));
    let inside = body("projects-body", above(k), inside);
    framed(s, k, "projects", col(), inside)
}

/// The Hub of each machine that is not in use. The one of the one that is has its place at the foot.
fn hubs(s: &State, k: &Kit) -> Option<El> {
    let others = s.machines().into_iter().filter(|(n, _)| *n != s.in_use());
    let all = others.filter_map(|(n, m)| {
        let (id, mark) = crate::hub::of(m)?;
        let row = ListRow {
            title: crate::connection::at(s, n, s.i18n.t("hub-name")),
            icon: Some(&icons::CHAT_CIRCLE),
            dot: (mark.waits > 0).then_some(k.c.warning.fg),
            ..ListRow::default()
        };
        let id = id.to_string();
        let row = list_row(k, "projects-hubs", &format!("projects-hub-{n}"), row);
        Some(raised(k, row).on_press(move |s: &mut State, tx: &mut Tx| {
            s.open_at(tx.clock(), n, id.clone());
        }))
    });
    let all: Vec<El> = all.collect();
    (!all.is_empty()).then(|| col().w_full().gap(SP_1).children(all))
}

fn one(s: &State, k: &Kit, layer: &mut Vec<El>, of: &str) -> El {
    let i = &s.i18n;
    let name = crate::connection::at(s, s.in_use(), project::name(s, of));
    let said = text(name).font(k.ty.ui_medium).color(k.c.text_base);
    let bar = bar_of(s, k, layer, vec![said.truncate()], Vec::new());
    let path = of.to_string();
    let new = Button::new(i.t("projects-new"))
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            crate::session::start(s, tx, Some(path.clone()));
        });
    let inside = look::column()
        .gap(SP_5)
        .child(col().w_full().gap(SP_1).children(ways(s, k, of)))
        .child(button(k, "projects-new", new).w_full())
        .children(super::twins::part_of(s, k, Some(of)))
        .children(talks(s, k, of));
    let inside = body("project-body", bar_h(k), inside);
    framed(s, k, "project", bar, inside)
}

/// A line that a finger sees it can press.
fn raised(k: &Kit, line: El) -> El {
    line.fill(k.c.layer_01).radius(RAD_MD)
}

/// Who takes care of it, its issues, its documents and its settings.
fn ways(s: &State, k: &Kit, of: &str) -> Vec<El> {
    let i = &s.i18n;
    let cards = s.model.cards.shown().into_iter().flat_map(|c| c.values());
    let cards: Vec<_> = cards.filter(|c| c.project == of).collect();
    let open = cards.iter().filter(|c| c.lane != Lane::Done).count();
    let calls = cards.iter().filter(|c| c.lane == Lane::NeedsYou).count();
    let issues = if calls > 0 {
        i.ta(
            "projects-issues-calls",
            &[("n", open.into()), ("calls", calls.into())],
        )
    } else {
        i.ta("home-open", &[("n", open.into())])
    };
    let boss = project::orchestrator(s, of);
    let words = boss.map(|o| super::state_of(s, o));
    let words = words.unwrap_or_else(|| i.t("projects-boss-none"));
    let way = |key: &'static str, icon: &'static Icon, title: &str, detail: String| {
        let row = ListRow {
            title: i.t(title),
            detail: Some(detail),
            icon: Some(icon),
            // How old it is has to be read whole.
            whole: key == "projects-overview",
            ..ListRow::default()
        };
        raised(k, list_row(k, "projects-ways", key, row))
    };
    let to = || of.to_string();
    let (boss_of, issues_of, files_of, views_of) = (to(), to(), to(), to());
    let (kept_of, set_of) = (to(), to());
    // A finger that stays asks where it opens, as in the list of a wide window.
    let asks = |e: El, tool: Tool, part: &str| opens(e, Place::Tool(tool, to()), part.into());
    let mut all = vec![
        way("projects-boss", &icons::CHAT_CIRCLE, "projects-boss", words)
            .on_press(move |s: &mut State, tx: &mut Tx| project::open(s, tx.clock(), &boss_of)),
        asks(
            way(
                "projects-issues",
                &icons::CHECK_CIRCLE,
                "board-title",
                issues,
            ),
            Tool::Board,
            "projects-issues",
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            board::open(s, tx.clock(), issues_of.clone());
        }),
        asks(
            way(
                "projects-docs",
                &icons::FILE_TEXT,
                "projects-docs",
                i.t("projects-docs-about"),
            ),
            Tool::Shelf(Shelf::Decisions),
            "projects-docs",
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Focus(Some(files_of.clone())));
            files::open(s, tx.clock(), Shelf::Decisions);
            stays(s, &files_of);
        }),
        way(
            "projects-views",
            &icons::GLOBE_SIMPLE,
            "view-title",
            i.t("projects-views-about"),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Focus(Some(views_of.clone())));
            crate::views::list(s);
            stays(s, &views_of);
        }),
        way(
            "projects-settings",
            &icons::GEAR_SIX,
            "set-title",
            i.t("projects-settings-about"),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            board::set_up(s, tx.clock(), &set_of);
            stays(s, &set_of);
        }),
    ];
    if !s.overview.off {
        let words = super::overview::in_short(s, of);
        let to = of.to_string();
        let row = way("projects-overview", &icons::EYE, "shelf-overview", words);
        let row = row.on_press(move |s: &mut State, tx: &mut Tx| {
            crate::overview::go(s, tx, to.clone());
            stays(s, &to);
        });
        all.insert(0, row);
    }
    if let Some((n, ..)) = crate::twins::places(s, s.in_use(), of)
        .into_iter()
        .find(|p| p.2)
    {
        let name = crate::connection::names(s).get(n).cloned();
        let (mark, name) = (crate::connection::mark(s, n), name.unwrap_or_default());
        let to = of.to_string();
        let row = way("projects-runs-on", mark, "runs-on", name);
        let row = row.on_press(move |s: &mut State, _: &mut Tx| {
            crate::twins::ask(s, to.clone());
        });
        all.push(row);
    }
    if !s.model.saved_views().is_empty() {
        let row = way(
            "projects-results",
            &icons::LIST_CHECKS,
            "results-title",
            i.t("results-about"),
        );
        let row = row.on_press(move |s: &mut State, tx: &mut Tx| {
            crate::views::results(s, tx.clock());
            stays(s, &kept_of);
        });
        // The settings are the last.
        all.insert(all.len() - 1, row);
    }
    all
}

/// What opened over the page of the project comes back to it.
fn stays(s: &mut State, of: &str) {
    (s.list, s.within) = (true, Some(of.to_string()));
}

fn dot(s: &State, k: &Kit, info: &SessionInfo) -> Option<Color> {
    match mark(info, s.model.cards.shown(), &s.model.finished) {
        Mark::Waiting => Some(k.c.warning.fg),
        Mark::Working => Some(k.c.text_accent),
        Mark::Finished => Some(k.c.success.fg),
        Mark::Quiet => None,
    }
}

/// Its conversations: the ones that wait for the person, the ones at work, and the rest by when something last happened.
fn talks(s: &State, k: &Kit, of: &str) -> Option<El> {
    let groups = s.model.grouped();
    let boss = project::orchestrator(s, of).map(|o| o.session_id.as_str());
    let here = |i: &&SessionInfo| {
        let plain = !in_chats(i) && !hidden(i) && !archived(i);
        plain && Some(i.session_id.as_str()) != boss && project_of(i, groups) == of
    };
    let mut all: Vec<&SessionInfo> = s.model.listed().iter().filter(here).collect();
    let rank = |i: &SessionInfo| match mark(i, s.model.cards.shown(), &s.model.finished) {
        Mark::Waiting => 0,
        Mark::Working => 1,
        Mark::Finished => 2,
        Mark::Quiet => 3,
    };
    all.sort_by_key(|i| (rank(i), std::cmp::Reverse(times_of(i).last)));
    let rows: Vec<El> = all
        .into_iter()
        .take(TALKS)
        .map(|info| {
            let id = info.session_id.clone();
            let last = info.last_message.as_deref().unwrap_or_default();
            let last = moe_core::text::clean_status_line(last).0;
            let row = ListRow {
                title: info.title.clone(),
                detail: Some(if last.is_empty() {
                    super::state_of(s, info)
                } else {
                    last
                }),
                dot: dot(s, k, info),
                ..ListRow::default()
            };
            let key = format!("projects-talk-{id}");
            let row = raised(k, list_row(k, "projects-talks", &key, row));
            opens(row, Place::Talk(id.clone()), key).on_press(move |s: &mut State, tx: &mut Tx| {
                s.send(tx.clock(), Event::Open(id.clone()));
            })
        })
        .collect();
    let rows = (!rows.is_empty()).then(|| col().w_full().gap(SP_1).children(rows))?;
    Some(part(k, "projects-talks", s.i18n.t("nav-list"), [rows]))
}
