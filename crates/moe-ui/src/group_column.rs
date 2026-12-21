//! The group column (card #771): a narrow column of icons at the left of the sidebar, one per project group of card #735, with
//! "All" and "Pinned" on top. A click filters the sidebar to that group; a dot says a group has a worker running or a card waiting
//! for the user. It is an option (Settings › General › Appearance), off by default: off, nothing here is drawn and the sidebar is
//! the one of before.
//!
//! The measures are the proposal's (`design/propostas/coluna-grupos.figcraft`), in design units like every sidebar measure. The
//! colours are [`Pal`] tokens only. The filter is window state ([`crate::ui::Ui::group_filter`]): it is not saved, and the groups
//! keep the order of card #735 (this column does not reorder them).

use gpui::component::v_flex;
use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, svg};
use moe_core::ph;
use moe_core::sidebar_layout::{LayoutOp, Section, SidebarLayout, Slot};

use crate::chrome::BAR_H;
use crate::scale::{SP_2, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::sidebar_measures::ITEM_RADIUS;
use crate::theme::{Pal, z};

/// The column is 44 units wide (52.8 points; the proposal draws 52).
pub const COL_W: f32 = 44.;
/// An icon is a 30-unit square (36 points), 5 units apart (a 42-point pitch).
pub const TILE: f32 = 30.;
pub const TILE_GAP: f32 = 5.;
/// The activity dot is 6.7 units (8 points) inside a ring of the column's colour.
pub const DOT: f32 = 6.7;
const DOT_RING: f32 = 10.;

/// What the sidebar lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupFilter {
    /// Everything, as with the column off.
    #[default]
    All,
    /// Only the Pinned section.
    Pinned,
    /// Only the group at this position (card #735 names groups by position).
    Group(usize),
}

impl GroupFilter {
    /// The filter that can be shown over `layout`: a group that is no longer there (deleted here or by another client) is All.
    pub fn resolve(self, layout: &SidebarLayout) -> Self {
        match self {
            Self::Group(i) if i >= layout.groups.len() => Self::All,
            other => other,
        }
    }

    /// Whether a section is listed. All keeps every section, No group included; a filter keeps only its own.
    pub fn keeps(self, slot: Slot) -> bool {
        match self {
            Self::All => true,
            Self::Pinned => slot == Slot::Pinned,
            Self::Group(i) => slot == Slot::Group(i),
        }
    }

    /// A click on an icon: it becomes the filter, and a click on the one in use goes back to All.
    pub fn clicked(self, icon: Self) -> Self {
        if self == icon { Self::All } else { icon }
    }

    /// The filter after an edit of the groups, so it stays on the same group: a rename keeps the position, a move follows the
    /// group, and deleting the filtered group goes back to All. `layout` is the layout before the edit.
    pub fn after(self, op: &LayoutOp, layout: &SidebarLayout) -> Self {
        let Self::Group(at) = self else { return self };
        let mut next = layout.clone();
        if !op.apply(&mut next) {
            return self;
        }
        match *op {
            LayoutOp::DeleteGroup(i) if i == at => Self::All,
            LayoutOp::DeleteGroup(i) if i < at => Self::Group(at - 1),
            LayoutOp::MoveGroup(i, d) => {
                let to = i.saturating_add_signed(d);
                if i == at {
                    Self::Group(to)
                } else if to == at {
                    Self::Group(i)
                } else {
                    self
                }
            }
            _ => self,
        }
    }

    /// The suffix of the icon's debug selector.
    fn code(self) -> String {
        match self {
            Self::All => "all".into(),
            Self::Pinned => "pinned".into(),
            Self::Group(i) => i.to_string(),
        }
    }
}

/// What a group's dot says. Waiting wins: it is the one that needs the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// A session of the group is working.
    Working,
    /// A card of the group is in "needs you".
    Waiting,
}

impl Activity {
    /// From what the sidebar already knows of a group's sessions: `(working, its card waits for the user)` of each.
    pub fn of(sessions: impl IntoIterator<Item = (bool, bool)>) -> Option<Self> {
        let mut out = None;
        for (working, waiting) in sessions {
            if waiting {
                return Some(Self::Waiting);
            }
            if working {
                out = Some(Self::Working);
            }
        }
        out
    }

    fn color(self, p: Pal) -> gpui::Hsla {
        match self {
            Self::Working => p.acc,
            Self::Waiting => p.amber,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
        }
    }
}

/// The letter a group's icon shows: the first letter or digit of its name, in upper case ("?" when it has none).
pub fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect())
}

/// One icon of the column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub filter: GroupFilter,
    /// The name shown on hover.
    pub name: String,
    /// A Phosphor icon (All, Pinned) or `None` for the name's initial.
    pub icon: Option<&'static str>,
    pub activity: Option<Activity>,
}

