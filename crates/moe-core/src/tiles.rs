//! The tile layout of a session, after Claude Desktop's side-pane store
//! (epitaxy.sidePaneStore.v1): a tree of tiles and stacks. The chat is a tile like any
//! other; opening a pane inserts its tile with the size that kind had last time
//! (`last_flex`), splitters move flex between neighbours, and every session keeps its own
//! layout.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pane {
    Chat,
    /// Nothing chosen yet: the list of panes (Claude's empty side pane).
    Picker,
    Changes,
    Browser,
    Terminal,
    Side,
    Tasks,
    Design,
    /// Task Manager: CPU, RAM and disk per session.
    Resources,
    Artifact,
    Plugin,
    /// What the session is doing. Only the Rune app has it as a pane; here it is the inspector.
    Activity,
}

impl Pane {
    /// Panes the user can open, in Claude's menu order.
    pub const MENU: [Pane; 7] = [Pane::Changes, Pane::Browser, Pane::Terminal, Pane::Side, Pane::Tasks, Pane::Design, Pane::Resources];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    Row,
    Column,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Node {
    Tile { pane: Pane, flex: f32 },
    Stack { id: u64, dir: Dir, flex: f32, children: Vec<Node> },
}

impl Node {
    pub fn flex(&self) -> f32 {
        match self {
            Node::Tile { flex, .. } | Node::Stack { flex, .. } => *flex,
        }
    }

    fn set_flex(&mut self, f: f32) {
        match self {
            Node::Tile { flex, .. } | Node::Stack { flex, .. } => *flex = f,
        }
    }
}

/// Where a pane lives: a tab of the side dock, its own tile beside the dock, a floating popup, or nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Dock,
    Tile,
    Popup,
    Closed,
}

/// A popup's frame in the content area, in pixels; `pos` is `None` until moved (centred).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub pos: Option<(f32, f32)>,
    pub size: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Popup {
    pub pane: Pane,
    pub frame: Frame,
}

/// The smallest a popup can be resized to.
pub const POPUP_MIN: (f32, f32) = (320., 220.);

impl Frame {
    /// The Task Manager is wide; the rest are about a dock's size.
    pub fn default_for(pane: Pane) -> Frame {
        Frame { pos: None, size: if pane == Pane::Resources { (720., 520.) } else { (560., 420.) } }
    }

    /// The frame as (x, y, w, h) inside a window of `win`: the size within `POPUP_MIN..=win`, the
    /// position kept fully inside (so a shrunk window never strands a popup), centred when unset.
    pub fn clamped(self, win: (f32, f32)) -> (f32, f32, f32, f32) {
        let win = (win.0.max(0.), win.1.max(0.));
        let w = self.size.0.max(POPUP_MIN.0).min(win.0);
        let h = self.size.1.max(POPUP_MIN.1).min(win.1);
        let (x, y) = self.pos.map_or(((win.0 - w) / 2., (win.1 - h) / 2.), |(x, y)| (x.clamp(0., win.0 - w), y.clamp(0., win.1 - h)));
        (x, y, w, h)
    }
}

/// The smallest share a tile can be dragged down to.
pub const MIN_FLEX: f32 = 0.15;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub root: Node,
    next_id: u64,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    last_slots: HashMap<Pane, (usize, f32)>,
    #[serde(default)]
    last_side: Option<f32>,
    #[serde(default)]
    pub artifact: Option<(String, Option<u32>)>,
    #[serde(default)]
    pub plugin_view: Option<(String, String)>,
    /// Active tab in the side dock when `side_split` is false (card #37).
    #[serde(default)]
    pub active_tab: Option<Pane>,
    /// False = tabbed side dock (default); true = split side-by-side panes.
    #[serde(default)]
    pub side_split: bool,
    /// Panes popped out of the dock into their own tile (a one-pane column beside the dock).
    #[serde(default)]
    tiled: Vec<Pane>,
    /// Floating popups, back to front.
    #[serde(default)]
    pub popups: Vec<Popup>,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            root: Node::Stack { id: 1, dir: Dir::Row, flex: 1., children: vec![Node::Tile { pane: Pane::Chat, flex: 1. }] },
            next_id: 2,
            hidden: false,
            last_slots: HashMap::new(),
            last_side: None,
            artifact: None,
            plugin_view: None,
            active_tab: None,
            side_split: false,
            tiled: vec![],
            popups: vec![],
        }
    }
}

