//! What every screen must respect, checked on what is really drawn: one form for all of them, so a button needs no test of its own.
//!
//! In a test and in the window of made-up data a broken rule stops everything ([`hold`]) and says the scene and the item. In the person's window
//! ([`watch`]) it is only logged, once per place, and nothing stops. What is logged is made of words written in the source (`&'static str`), never
//! of a key, a name or a text of the screen: those have folders, titles and people in them.

use std::collections::HashSet;
use std::fmt;

use rune::{ElementInfo, Runtime};

use crate::values::{HIT_MIN, ROUNDING};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    TextCut,
    OutOfSight,
    TooSmall,
    NoName,
    /// It is neither an action of the registry nor one of the parts the screen says it has.
    Unknown,
    TwoFocused,
    TwoOpen,
    /// The loading indicator is there together with what it stands for.
    LoadingOverOld,
    KeyTwice,
}

impl Rule {
    pub fn says(self) -> &'static str {
        match self {
            Rule::TextCut => "a text is cut",
            Rule::OutOfSight => "something to press is out of sight and no scrolling reaches it",
            Rule::TooSmall => "something to press is too small",
            Rule::NoName => "something to press has no name",
            Rule::Unknown => "a button is of no known action",
            Rule::TwoFocused => "two parts have the focus",
            Rule::TwoOpen => "two menus or dialogs are open",
            Rule::LoadingOverOld => "something still loads beside what was loaded",
            Rule::KeyTwice => "two parts have the same key",
        }
    }
}

/// What a screen says of a part it can be pressed on, found by its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// Written in the source: this is what the log has instead of the key.
    pub name: &'static str,
    /// Its words are a person's (a branch, a group), so a long one may end in an ellipsis. Ours have to fit.
    pub theirs: bool,
    /// It may be smaller than the rest: the same is done in another, larger way.
    pub small: bool,
}

impl Part {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            theirs: false,
            small: false,
        }
    }

    pub const fn theirs(name: &'static str) -> Self {
        Self {
            theirs: true,
            ..Self::new(name)
        }
    }

    pub const fn small(name: &'static str) -> Self {
        Self {
            small: true,
            ..Self::new(name)
        }
    }
}

/// The part with this key; `None` when the screen knows of none.
pub type Parts = fn(&str) -> Option<Part>;

pub struct Broken {
    pub rule: Rule,
    /// Where, from the outside in, in words of the source only.
    pub place: Vec<&'static str>,
    /// Which one, for a test: it may have anything in it, so it is never logged.
    item: String,
}

impl Broken {
    /// All that a log may have of it.
    pub fn line(&self) -> String {
        format!("{}: {}", self.rule.says(), self.place.join(" > "))
    }
}

/// For a test.
impl fmt::Debug for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.line(), self.item)
    }
}

/// The `trace_name` of what cuts a text on purpose and has a way to show all of it.
pub const CUT: &str = "cut";

/// The name of what stands for something still loading, and of one line of a list.
pub(crate) const LOADING: &str = "loading";
pub(crate) const LINE_OF_LIST: &str = "line";

/// Roles a person presses.
const PRESSED: [&str; 7] = [
    "button",
    "menuitem",
    "menuitemradio",
    "tab",
    "switch",
    "option",
    "treeitem",
];
const OPEN: [&str; 3] = ["menu", "dialog", "alertdialog"];
/// What was loaded, whatever it is.
const LOADED: [&str; 2] = ["tree", "log"];

struct Screen<'a> {
    all: &'a [ElementInfo],
    parts: Parts,
    broken: Vec<Broken>,
}

impl<'a> Screen<'a> {
    /// This one and all it is in, from the inside out.
    fn up(&self, e: &'a ElementInfo) -> impl Iterator<Item = &'a ElementInfo> + use<'a> {
        let all = self.all;
        std::iter::successors(Some(e), |e| all.get(e.parent?))
    }

    fn part(&self, e: &ElementInfo) -> Option<Part> {
        (self.parts)(e.key.as_deref()?)
    }