/// The icons for `layout`, in order: All, Pinned, then the groups as card #735 orders them. `activity` answers for a section's
/// projects; All has no dot (it would repeat every other one).
pub fn entries(layout: &SidebarLayout, sections: &[Section], names: (String, String), activity: impl Fn(&[String]) -> Option<Activity>) -> Vec<Entry> {
    let of = |slot: Slot| sections.iter().find(|s| s.slot == slot).and_then(|s| activity(&s.projects));
    let mut out = vec![
        Entry { filter: GroupFilter::All, name: names.0, icon: Some(ph!("house")), activity: None },
        Entry { filter: GroupFilter::Pinned, name: names.1, icon: Some(ph!("bookmark-simple")), activity: of(Slot::Pinned) },
    ];
    out.extend(layout.groups.iter().enumerate().map(|(i, g)| Entry { filter: GroupFilter::Group(i), name: g.name.clone(), icon: None, activity: of(Slot::Group(i)) }));
    out
}

/// Applies a group edit and keeps the filter on the same group. The sidebar's group menu calls this, not `edit_layout`.
pub fn edit_groups<S: ShellActions + ShellReads>(shell: &mut S, op: LayoutOp, cx: &mut Context<S>) {
    let next = shell.ui().group_filter.after(&op, &shell.sidebar_layout());
    shell.ui_mut().group_filter = next;
    shell.edit_layout(op, cx);
}

fn tile<S: ShellActions + ShellReads>(n: usize, e: Entry, now: Option<GroupFilter>, p: Pal, cx: &mut Context<S>) -> AnyElement {
    let Entry { filter, name, icon, activity } = e;
    let (on, code_tab) = (now == Some(filter), now.is_some());
    let code = filter.code();
    let group = SharedString::from(format!("gcol-{code}"));
    let ink = if on { p.content } else { p.muted };
    let tip = name.clone();
    let glyph = match icon {
        Some(path) => svg().path(path).size(z(15.)).text_color(ink).when(!on, |s| s.group_hover(group.clone(), move |st| st.text_color(p.text))).into_any_element(),
        None => div().text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).child(initial(&name)).into_any_element(),
    };
    div()
        .id(("gcol", n))
        .group(group)
        .debug_selector({
            let code = code.clone();
            move || format!("gcol-{code}")
        })
        .relative()
        .flex_none()
        .size(z(TILE))
        .rounded(z(ITEM_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(ink)
        // In use: the neutral inverted tile. Otherwise a quiet fill that lightens under the pointer.
        .when(on, |d| d.bg(p.text).child(div().absolute().debug_selector(|| "gcol-active".into())))
        .when(!on, |d| d.bg(p.fill).hover(move |st| st.bg(p.sel).text_color(p.text)))
        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        .child(glyph)
        .when_some(activity, |d, a| {
            let off = z((DOT - DOT_RING) / 2. - 1.);
            d.child(
                div()
                    .absolute()
                    .right(off)
                    .bottom(off)
                    .size(z(DOT_RING))
                    .rounded_full()
                    .bg(p.chrome)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().debug_selector(move || format!("gcol-dot-{code}-{}", a.code())).size(z(DOT)).rounded_full().bg(a.color(p))),
            )
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            let ui = this.ui_mut();
            // In the Chat tab the click is a pick, never a toggle: it opens the Code tab on that group.
            ui.group_filter = if code_tab { ui.group_filter.clicked(filter) } else { filter };
            if !code_tab {
                this.set_tab(crate::tab::MainTab::Code, cx);
            }
            cx.notify();
        }))
        .into_any_element()
}

