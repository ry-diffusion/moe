//! The conversation as this window holds it: the newest part of a transcript, cut in the rows it is drawn as (`moe_proto::rows`, the same as
//! the current interface). A row's name is the place of its first item in the Host's transcript, and it never changes: not when text grows,
//! not when something new arrives, not when older items come in above it. That is what lets the text being read stay where it is.

use std::collections::BTreeMap;

use moe_core::moe_cards::{RUN_TASK, is_card};
use moe_core::tasks::card::{Run, run_of};
use moe_core::tasks::record::{Note, notes};
use moe_core::{Artifact, Decision, Img, Segment, present};
use moe_proto::client::ItemWindow;
use moe_proto::rows::{call_of, end_note, rows_in};
use moe_proto::{Command, Item, TranscriptPage};

/// What a person opens and closes in a conversation, by the place of its first item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Item(usize),
    /// The tools of a row together; the first one opens on its own.
    Group(usize),
}

/// A picture the Host has: one of the transcript by its content, or a file the agent delivered by its path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Picture {
    Content(String),
    File { session: String, path: String },
}

impl Picture {
    pub fn of(img: &Img) -> Self {
        Picture::Content(img.sha256().to_string())
    }

    pub fn file(session: &str, path: &str) -> Self {
        Picture::File {
            session: session.into(),
            path: path.into(),
        }
    }

    pub fn command(&self) -> Command {
        match self {
            Picture::Content(sha256) => Command::GetBlob {
                sha256: sha256.clone(),
                session_id: None,
                path: None,
            },
            Picture::File { session, path } => Command::GetBlob {
                sha256: String::new(),
                session_id: Some(session.clone()),
                path: Some(path.clone()),
            },
        }
    }
}

/// What happened to an item that arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Put {
    Taken,
    /// It is before what is held.
    Old,
    /// Items before it never came.
    Gap,
}

/// What decides the row an item is in.
fn kind(item: &Item) -> u8 {
    match item {
        Item::Tool(_) if own_card(item) => 0,
        Item::Tool(_) => 1,
        Item::Agent { .. } => 2,
        Item::TurnEnd { .. } => 3,
        Item::Orchestrator {
            decision: Decision::Done,
            ..
        } => 4,
        _ => 5,
    }
}

/// One of Moe's own tools, which has a row to itself.
pub fn own_card(item: &Item) -> bool {
    matches!(item, Item::Tool(t) if is_card(t.server.as_deref(), t.name.as_deref()))
}

/// A script or a step of one.
fn is_script(item: &Item) -> bool {
    matches!(item, Item::Tool(t) if t.is_script() || t.of_script())
}

/// What a Host says of the items besides the items themselves. An older one says none of it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Details {
    artifacts: Vec<Artifact>,
    /// Width and height of the pictures, by the SHA-256 of their content.
    sizes: BTreeMap<String, (u32, u32)>,
    /// The person's messages it told of, and whether the files were kept as they were before each.
    copies: BTreeMap<usize, bool>,
}

/// The newest part of a transcript.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversation {
    /// The index of `items[0]` in the Host's transcript.
    pub base: usize,
    pub items: Vec<Item>,
    /// How many of the first items are part of a row that starts before `base`: not drawn until its start is here, or the row would change
    /// its name then.
    cut: usize,
    rows: Vec<(usize, usize)>,
    /// Moves on when the rows change in any way but new ones at the end.
    rev: u64,
    /// The Host said that what is held is no longer the transcript.
    stale: bool,
    /// Each script has a row, and its steps have none.
    scripts: bool,
    /// Each tool has a row: none is folded with the ones beside it.
    apart: bool,
    /// The commands that were seen ending, and until when they keep the room they had while they ran.
    resting: Vec<(usize, f64)>,
    details: Details,
}

impl Conversation {
    pub fn new(base: usize, items: Vec<Item>) -> Self {
        let mut c = Self {
            base,
            items,
            ..Self::default()
        };
        c.cut_start();
        c
    }

    /// A page as the Host sent it.
    pub fn of_page(page: TranscriptPage) -> Self {
        let details = details(&page);
        let base = page.items.first().map_or(0, |i| i.index);
        let items = page.items.into_iter().map(|i| i.item).collect();
        Self {
            details,
            ..Self::new(base, items)
        }
    }