/// A column that holds the dock's tabs (as opposed to a popped-out tile's own column).
fn is_dock(n: &Node, tiled: &[Pane]) -> bool {
    match n {
        Node::Stack { dir: Dir::Column, children, .. } => !matches!(children.as_slice(), [Node::Tile { pane, .. }] if tiled.contains(pane)),
        _ => false,
    }
}

impl Layout {
    pub fn panes(&self) -> Vec<Pane> {
        fn walk(n: &Node, out: &mut Vec<Pane>) {
            match n {
                Node::Tile { pane, .. } => out.push(*pane),
                Node::Stack { children, .. } => children.iter().for_each(|c| walk(c, out)),
            }
        }
        let mut v = vec![];
        walk(&self.root, &mut v);
        v
    }

    pub fn has(&self, p: Pane) -> bool {
        self.panes().contains(&p)
    }

    pub fn side_panes(&self) -> Vec<Pane> {
        self.panes().into_iter().filter(|p| *p != Pane::Chat && !self.tiled.contains(p)).collect()
    }

    pub fn active_side_pane(&self) -> Option<Pane> {
        let side = self.side_panes();
        self.active_tab.filter(|t| side.contains(t)).or_else(|| side.first().copied())
    }

    pub fn focus_tab(&mut self, p: Pane) {
        if self.has(p) {
            self.hidden = false;
            self.active_tab = Some(p);
        }
    }

    pub fn close_pane(&mut self, p: Pane) {
        self.close_popup(p);
        if self.has(p) {
            self.remove(p);
            if self.active_tab == Some(p) {
                self.active_tab = self.side_panes().first().copied();
            }
        }
    }

    pub fn toggle_side_split(&mut self) {
        self.side_split = !self.side_split;
    }

    /// True when `p` is currently visible on screen (respecting tabbed mode).
    pub fn visible(&self, p: Pane) -> bool {
        if self.is_popup(p) {
            return true;
        }
        if !self.shows(p) {
            return false;
        }
        if p == Pane::Chat || self.side_split || self.is_tiled(p) {
            return true;
        }
        self.active_side_pane() == Some(p)
    }

    /// Shows a hidden pane, opens a closed pane, focuses an inactive tab, or closes an active pane.
    pub fn toggle(&mut self, p: Pane, last_flex: f32) -> bool {
        if self.close_popup(p) {
            return false;
        }
        // The Task Manager opens as a popup unless the user docked it.
        if p == Pane::Resources && !self.has(p) {
            self.pop_out(p);
            return true;
        }
        let was_hidden = std::mem::take(&mut self.hidden);
        if self.has(p) {
            if was_hidden {
                self.active_tab = Some(p);
                return true;
            }
            if !self.side_split && !self.is_tiled(p) && self.side_panes().len() > 1 && self.active_side_pane() != Some(p) {
                self.active_tab = Some(p);
                return true;
            }
            self.remove(p);
            if self.active_tab == Some(p) {
                self.active_tab = self.side_panes().first().copied();
            }
            return false;
        }
        if self.has(Pane::Picker) {
            self.replace(Pane::Picker, p);
            self.active_tab = Some(p);
            return true;
        }

        self.insert_dock(p, last_flex);
        true
    }

    /// Adds `p` as a tab of the dock column, creating the column beside the chat when there is none.
    fn insert_dock(&mut self, p: Pane, last_flex: f32) {
        let Node::Stack { children, .. } = &mut self.root else { return };
        let slot = self.last_slots.get(&p).copied();
        let tiled = &self.tiled;
        if let Some(Node::Stack { children: col, .. }) = children.iter_mut().find(|c| is_dock(c, tiled)) {
            let (index, flex) = slot.unwrap_or((col.len(), 1.));
            col.insert(index.min(col.len()), Node::Tile { pane: p, flex });
        } else {
            let id = self.next_id;
            self.next_id += 1;
            let chat = children.iter().find(|c| matches!(c, Node::Tile { pane: Pane::Chat, .. })).map_or(1., Node::flex);
            let flex = self.last_side.unwrap_or(last_flex).max(MIN_FLEX) * chat;
            children.push(Node::Stack { id, dir: Dir::Column, flex, children: vec![Node::Tile { pane: p, flex: slot.map_or(1., |(_, f)| f) }] });
        }
        self.active_tab = Some(p);
    }

    pub fn is_popup(&self, p: Pane) -> bool {
        self.popups.iter().any(|x| x.pane == p)
    }

