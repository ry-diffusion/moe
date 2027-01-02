//! How the pages were left, kept for the next run and for coming back to a project (MOE-1274): the page of each project, how its issues are
//! shown, and what is folded in the list. What is written and not sent is not here: that is of the conversation.

use std::collections::{BTreeMap, HashMap};

use moe_core::say::TranscriptView;
use moe_core::tiles::Pane;
use serde_json::{Map, Value, json};

use rune::Tx;

use crate::app::State;
use crate::board::{self, Only};
use crate::columns::{Column, Columns};
use crate::files::{Files, Shelf};
use crate::model::Event;
use crate::panel;
use crate::pr::Part;
use crate::tabs;

/// What was on the screen in a project.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Talk(String),
    Board,
    Inbox,
    /// The shelf, the folder of it that is open and its file.
    Shelf(Shelf, String, Option<String>),
    /// An issue, which is over the issues of its project.
    Issue(i64),
    /// The page of a pane, about this conversation.
    Pane(Pane, String),
    /// The Views, or the results with the one that is open.
    Views(bool, Option<i64>),
}

impl Page {
    fn write(&self) -> Value {
        match self {
            Page::Talk(id) => json!({"on": "talk", "id": id}),
            Page::Board => json!({"on": "board"}),
            Page::Inbox => json!({"on": "inbox"}),
            Page::Shelf(shelf, folder, file) => {
                json!({"on": "shelf", "shelf": shelf.slug(), "folder": folder, "file": file})
            }
            Page::Issue(id) => json!({"on": "issue", "issue": id}),
            Page::Pane(pane, id) => json!({"on": "pane", "pane": panel::slug(*pane), "id": id}),
            Page::Views(all, id) => json!({"on": "views", "results": all, "view": id}),
        }
    }

    fn read(v: &Value) -> Option<Self> {
        let said = |key: &str| v[key].as_str().map(String::from);
        Some(match v["on"].as_str()? {
            "talk" => Page::Talk(said("id")?),
            "board" => Page::Board,
            "inbox" => Page::Inbox,
            // The pages of plans and specifications are gone (MOE-1589): they are issues now.
            "shelf" if matches!(v["shelf"].as_str()?, "plans" | "specs") => Page::Board,
            "shelf" => {
                let shelf = Shelf::of(v["shelf"].as_str()?)?;
                // A folder of another shelf would show what this one is not.
                let folder = said("folder").filter(|f| f.starts_with(shelf.folder()));
                let folder = folder.unwrap_or_else(|| shelf.folder().into());
                Page::Shelf(shelf, folder, said("file"))
            }
            "issue" => Page::Issue(v["issue"].as_i64()?),
            "pane" => Page::Pane(panel::page_of(v["pane"].as_str()?)?, said("id")?),
            "views" => Page::Views(v["results"] == true, v["view"].as_i64()),
            _ => return None,
        })
    }
}

/// What a tab that is no conversation shows: the project, the page, and the conversation that is under it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Kept {
    of: String,
    page: Page,
    under: Option<String>,
}

impl Kept {
    /// It is this shelf of this project.
    pub(crate) fn is(&self, shelf: Shelf, of: &str) -> bool {
        self.of == of && matches!(&self.page, Page::Shelf(s, ..) if *s == shelf)
    }
}

/// What is kept of the tab with this key. `None`: it is a conversation, which has only its name.
fn page_in(s: &State, c: &Column) -> Option<Kept> {
    if let Some(left) = s.pages_left.get(&c.key) {
        return Some(left.clone());
    }
    if !tabs::shows_page(s, &c.key) {
        return None;
    }
    let here = s.tab_of(c.no);
    let of = here.of?.to_string();
    let page = if let Some(id) = here.card {
        Page::Issue(id)
    } else if let Some(shelf) = here.files.shelf {
        Page::Shelf(shelf, here.files.folder.clone(), here.files.path.clone())
    } else if here.views.0 {
        Page::Views(here.views.1, here.views.2)
    } else if here.issues {
        Page::Board
    } else {
        Page::Pane(here.pane?, here.open?.to_string())
    };
    let under = here.open.map(String::from);
    Some(Kept { of, page, under })
}