    /// Takes only what this page says of its items. False when all of it was known.
    pub fn learn(&mut self, page: &TranscriptPage) -> bool {
        let before = self.details.clone();
        // Its places may be of a transcript that is no more.
        if !self.stale {
            self.know(details(page));
        }
        self.details != before
    }

    fn know(&mut self, new: Details) {
        let held = &mut self.details;
        for a in new.artifacts {
            let same = |b: &Artifact| (&b.id, b.version) == (&a.id, a.version);
            held.artifacts.retain(|b| !same(b));
            held.artifacts.push(a);
        }
        held.sizes.extend(new.sizes);
        held.copies.extend(new.copies);
    }

    pub fn artifact(&self, id: &str, version: u32) -> Option<&Artifact> {
        let mut all = self.details.artifacts.iter();
        all.find(|a| a.id == id && a.version == version)
    }

    /// The size of a picture, which may not be here yet.
    pub fn size_of(&self, picture: &Picture) -> Option<[u32; 2]> {
        let Picture::Content(sha256) = picture else {
            return None;
        };
        self.details.sizes.get(sha256).map(|(w, h)| [*w, *h])
    }

    /// Whether the files were kept as they were before this message; `None` when the Host did not tell.
    pub fn copy_at(&self, at: usize) -> Option<bool> {
        self.details.copies.get(&at).copied()
    }

    /// `new` is about to be the item at `index` and brings something only a page tells of: an artifact, or a picture whose size is not known.
    pub fn lacks(&self, index: usize, new: &Item) -> bool {
        let old = self.window().get(index);
        match new {
            Item::Artifact { id, version, .. } => {
                old != Some(new) && self.artifact(id, *version).is_none()
            }
            _ => {
                let had = || old.into_iter().flat_map(Item::pictures);
                new.pictures().any(|i| {
                    !self.details.sizes.contains_key(i.sha256())
                        && !had().any(|h| h.sha256() == i.sha256())
                })
            }
        }
    }

    pub fn end(&self) -> usize {
        self.base + self.items.len()
    }