/// The column: under the title bar, on the sidebar's own surface, with a hairline at its right.
/// `now` is the filter in use, or `None` in the Chat tab: no icon is lit there, and a click goes to the Code tab with its filter.
pub fn column<S: ShellActions + ShellReads>(entries: Vec<Entry>, now: Option<GroupFilter>, p: Pal, cx: &mut Context<S>) -> AnyElement {
    let mut col = v_flex()
        .id("group-column")
        .debug_selector(|| "group-column".into())
        .flex_none()
        .w(z(COL_W))
        // Under the title bar, not behind it: the border would cross the window's traffic lights.
        .self_stretch()
        .mt(z(BAR_H))
        .pt(z(SP_2))
        .pb(z(SP_2))
        .gap(z(TILE_GAP))
        .items_center()
        .overflow_y_scroll()
        .border_r_1()
        .border_color(p.line);
    for (n, e) in entries.into_iter().enumerate() {
        let first_group = e.filter == GroupFilter::Group(0);
        if first_group {
            // All and Pinned are the app's; the groups under the rule are the user's.
            col = col.child(div().flex_none().w(z(17.)).h(gpui::px(1.)).bg(p.line));
        }
        col = col.child(tile(n, e, now, p, cx));
    }
    col.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> SidebarLayout {
        let mut l = SidebarLayout::default();
        for g in ["Empresa", "Pessoal", "Loja"] {
            l.create_group(g);
        }
        l.move_project("/work/proj-a", Slot::Group(0), None);
        l
    }

    #[test]
    fn a_filter_keeps_only_its_own_section_and_all_keeps_everything() {
        for slot in [Slot::Pinned, Slot::Group(0), Slot::Group(1), Slot::Ungrouped] {
            assert!(GroupFilter::All.keeps(slot));
            assert_eq!(GroupFilter::Pinned.keeps(slot), slot == Slot::Pinned);
            assert_eq!(GroupFilter::Group(1).keeps(slot), slot == Slot::Group(1));
        }
    }

    #[test]
    fn a_click_on_the_icon_in_use_goes_back_to_all() {
        assert_eq!(GroupFilter::All.clicked(GroupFilter::Group(1)), GroupFilter::Group(1));
        assert_eq!(GroupFilter::Group(1).clicked(GroupFilter::Group(1)), GroupFilter::All);
        assert_eq!(GroupFilter::Group(1).clicked(GroupFilter::Pinned), GroupFilter::Pinned);
        assert_eq!(GroupFilter::All.clicked(GroupFilter::All), GroupFilter::All);
    }

    #[test]
    fn the_filter_follows_its_group_through_a_rename_a_move_and_a_delete() {
        let l = layout();
        let f = GroupFilter::Group(1);
        assert_eq!(f.after(&LayoutOp::RenameGroup(1, "Casa".into()), &l), f, "a rename keeps the position");
        assert_eq!(f.after(&LayoutOp::MoveGroup(1, 1), &l), GroupFilter::Group(2), "moved down with its group");
        assert_eq!(f.after(&LayoutOp::MoveGroup(0, 1), &l), GroupFilter::Group(0), "the group above came down");
        assert_eq!(f.after(&LayoutOp::MoveGroup(2, 1), &l), f, "a move that did nothing");
        assert_eq!(f.after(&LayoutOp::DeleteGroup(1), &l), GroupFilter::All, "its group is gone");
        assert_eq!(f.after(&LayoutOp::DeleteGroup(0), &l), GroupFilter::Group(0), "the group above is gone");
        assert_eq!(f.after(&LayoutOp::DeleteGroup(2), &l), f);
        assert_eq!(GroupFilter::Pinned.after(&LayoutOp::DeleteGroup(0), &l), GroupFilter::Pinned);
    }

    #[test]
    fn a_filter_on_a_group_that_is_not_there_is_all() {
        let l = layout();
        assert_eq!(GroupFilter::Group(2).resolve(&l), GroupFilter::Group(2));
        assert_eq!(GroupFilter::Group(3).resolve(&l), GroupFilter::All);
        assert_eq!(GroupFilter::Group(0).resolve(&SidebarLayout::default()), GroupFilter::All);
        assert_eq!(GroupFilter::Pinned.resolve(&SidebarLayout::default()), GroupFilter::Pinned);
    }

    #[test]
    fn waiting_wins_over_working_and_quiet_sessions_have_no_dot() {
        assert_eq!(Activity::of([]), None);
        assert_eq!(Activity::of([(false, false)]), None);
        assert_eq!(Activity::of([(true, false), (false, false)]), Some(Activity::Working));
        assert_eq!(Activity::of([(true, false), (false, true)]), Some(Activity::Waiting));
        let p = Pal::new(true);
        assert_eq!(Activity::Working.color(p), p.acc);
        assert_eq!(Activity::Waiting.color(p), p.amber);
    }

    #[test]
    fn the_icons_are_all_pinned_and_the_groups_in_their_order() {
        let l = layout();
        let sections = l.sections(&["/work/proj-a".to_string(), "/work/proj-b".to_string()]);
        let es = entries(&l, &sections, ("All".into(), "Pinned".into()), |projects| projects.iter().any(|p| p == "/work/proj-a").then_some(Activity::Working));
        assert_eq!(es.iter().map(|e| e.filter).collect::<Vec<_>>(), [GroupFilter::All, GroupFilter::Pinned, GroupFilter::Group(0), GroupFilter::Group(1), GroupFilter::Group(2)]);
        assert_eq!(es.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["All", "Pinned", "Empresa", "Pessoal", "Loja"]);
        assert_eq!(es.iter().map(|e| e.activity).collect::<Vec<_>>(), [None, None, Some(Activity::Working), None, None], "All has no dot; an empty group neither");
        assert!(es[0].icon.is_some() && es[1].icon.is_some() && es[2].icon.is_none());
    }

    #[test]
    fn the_initial_is_the_first_letter_in_upper_case() {
        assert_eq!(initial("empresa"), "E");
        assert_eq!(initial("  loja"), "L");
        assert_eq!(initial("ß"), "SS");
        assert_eq!(initial("—"), "?");
        assert_eq!(initial(""), "?");
    }

    #[test]
    fn the_measures_are_the_proposals() {
        let pt = crate::sidebar_measures::points;
        assert!((pt(COL_W) - 52.).abs() <= 1., "column {}", pt(COL_W));
        assert!((pt(TILE) - 36.).abs() < 0.1 && (pt(TILE + TILE_GAP) - 42.).abs() < 0.1);
        assert!((pt(DOT) - 8.).abs() < 0.1);
        const { assert!(TILE < COL_W) };
    }
}