    fn place(&self, e: &'a ElementInfo) -> Vec<&'static str> {
        let named = |e: &ElementInfo| {
            let part = self.part(e).map(|p| p.name).or(e.trace_name);
            part.or_else(|| {
                let says = !matches!(e.role, "" | "none" | "group" | "generic");
                says.then_some(e.role)
            })
        };
        let mut place: Vec<_> = self.up(e).filter_map(named).collect();
        place.dedup();
        place.reverse();
        place
    }

    fn breaks(&mut self, rule: Rule, e: &'a ElementInfo) {
        let named = e.key.as_deref().unwrap_or(&e.path);
        let said = e.text.as_deref().or(e.label.as_deref()).unwrap_or_default();
        self.broken.push(Broken {
            rule,
            place: self.place(e),
            item: format!(
                "{named} {said:?} at {:?}, seen {:?}, text {:?}, in {}",
                e.rect, e.visible, e.text_size, e.path
            ),
        });
    }

    /// Whether it is, on this axis, in something that scrolls.
    fn scrolls(&self, e: &'a ElementInfo, axis: usize) -> bool {
        self.up(e)
            .skip(1)
            // A conversation scrolls by its own rows.
            .any(|up| up.scroll_axes[axis] || (axis == 1 && up.role == "log"))
    }

    fn text(&mut self, e: &'a ElementInfo) {
        let Some([wide, high]) = e.text_size else {
            return;
        };
        // Rune keeps some words there, faded out, until they are needed.
        let unseen = e.opacity * e.layer_opacity <= 0.0;
        if unseen || e.text.as_deref().is_none_or(str::is_empty) {
            return;
        }
        if self.up(e).any(|up| up.trace_name == Some(CUT)) {
            return;
        }
        if e.truncate {
            // An ellipsis is on purpose. In something to press, whose words are ours, it still hides what it does.
            let held = self.up(e).find(|up| PRESSED.contains(&up.role));
            let ours = held.and_then(|h| self.part(h)).is_some_and(|p| !p.theirs);
            if e.text_cut && ours {
                self.breaks(Rule::TextCut, e);
            }
            return;
        }
        let [left, top, right, bottom] = e.inset;
        let room = [e.rect[2] - left - right, e.rect[3] - top - bottom];
        let over = [wide - room[0], high - room[1]];
        let hidden = [e.rect[2] - e.visible[2], e.rect[3] - e.visible[3]];
        let cut = (0..2).any(|axis| {
            let lost = over[axis].max(hidden[axis]) > ROUNDING;
            lost && !self.scrolls(e, axis)
        });
        if cut {
            self.breaks(Rule::TextCut, e);
        }
    }

    fn pressed(&mut self, e: &'a ElementInfo, window: [f32; 4]) {
        let part = self.part(e);
        // A row of a list is known by its list; the others are found by their key.
        if part.is_none() && !matches!(e.role, "treeitem" | "option" | "tab" | "switch") {
            self.breaks(Rule::Unknown, e);
        }
        let name = e.accessible_name.as_deref().or(e.label.as_deref());
        if name.is_none_or(|n| n.trim().is_empty()) {
            self.breaks(Rule::NoName, e);
        }
        let [_, _, w, h] = e.target;
        if !part.is_some_and(|p| p.small) && w.min(h) < HIT_MIN - ROUNDING {
            self.breaks(Rule::TooSmall, e);
        }
        let out = (0..2).any(|axis| {
            let (from, size) = (e.rect[axis], e.rect[axis + 2]);
            let past = from < window[axis] - ROUNDING
                || from + size > window[axis] + window[axis + 2] + ROUNDING;
            let clipped = size - e.visible[axis + 2] > ROUNDING;
            (past || clipped) && !self.scrolls(e, axis)
        });
        if out {
            self.breaks(Rule::OutOfSight, e);
        }
    }

    fn alone(&mut self) {
        let all = self.all;
        let still = || all.iter().filter(|e| !e.exiting);
        if let Some(second) = still().filter(|e| e.focused).nth(1) {
            self.breaks(Rule::TwoFocused, second);
        }
        // A menu opened from a menu is still one.
        let opens = |e: &ElementInfo| OPEN.contains(&e.role);
        let outer = |e: &'a ElementInfo| opens(e) && !self.up(e).skip(1).any(opens);
        if let Some(second) = still().filter(|e| outer(e)).nth(1) {
            self.breaks(Rule::TwoOpen, second);
        }
    }

    fn loading(&mut self) {
        let all = self.all;
        let still = || all.iter().filter(|e| !e.exiting);
        for bars in still().filter(|e| e.trace_name == Some(LOADING)) {
            // Several of them are together in one part that is busy; what is loaded takes the place of all of it.
            let whole = self.up(bars).filter(|e| e.busy).last().unwrap_or(bars);
            let Some(area) = whole.parent.and_then(|at| all.get(at)) else {
                continue;
            };
            let within =
                |e: &'a ElementInfo, of: &ElementInfo| self.up(e).any(|up| std::ptr::eq(up, of));
            let loaded = still().any(|e| {
                let is = LOADED.contains(&e.role) || e.trace_name == Some(LINE_OF_LIST);
                // The connections to choose from are the window's own, not something that loads.
                let own = self.up(e).any(|up| up.role == "list");
                is && !own && within(e, area) && !within(e, whole)
            });
            if loaded {
                self.breaks(Rule::LoadingOverOld, bars);
                return;
            }
        }
    }
}

/// The rules broken in what is drawn now. What is moving, coming or going is looked at when it is still.
pub fn broken<S: 'static>(rt: &Runtime<S>, parts: Parts) -> Vec<Broken> {
    let all = rt.elements();
    let window = all.first().map_or([0.0; 4], |root| root.rect);
    let mut screen = Screen {
        all: &all,
        parts,
        broken: Vec::new(),
    };
    for e in &all {
        if e.exiting || e.moving || e.scrolling || e.in_growing_row || e.virtual_extent {
            continue;
        }
        screen.text(e);
        // What is off is not pressed, but it has to be read and to be somewhere.
        if PRESSED.contains(&e.role) && !e.inert {
            screen.pressed(e, window);
        }
    }
    screen.alone();
    screen.loading();
    let mut broken = screen.broken;
    broken.extend(rt.duplicate_keys().iter().map(|twice| Broken {
        rule: Rule::KeyTwice,
        place: vec!["window"],
        item: twice.message.clone(),
    }));
    broken
}