    pub fn is_tiled(&self, p: Pane) -> bool {
        self.tiled.contains(&p)
    }

    pub fn placement(&self, p: Pane) -> Placement {
        if self.is_popup(p) {
            Placement::Popup
        } else if self.is_tiled(p) && self.has(p) {
            Placement::Tile
        } else if self.has(p) {
            Placement::Dock
        } else {
            Placement::Closed
        }
    }

    /// Drops a popup; true when there was one.
    pub fn close_popup(&mut self, p: Pane) -> bool {
        let n = self.popups.len();
        self.popups.retain(|x| x.pane != p);
        self.popups.len() != n
    }

    /// Takes `p` out of the tree or the popups, wherever it is.
    fn detach(&mut self, p: Pane) {
        self.close_popup(p);
        if self.has(p) {
            self.remove(p);
            if self.active_tab == Some(p) {
                self.active_tab = self.side_panes().first().copied();
            }
        }
    }

    /// Floats `p` over the window (or raises it when already floating). The pane itself is moved, not rebuilt.
    pub fn pop_out(&mut self, p: Pane) {
        if matches!(p, Pane::Chat | Pane::Picker) {
            return;
        }
        let frame = self.popups.iter().find(|x| x.pane == p).map_or_else(|| Frame::default_for(p), |x| x.frame);
        self.detach(p);
        self.popups.push(Popup { pane: p, frame });
        tracing::info!(pane = ?p, "pane placed as a popup");
    }

    /// Moves `p` out of the tab bar (or a popup) into its own tile beside the dock.
    pub fn make_tile(&mut self, p: Pane, last_flex: f32) {
        if matches!(p, Pane::Chat | Pane::Picker) || self.placement(p) == Placement::Tile {
            return;
        }
        self.detach(p);
        self.hidden = false;
        let id = self.next_id;
        self.next_id += 1;
        let Node::Stack { children, .. } = &mut self.root else { return };
        let chat = children.iter().find(|c| matches!(c, Node::Tile { pane: Pane::Chat, .. })).map_or(1., Node::flex);
        children.push(Node::Stack { id, dir: Dir::Column, flex: self.last_side.unwrap_or(last_flex).max(MIN_FLEX) * chat, children: vec![Node::Tile { pane: p, flex: 1. }] });
        self.tiled.push(p);
        tracing::info!(pane = ?p, "pane placed as a tile");
    }

    /// Brings a popup or tile back as a tab of the dock.
    pub fn send_to_dock(&mut self, p: Pane, last_flex: f32) {
        if matches!(p, Pane::Chat | Pane::Picker) || self.placement(p) == Placement::Dock {
            return;
        }
        self.detach(p);
        self.hidden = false;
        self.insert_dock(p, last_flex);
        tracing::info!(pane = ?p, "pane moved to the dock");
    }

    /// Stores a popup's frame after a drag or resize.
    pub fn set_popup_frame(&mut self, p: Pane, frame: Frame) {
        if let Some(x) = self.popups.iter_mut().find(|x| x.pane == p) {
            x.frame = frame;
        }
    }

    /// Brings a popup to the front.
    pub fn raise_popup(&mut self, p: Pane) {
        if let Some(i) = self.popups.iter().position(|x| x.pane == p)
            && i + 1 != self.popups.len()
        {
            let x = self.popups.remove(i);
            self.popups.push(x);
        }
    }

    /// The toolbar hides the dock while retaining its panes, or displays the picker.
    pub fn toggle_side(&mut self, last_flex: f32) {
        if self.side_open() {
            self.hidden = true;
        } else if self.hidden {
            self.hidden = false;
        } else {
            self.toggle(Pane::Picker, last_flex);
        }
    }

    pub fn side_open(&self) -> bool {
        !self.hidden && self.panes().iter().any(|p| *p != Pane::Chat)
    }

    pub fn shows(&self, p: Pane) -> bool {
        (!self.hidden && self.has(p)) || self.is_popup(p)
    }

    fn replace(&mut self, from: Pane, to: Pane) {
        fn walk(n: &mut Node, from: Pane, to: Pane, weight: Option<f32>) {
            match n {
                Node::Tile { pane, flex } if *pane == from => {
                    *pane = to;
                    if let Some(weight) = weight {
                        *flex = weight;
                    }
                }
                Node::Tile { .. } => {}
                Node::Stack { children, .. } => children.iter_mut().for_each(|c| walk(c, from, to, weight)),
            }
        }
        let weight = self.last_slots.get(&to).map(|(_, flex)| *flex);
        walk(&mut self.root, from, to, weight);
    }