    pub fn window(&self) -> ItemWindow<'_> {
        ItemWindow::tail(self.base, &self.items)
    }

    /// The rows, each as the items it is made of (places in the Host's transcript).
    pub fn rows(&self) -> &[(usize, usize)] {
        &self.rows
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// There is something above what is drawn.
    pub fn has_older(&self) -> bool {
        self.base > 0
    }

    pub fn went_stale(&mut self) {
        self.stale = true;
    }

    pub fn show_scripts(&mut self, on: bool) {
        if std::mem::replace(&mut self.scripts, on) != on {
            self.cut_start();
        }
    }

    /// The style shows each step in a row of its own (`moe_kit::steps_apart`).
    pub fn set_apart(&mut self, on: bool) {
        if std::mem::replace(&mut self.apart, on) != on {
            self.resting.clear();
            self.cut_start();
            self.rev += 1;
        }
    }

    /// `new` is the end of a command that is running at `index`, in a style that shows it run.
    pub fn is_end(&self, index: usize, new: &Item) -> bool {
        let old = self.window().get(index);
        self.apart
            && matches!((old, new), (Some(Item::Tool(old)), Item::Tool(new)) if old.status.is_live() && !new.status.is_live() && new.command.is_some())
    }

    /// The tab of the Terminal the step at `at` shows: of all that typed in one, the last does.
    pub fn tab_at(&self, at: usize) -> Option<String> {
        let of = |at: usize| match self.window().get(at)? {
            Item::Tool(tool) => moe_core::steps::tab_of(tool),
            _ => None,
        };
        let tab = of(at)?;
        let later = (at + 1..self.end()).any(|at| of(at).as_ref() == Some(&tab));
        (!later).then_some(tab)
    }

    /// What ended at `index` keeps its room until then: what the person is reading does not fold under their eyes.
    pub fn rest(&mut self, index: usize, until: f64) {
        self.resting.retain(|(at, _)| *at != index);
        self.resting.push((index, until));
    }

    pub fn is_resting(&self, index: usize) -> bool {
        self.resting.iter().any(|(at, _)| *at == index)
    }

    /// When the next one folds.
    pub fn rests_until(&self) -> Option<f64> {
        self.resting
            .iter()
            .map(|(_, until)| *until)
            .reduce(f64::min)
    }

    /// True when one folded.
    pub fn tick(&mut self, now: f64) -> bool {
        let before = self.resting.len();
        self.resting.retain(|(_, until)| now < *until);
        let folded = self.resting.len() != before;
        self.rev += u64::from(folded);
        folded
    }

    /// The rows of `items` that are drawn.
    fn rows_of(&self, items: ItemWindow<'_>) -> Vec<(usize, usize)> {
        let rows = rows_in(items, |i| {
            own_card(i) || self.scripts && is_script(i) || self.is_apart(i)
        });
        self.drawn(rows)
    }

    fn is_apart(&self, item: &Item) -> bool {
        self.apart && matches!(item, Item::Tool(_))
    }

    fn cut_start(&mut self) {
        self.cut = 0;
        let rows = rows_in(self.window(), |i| own_card(i) || self.is_apart(i));
        // A step with a row of its own goes on from nothing before it.
        let goes_on = |i: &Item| matches!(kind(i), 1 | 2) && !self.is_apart(i);
        if let (true, [(from, to), _, ..]) = (self.base > 0, rows.as_slice())
            && self.window().get(*from).is_some_and(goes_on)
        {
            self.cut = to - self.base;
        }
        self.cut_rows();
    }

    /// Without what only says again how a run goes: its own card, further up, says it. And with the scripts, without their steps.
    fn drawn(&self, mut rows: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
        let step = |at| matches!(self.window().get(at), Some(Item::Tool(t)) if t.of_script());
        rows.retain(|(at, _)| !self.repeats(*at) && !(self.scripts && step(*at)));
        rows
    }

    fn repeats(&self, at: usize) -> bool {
        let Some(Item::User {
            text,
            system: Some(kind),
            ..
        }) = self.window().get(at)
        else {
            return false;
        };
        let notes = (kind == "note").then(|| notes(text)).flatten();
        let known = |n: &Note| call_of(self.window(), at, &n.id).is_some();
        notes.is_some_and(|all| !all.is_empty() && all.iter().all(known))
    }

    fn cut_rows(&mut self) {
        let from = self.base + self.cut;
        let rows = self.rows_of(ItemWindow::tail(from, &self.items[self.cut..]));
        let old = std::mem::replace(&mut self.rows, rows);
        let same = old.len() <= self.rows.len()
            && old.iter().zip(&self.rows).all(|(old, new)| old.0 == new.0);
        self.rev += u64::from(!same);
    }

    /// Only the last row can change with a new item: it grows, or another starts.
    fn cut_last_row(&mut self) {
        let Some((from, _)) = self.rows.pop() else {
            return self.cut_rows();
        };
        let tail = ItemWindow::tail(from, &self.items[from - self.base..]);
        let rows = self.rows_of(tail);
        self.rows.extend(rows);
    }

    /// Takes one item. A new one goes at the end; a changed one stays where it is.
    pub fn put(&mut self, index: usize, item: Item, appended: bool) -> Put {
        if index < self.base {
            return Put::Old;
        }
        if let Some(old) = self.items.get_mut(index - self.base) {
            let moved = kind(old) != kind(&item);
            *old = item;
            if moved {
                self.cut_rows();
            }
            return Put::Taken;
        }
        if !appended || index > self.end() {
            return if index > self.end() {
                Put::Gap
            } else {
                Put::Old
            };
        }
        self.items.push(item);
        self.cut_last_row();
        Put::Taken
    }

    /// The page before what is held. False, and nothing changes, when it does not end where this starts.
    pub fn put_older(&mut self, page: Conversation) -> bool {
        if page.items.is_empty() || page.end() != self.base {
            return false;
        }
        let mut items = page.items;
        items.append(&mut self.items);
        self.know(page.details);
        (self.base, self.items) = (page.base, items);
        self.cut_start();
        true
    }

    /// `fresh`, just read, in the place of this one. The older items that were already here stay above it, so who was reading them (the
    /// connection fell and came back) goes on reading them.
    // shortcut: when more than a page arrived meanwhile the two do not touch and the older ones go; asking for the pages between would fix it.
    pub fn renewed(self, fresh: Conversation) -> Conversation {
        let at = fresh.base.checked_sub(self.base);
        let touch = at.filter(|at| {
            let (held, new) = (self.items.get(*at), fresh.items.first());
            // The last one held may have grown since.
            !self.stale
                && *at <= self.items.len()
                && (held.is_none() || held == new || at + 1 == self.items.len())
        });
        let Some(at) = touch else {
            return Conversation {
                rev: self.rev + 1,
                ..fresh
            };
        };
        let mut c = self;
        c.items.truncate(at);
        c.items.extend(fresh.items);
        c.know(fresh.details);
        c.cut = c.cut.min(c.items.len());
        c.cut_rows();
        c
    }

    /// The pictures of the rows `seen`, and of a few around them so that they are here before the rows are.
    pub fn pictures<'a>(
        &'a self,
        session: &'a str,
        seen: &std::ops::Range<usize>,
    ) -> impl Iterator<Item = (Picture, Option<Img>)> + 'a {
        const AROUND: usize = 10;
        let last = (seen.end + AROUND).min(self.rows.len());
        let first = seen.start.saturating_sub(AROUND).min(last);
        let items = self.rows[first..last]
            .iter()
            .flat_map(|(from, to)| self.window().range(*from..*to));
        items.flat_map(move |item| {
            let of = |img: &Img| {
                let here = Some(img.clone()).filter(|i| !i.is_stub());
                (Picture::of(img), here)
            };
            match item {
                Item::User { .. } | Item::Tool(_) | Item::View { .. } => {
                    item.pictures().map(of).collect()
                }
                Item::Agent { images, text } => {
                    let drawings = drawings(text);
                    images.iter().chain(&drawings).map(of).collect::<Vec<_>>()
                }
                Item::Files { files, .. } => files
                    .iter()
                    .filter(|f| present::is_image(&f.name))
                    .map(|f| (Picture::file(session, &f.path), None))
                    .collect(),
                // Drawn in what its card opens.
                Item::Artifact { id, version, .. } => {
                    let a = self.artifact(id, *version);
                    let a = a.filter(|a| a.kind == "svg");
                    a.map(|a| of(&drawing(&a.content))).into_iter().collect()
                }
                _ => Vec::new(),
            }
        })
    }

    /// The runs of `run_task` whose end the conversation does not tell.
    pub fn runs(&self) -> Vec<Run> {
        let all = self.window();
        let calls = (self.base..).zip(&self.items).filter_map(|(i, item)| {
            let Item::Tool(t) = item else { return None };
            Some((i, run_of(t)?))
        });
        calls
            .filter(|(i, run)| end_note(all, *i, &run.id).is_none())
            .map(|(_, run)| run)
            .collect()
    }

    pub fn end_of(&self, at: usize, run: &Run) -> Option<Note> {
        end_note(self.window(), at, &run.id)
    }
}