/// Opens in the active tab what was kept of it.
pub(crate) fn bring(s: &mut State, now: f64, left: Kept) {
    let under = left.under.filter(|id| s.model.session(id).is_some());
    if let Some(id) = under.filter(|id| s.model.open.as_ref() != Some(id)) {
        s.send(now, Event::About(id));
    }
    if s.model.lists(&left.of) {
        s.model.focus = Some(left.of.clone());
    }
    match left.page {
        Page::Talk(_) | Page::Inbox => {}
        Page::Board => board::open(s, now, left.of),
        Page::Issue(id) => {
            board::open(s, now, left.of);
            s.board.goes_to(id);
        }
        Page::Shelf(shelf, folder, file) => shelf_at(s, now, shelf, folder, file),
        Page::Pane(pane, _) => panel::show(s, pane),
        Page::Views(results, _) => {
            crate::views::open(s, now, None, None);
            s.views.results = results;
        }
    }
}

fn shelf_at(s: &mut State, now: f64, shelf: Shelf, folder: String, file: Option<String>) {
    crate::files::open(s, now, shelf);
    s.files = Files {
        folder,
        ..std::mem::take(&mut s.files)
    };
    if let Some(file) = file {
        crate::files::read(s, now, file);
    }
}

/// The page on the screen, when it is of the project the list is narrowed to.
fn page(s: &State) -> Option<(String, Page)> {
    let of = s.model.focused()?;
    let page = if s.home || s.list || s.settings.page.is_some() || s.model.create.shown {
        return None;
    } else if s.inbox {
        Page::Inbox
    } else if let Some(shelf) = s.files.shelf {
        Page::Shelf(shelf, s.files.folder.clone(), s.files.path.clone())
    } else if s.model.board.as_deref() == Some(of) {
        Page::Board
    } else {
        let open = s.model.session(s.model.open.as_deref()?)?;
        if crate::tree::project_of(open, s.model.grouped()) != of {
            return None;
        }
        Page::Talk(open.session_id.clone())
    };
    Some((of.into(), page))
}

/// Takes note of what is on the screen.
pub(crate) fn note(s: &mut State) {
    if let Some((of, page)) = page(s) {
        s.pages.insert(of, page);
    }
}

/// The conversations side by side, under a name of their own: what cannot be read of it, or is thrown away, is nobody else's.
fn split(s: &State) -> Value {
    // Until the list comes they are still to be put back.
    let all = s.split_left.as_ref().unwrap_or(&s.model.columns);
    let each = |c: &Column| match page_in(s, c) {
        None => json!({"id": c.key, "share": c.share}),
        Some(left) => json!({
            "tab": left.page.write(), "of": left.of, "under": left.under, "share": c.share,
        }),
    };
    json!({"at": all.at, "all": all.all.iter().map(each).collect::<Vec<_>>()})
}

/// What the tabs that are no conversation show is by the key each has until it is opened.
fn read_split(v: &Value, pages: &mut HashMap<String, Kept>) -> Option<Columns> {
    let one = |(n, c): (usize, &Value)| {
        let share: f32 = serde_json::from_value(c["share"].clone()).ok()?;
        let column = match Page::read(&c["tab"]) {
            Some(page) => {
                let of = c["of"].as_str()?.to_string();
                let under = c["under"].as_str().map(String::from);
                let column = Column::page(n, share);
                pages.insert(column.key.clone(), Kept { of, page, under });
                column
            }
            None => Column::new(c["id"].as_str()?.to_string(), share),
        };
        (share.is_normal() && share > 0.0).then_some(column)
    };
    let all: Option<Vec<_>> = v["all"].as_array()?.iter().enumerate().map(one).collect();
    let at = usize::try_from(v["at"].as_u64()?).ok()?;
    let all = all.filter(|all| at < all.len() && all.len() > 1)?;
    Some(Columns::kept(all, at))
}

fn write_pages(pages: &BTreeMap<String, Page>) -> Value {
    let all = pages.iter().map(|(of, p)| (of.clone(), p.write()));
    Value::Object(all.collect())
}

fn read_pages(v: &Value) -> BTreeMap<String, Page> {
    let all = v["pages"].as_object().cloned().unwrap_or_default();
    let all = all.into_iter();
    all.filter_map(|(of, p)| Some((of, Page::read(&p)?)))
        .collect()
}

fn read_folds(v: &Value) -> HashMap<String, bool> {
    let all = v["folds"].as_object().cloned().unwrap_or_default();
    let all = all.into_iter();
    all.filter_map(|(key, is)| Some((key, is.as_bool()?)))
        .collect()
}