    fn remove(&mut self, p: Pane) {
        fn walk(n: &mut Node, p: Pane) -> Option<(usize, f32)> {
            let Node::Stack { children, .. } = n else { return None };
            if let Some(i) = children.iter().position(|c| matches!(c, Node::Tile { pane, .. } if *pane == p)) {
                return Some((i, children.remove(i).flex()));
            }
            let slot = children.iter_mut().find_map(|c| walk(c, p));
            children.retain(|c| !matches!(c, Node::Stack { children, .. } if children.is_empty()));
            slot
        }
        self.last_side = self.side_flex().or(self.last_side);
        let was_tiled = self.is_tiled(p);
        self.tiled.retain(|x| *x != p);
        if let Some(slot) = walk(&mut self.root, p)
            && !was_tiled
        {
            self.last_slots.insert(p, slot);
        }
    }

    /// The side column's flex relative to the chat, independent of the split's total weight.
    pub fn side_flex(&self) -> Option<f32> {
        let Node::Stack { children, .. } = &self.root else { return None };
        let chat = children.iter().find(|c| matches!(c, Node::Tile { pane: Pane::Chat, .. }))?.flex();
        let side = children.iter().find(|c| is_dock(c, &self.tiled))?.flex();
        (chat > 0.).then(|| side / chat)
    }

    /// Moves the splitter after child `index` of stack `stack` so it sits at `frac`
    /// (0..1) of the stack's length. Neighbours share their flex; none goes below `MIN_FLEX`.
    pub fn drag(&mut self, stack: u64, index: usize, frac: f32) {
        fn find(n: &mut Node, id: u64) -> Option<&mut Vec<Node>> {
            let Node::Stack { id: sid, children, .. } = n else { return None };
            if *sid == id {
                return Some(children);
            }
            children.iter_mut().find_map(|c| find(c, id))
        }
        let Some(children) = find(&mut self.root, stack) else { return };
        if index + 1 >= children.len() {
            return;
        }
        let total: f32 = children.iter().map(Node::flex).sum();
        let before: f32 = children[..index].iter().map(Node::flex).sum();
        let pair = children[index].flex() + children[index + 1].flex();
        if !frac.is_finite() || pair <= 0. {
            return;
        }
        let min = (MIN_FLEX * total).min(pair / 2.);
        let a = (frac.clamp(0., 1.) * total - before).clamp(min, pair - min);
        children[index].set_flex(a);
        children[index + 1].set_flex(pair - a);
    }