/// For the tests and the window of made-up data: stops at the first screen that breaks a rule, and says all it breaks.
#[track_caller]
pub fn hold<S: 'static>(rt: &Runtime<S>, parts: Parts, scene: &str) {
    let broken = broken(rt, parts);
    assert!(broken.is_empty(), "in {scene}: {broken:#?}");
}

/// A second between two looks: a list that scrolls draws far more often than that, and the look goes over all that is drawn.
const EVERY: f64 = 1.0;

/// What was already said, by rule and place.
#[derive(Default)]
pub struct Said(HashSet<String>);

impl Said {
    /// The lines that were not said before.
    pub fn new_ones(&mut self, broken: &[Broken]) -> Vec<String> {
        let lines = broken.iter().map(Broken::line);
        lines.filter(|line| self.0.insert(line.clone())).collect()
    }
}

/// For the person's window, after each frame: it only logs, once per place.
pub fn watch<S: 'static>(parts: Parts) -> impl FnMut(&Runtime<S>) {
    let (mut said, mut next) = (Said::default(), 0.0);
    move |rt| {
        if rt.clock() < next {
            return;
        }
        next = rt.clock() + EVERY;
        for line in said.new_ones(&broken(rt, parts)) {
            // Shown even when nobody asked for a log.
            tracing::error!(what = line, "the screen breaks a rule");
        }
    }
}