pub(crate) fn write(s: &State) -> String {
    let (mut pages, mut folds) = (Value::Null, Value::Null);
    // The ones that did not come in this run stay as the last one left them.
    let left = s.left.iter().map(|(id, l)| {
        let folds: BTreeMap<_, _> = l.folds.iter().collect();
        (
            id.clone(),
            json!({"pages": write_pages(&l.pages), "folds": folds}),
        )
    });
    let mut machines: Map<String, Value> = left.collect();
    for (id, model, of, _) in s.left_of() {
        let (p, f) = (write_pages(of), json!(model.folds()));
        match id {
            None => (pages, folds) = (p, f),
            Some(id) => {
                machines.insert(id.into(), json!({"pages": p, "folds": f}));
            }
        }
    }
    let only = Only::ALL.iter().position(|o| *o == s.board.only);
    let turned: Vec<&str> = s.board.turned.iter().map(|l| l.code()).collect();
    let issue_part: BTreeMap<String, &str> =
        s.pr.part
            .iter()
            .map(|(id, p)| (id.to_string(), p.slug()))
            .collect();
    json!({
        "pages": pages, "folds": folds, "machines": machines, "only": only, "turned": turned,
        "columns": s.board.columns,
        "side": !s.sidebar_hidden, "side_hub": s.side_in_hub,
        "relayed": s.views.relayed, "view_size": s.views.size,
        "overview": {"off": s.overview.off, "opened": s.overview.opened},
        "scripts": s.model.view == TranscriptView::Scripts,
        "issue_parts": s.model.issue_parts, "issue_part": issue_part,
        "twins": crate::twins::write(s),
        "split": split(s),
    })
    .to_string()
}

/// Puts back what [`write`] wrote. What it cannot read is as it is the first time.
pub fn read(s: &mut State, kept: &str) {
    let Ok(v) = serde_json::from_str::<Value>(kept) else {
        return;
    };
    s.pages = read_pages(&v);
    s.model.fold_as(read_folds(&v));
    for (id, v) in v["machines"].as_object().into_iter().flatten() {
        let left = s.left.entry(id.clone()).or_default();
        (left.pages, left.folds) = (read_pages(v), read_folds(v));
    }
    let only = v["only"].as_u64().and_then(|n| usize::try_from(n).ok());
    s.board.only = only
        .and_then(|n| Only::ALL.get(n).copied())
        .unwrap_or_default();
    let turned = v["turned"].as_array().into_iter().flatten();
    let lane = |v: &Value| {
        let code = v.as_str()?;
        moe_proto::Lane::ALL.into_iter().find(|l| l.code() == code)
    };
    s.board.turned = turned.filter_map(lane).collect();
    s.board.columns = v["columns"].as_bool().unwrap_or_default();
    s.sidebar_hidden = v["side"].as_bool() == Some(false);
    s.side_in_hub = v["side_hub"].as_bool().unwrap_or_default();
    s.views.relayed = v["relayed"].as_bool().unwrap_or_default();
    s.views.size = serde_json::from_value(v["view_size"].clone()).unwrap_or_default();
    s.overview.off = v["overview"]["off"] == true;
    let opened = v["overview"]["opened"].as_array().into_iter().flatten();
    let opened = opened.filter_map(|p| Some(p.as_str()?.to_string()));
    s.overview.opened = opened.collect();
    crate::twins::read(s, &v["twins"]);
    let mut left = HashMap::new();
    s.split_left = read_split(&v["split"], &mut left);
    if s.split_left.is_some() {
        s.pages_left = left;
    }
    s.model.issue_parts = v["issue_parts"] != false;
    let parts = v["issue_part"].as_object().into_iter().flatten();
    let parts = parts.filter_map(|(id, p)| Some((id.parse().ok()?, Part::of(p.as_str()?)?)));
    s.pr.part = parts.collect();
    if v["scripts"] == true {
        s.model.view = TranscriptView::Scripts;
    }
}

/// Goes to a project, to the page of it that was left.
pub(crate) fn go(s: &mut State, tx: &Tx, project: &str) {
    let left = s.pages.get(project).cloned();
    let now = tx.clock();
    s.send(now, Event::Focus(Some(project.into())));
    match left {
        None => {}
        Some(Page::Talk(id)) => {
            if s.model
                .session(&id)
                .is_some_and(|i| !crate::tree::archived(i))
            {
                s.send(now, Event::Open(id));
            }
        }
        Some(Page::Board) => crate::board::open(s, now, project.into()),
        Some(Page::Inbox) => s.inbox = true,
        Some(Page::Shelf(shelf, folder, file)) => shelf_at(s, now, shelf, folder, file),
        // These are kept of a tab only.
        Some(Page::Issue(_) | Page::Pane(..) | Page::Views(..)) => {}
    }
}