    /// Stack ids, for the renderer.
    pub fn alloc_ids(&mut self) {
        fn walk(n: &mut Node, next: &mut u64) {
            if let Node::Stack { id, children, .. } = n {
                if *id == 0 {
                    *id = *next;
                    *next += 1;
                }
                children.iter_mut().for_each(|c| walk(c, next));
            }
        }
        let mut next = self.next_id;
        walk(&mut self.root, &mut next);
        self.next_id = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panes_open_in_a_side_column_and_close_back_to_the_chat() {
        let mut l = Layout::default();
        assert!(!l.side_open());
        l.toggle_side(0.6);
        assert_eq!(l.panes(), [Pane::Chat, Pane::Picker]);
        l.toggle(Pane::Terminal, 0.6);
        assert_eq!(l.panes(), [Pane::Chat, Pane::Terminal], "the picker becomes the pane");
        l.toggle(Pane::Browser, 0.6);
        assert_eq!(l.panes(), [Pane::Chat, Pane::Terminal, Pane::Browser]);
        assert_eq!(l.active_side_pane(), Some(Pane::Browser));
        assert_eq!(l.side_flex(), Some(0.6));
        // In tabbed mode, toggling an inactive pane focuses its tab; toggling again closes it.
        assert!(l.toggle(Pane::Terminal, 0.6));
        assert_eq!(l.active_side_pane(), Some(Pane::Terminal));
        assert!(!l.toggle(Pane::Terminal, 0.6));
        assert_eq!(l.active_side_pane(), Some(Pane::Browser));
        assert!(!l.toggle(Pane::Browser, 0.6));
        assert_eq!(l.panes(), [Pane::Chat]);
        assert!(!l.side_open());
    }

    #[test]
    fn tabbed_dock_switches_tabs_and_toggles_split_mode() {
        let mut l = Layout::default();
        l.toggle(Pane::Changes, 0.6);
        l.toggle(Pane::Tasks, 0.6);
        assert!(!l.side_split);
        assert!(l.visible(Pane::Tasks));
        assert!(!l.visible(Pane::Changes));
        l.focus_tab(Pane::Changes);
        assert!(l.visible(Pane::Changes));
        assert!(!l.visible(Pane::Tasks));
        l.toggle_side_split();
        assert!(l.side_split);
        assert!(l.visible(Pane::Changes) && l.visible(Pane::Tasks));
        l.close_pane(Pane::Changes);
        assert_eq!(l.active_side_pane(), Some(Pane::Tasks));
    }

    #[test]
    fn dragging_moves_flex_between_neighbours_with_a_floor() {
        let mut l = Layout::default();
        l.toggle(Pane::Changes, 1.);
        l.drag(1, 0, 0.75);
        let Node::Stack { children, .. } = &l.root else { panic!() };
        let (a, b) = (children[0].flex(), children[1].flex());
        assert!((a / (a + b) - 0.75).abs() < 1e-4, "{a} {b}");
        l.drag(1, 0, 0.99);
        let Node::Stack { children, .. } = &l.root else { panic!() };
        assert!(children[1].flex() >= MIN_FLEX * 2. - 1e-4);
    }

    #[test]
    fn hiding_and_reopening_preserves_panes_and_splitters() {
        let mut l = Layout::default();
        l.toggle(Pane::Terminal, 0.6);
        l.toggle(Pane::Tasks, 0.6);
        l.drag(1, 0, 0.60);
        l.drag(2, 0, 0.28);
        let shown = l.root.clone();

        l.toggle_side(1.);
        assert!(!l.side_open());
        assert!(!l.shows(Pane::Terminal));
        let mut l: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert!(l.toggle(Pane::Terminal, 1.));
        assert_eq!(l.root, shown);
        assert!(l.shows(Pane::Tasks));
        l.toggle(Pane::Terminal, 1.);
        l.toggle(Pane::Terminal, 1.);
        assert_eq!(l.root, shown, "a closed pane returns to its own slot");
    }

    #[test]
    fn restores_old_layouts_and_remembers_side_width_after_last_close() {
        let mut l: Layout = serde_json::from_str(r#"{"root":{"kind":"stack","id":1,"dir":"row","flex":1,"children":[{"kind":"tile","pane":"chat","flex":1}]},"next_id":2}"#).unwrap();
        l.toggle(Pane::Terminal, 0.6);
        l.drag(1, 0, 0.70);
        let width = l.side_flex();
        l.toggle(Pane::Terminal, 0.6);
        l.toggle(Pane::Tasks, 2.);
        assert_eq!(l.side_flex(), width);
    }

    #[test]
    fn layouts_round_trip_as_json() {
        let mut l = Layout::default();
        l.toggle(Pane::Side, 0.5);
        let back: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
    }

    fn dock_of_two() -> Layout {
        let mut l = Layout::default();
        l.toggle(Pane::Changes, 0.6);
        l.toggle(Pane::Tasks, 0.6);
        l
    }

    #[test]
    fn a_pane_moves_between_dock_popup_and_tile() {
        let mut l = dock_of_two();
        assert_eq!(l.placement(Pane::Tasks), Placement::Dock);

        l.pop_out(Pane::Tasks);
        assert_eq!(l.placement(Pane::Tasks), Placement::Popup);
        assert!(!l.has(Pane::Tasks) && l.visible(Pane::Tasks) && l.shows(Pane::Tasks));
        assert_eq!(l.side_panes(), [Pane::Changes], "the tab left the bar");
        assert_eq!(l.active_side_pane(), Some(Pane::Changes));

        l.make_tile(Pane::Tasks, 0.6);
        assert_eq!(l.placement(Pane::Tasks), Placement::Tile);
        assert_eq!(l.popups.len(), 0);
        assert_eq!(l.side_panes(), [Pane::Changes], "a tile is not a tab");
        assert!(l.visible(Pane::Tasks));
        assert!(l.side_flex().is_some());

        l.send_to_dock(Pane::Tasks, 0.6);
        assert_eq!(l.placement(Pane::Tasks), Placement::Dock);
        assert_eq!(l.side_panes(), [Pane::Changes, Pane::Tasks]);
        assert_eq!(l.active_side_pane(), Some(Pane::Tasks));
        let Node::Stack { children, .. } = &l.root else { panic!() };
        assert_eq!(children.len(), 2, "the tile's column is gone");

        l.make_tile(Pane::Changes, 0.6);
        l.pop_out(Pane::Changes);
        l.send_to_dock(Pane::Changes, 0.6);
        assert_eq!(l.placement(Pane::Changes), Placement::Dock);
    }

    #[test]
    fn the_last_dock_pane_can_leave_and_a_tile_toggles_closed() {
        let mut l = Layout::default();
        l.toggle(Pane::Terminal, 0.6);
        l.make_tile(Pane::Terminal, 0.6);
        assert!(l.side_open());
        assert!(l.visible(Pane::Terminal));
        assert!(!l.toggle(Pane::Terminal, 0.6), "toggling a visible tile closes it");
        assert_eq!(l.panes(), [Pane::Chat]);
        // A tile that was closed returns to the dock, not to a tile column.
        l.toggle(Pane::Terminal, 0.6);
        assert_eq!(l.placement(Pane::Terminal), Placement::Dock);

        l.pop_out(Pane::Terminal);
        assert!(!l.side_open(), "the dock is empty while its only pane floats");
        assert!(!l.toggle(Pane::Terminal, 0.6), "toggling a popup closes it");
        assert_eq!(l.placement(Pane::Terminal), Placement::Closed);
    }

    #[test]
    fn the_task_manager_opens_as_a_popup_unless_docked() {
        let mut l = Layout::default();
        assert!(l.toggle(Pane::Resources, 0.6));
        assert_eq!(l.placement(Pane::Resources), Placement::Popup);
        assert_eq!(l.popups[0].frame.size, (720., 520.));
        assert!(!l.side_open());
        l.send_to_dock(Pane::Resources, 0.6);
        assert_eq!(l.placement(Pane::Resources), Placement::Dock);
        assert!(!l.toggle(Pane::Resources, 0.6), "docked: the toggle closes it as before");
        assert_eq!(l.placement(Pane::Resources), Placement::Closed);
    }

    #[test]
    fn popups_keep_their_frame_stack_and_round_trip() {
        let mut l = dock_of_two();
        l.pop_out(Pane::Tasks);
        l.pop_out(Pane::Changes);
        l.set_popup_frame(Pane::Tasks, Frame { pos: Some((10., 20.)), size: (400., 300.) });
        l.raise_popup(Pane::Tasks);
        assert_eq!(l.popups.iter().map(|x| x.pane).collect::<Vec<_>>(), [Pane::Changes, Pane::Tasks]);
        l.make_tile(Pane::Changes, 0.6);
        let back: Layout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        assert_eq!(back.placement(Pane::Changes), Placement::Tile);
        assert_eq!(back.popups[0].frame.pos, Some((10., 20.)));
        // Popping out again keeps the frame the popup had.
        let mut l = back;
        l.pop_out(Pane::Tasks);
        assert_eq!(l.popups[0].frame.size, (400., 300.));
    }

    #[test]
    fn old_layouts_have_no_popups_or_tiles() {
        let l: Layout = serde_json::from_str(r#"{"root":{"kind":"stack","id":1,"dir":"row","flex":1,"children":[{"kind":"tile","pane":"chat","flex":1}]},"next_id":2}"#).unwrap();
        assert!(l.popups.is_empty() && !l.is_tiled(Pane::Tasks));
    }

    #[test]
    fn popup_frames_are_clamped_inside_the_window() {
        let win = (1000., 700.);
        let centred = Frame::default_for(Pane::Resources).clamped(win);
        assert_eq!(centred, (140., 90., 720., 520.));
        let f = |pos, size| Frame { pos, size }.clamped(win);
        assert_eq!(f(Some((-50., -9.)), (400., 300.)), (0., 0., 400., 300.));
        assert_eq!(f(Some((900., 650.)), (400., 300.)), (600., 400., 400., 300.));
        assert_eq!(f(Some((5., 5.)), (10., 10.)), (5., 5., POPUP_MIN.0, POPUP_MIN.1), "never below the minimum");
        assert_eq!(f(None, (5000., 5000.)), (0., 0., 1000., 700.), "never larger than the window");
        // A window smaller than the minimum still yields a frame inside it.
        assert_eq!(Frame::default_for(Pane::Tasks).clamped((200., 100.)), (0., 0., 200., 100.));
    }
}