fn details(page: &TranscriptPage) -> Details {
    let mine = page.items.iter();
    let mine = mine.filter(|i| matches!(&i.item, Item::User { system: None, .. }));
    Details {
        artifacts: page.artifacts.clone(),
        sizes: page.image_sizes.clone(),
        copies: mine
            .map(|i| (i.index, page.checkpoints.contains(&i.index)))
            .collect(),
    }
}

/// A drawing an agent wrote, as a picture.
pub fn drawing(svg: &str) -> Img {
    Img::new("image/svg+xml", svg.as_bytes().to_vec())
}

fn drawings(said: &str) -> Vec<Img> {
    if !said.contains("```svg") {
        return Vec::new();
    }
    let all = moe_core::segments(said).into_iter();
    all.filter_map(|s| match s {
        Segment::Svg(svg) => Some(drawing(&svg)),
        _ => None,
    })
    .collect()
}

/// Nothing on screen says that the agent works, going by the last item: no words come, no step runs, nothing waits for the person.
pub fn is_silent(last: &Item) -> bool {
    match last {
        Item::Tool(t) => !t.status.is_live(),
        Item::Thought { text, .. } => text.trim().is_empty(),
        Item::Agent { .. } => false,
        Item::Permission(p) => p.answer.is_some(),
        Item::Compact { done, .. } => *done,
        _ => true,
    }
}

/// The same while no turn goes on: the last thought and the last answer are over.
pub fn is_past(last: &Item) -> bool {
    matches!(last, Item::Thought { .. } | Item::Agent { .. }) || is_silent(last)
}

/// The name of an agent by its code, as `moe_acp::AgentKind` has it (a test of moe-app compares them). One this version does not know is
/// shown by its code.
pub fn agent_name(code: &str) -> &str {
    match code {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "agy" => "Antigravity",
        other => other,
    }
}

/// It may start a run of `run_task`, or tell the end of one.
pub fn is_about_a_run(item: &Item) -> bool {
    match item {
        Item::Tool(t) => t.name.as_deref() == Some(RUN_TASK),
        Item::User { system, .. } => system.as_deref() == Some("note"),
        _ => false,
    }
}
