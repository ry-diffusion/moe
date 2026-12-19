//! The pure and drawing helpers of the sidebar's list (cards #481, #326, #623, moved here by #683): a project's icon, the sliding
//! "meta + hover actions" cell, how a card's agents are grouped and ordered, and the archive's paging.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{Animation, AnimationExt as _, AnyElement, Context, ElementId, FontWeight, IntoElement, Render, Window, div, img, prelude::*};
use gpui::component::h_flex;

use crate::theme::{GLYPH_MD, Pal, RAD_MD, SP_1, SP_2, SP_3, TXT_BASE, z};

pub use crate::kit::hash;

const ACTION_GAP: f32 = SP_2;

/// A project's icon at `size` points, the discovered logo found in the repo, else its initial on a tinted square.
pub fn project_icon_sized(dir: &std::path::Path, found: Option<&PathBuf>, p: &Pal, size: f32) -> AnyElement {
    if let Some(f) = found {
        return img(f.clone()).size(z(size)).rounded(z(size) * 0.28).flex_none().into_any_element();
    }
    let name = dir.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
    let hues = [0.02, 0.08, 0.13, 0.33, 0.52, 0.6, 0.75, 0.9];
    let hue = hues[(hash(&name) % hues.len() as u64) as usize];
    let bg = gpui::hsla(hue, 0.55, if p.dark { 0.45 } else { 0.55 }, 1.);
    div()
        .size(z(size))
        .flex_none()
        .rounded(z(size) * 0.28)
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .text_size(z(size) * 0.6)
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
        .child(name.chars().next().map_or_default(|c| c.to_uppercase().to_string()))
        .into_any_element()
}


/// A project's icon at the row's size.
pub fn project_icon(dir: &std::path::Path, found: Option<&std::path::PathBuf>, p: &Pal) -> AnyElement {
    project_icon_sized(dir, found, p, GLYPH_MD)
}

/// Slide of the trailing meta (time / working glyph) when a row's hover actions appear:
/// the meta starts `w` px away from its resting place and eases into it.
/// Hovering in: starts at the right (+w, where it sat flush); hovering out: starts at the left (-w).
pub fn meta_slide(hovered: bool, v: f32, w: f32) -> f32 {
    (1. - v) * if hovered { w } else { -w }
}



/// What a dragged session row carries, and its drag preview.
#[derive(Clone)]
pub struct DragSession {
    pub id: u64,
    pub title: String,
}

impl Render for DragSession {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        div().px(z(SP_3)).py(z(SP_1)).rounded(z(RAD_MD)).bg(p.card).border_1().border_color(p.border).shadow_md().text_size(z(TXT_BASE)).text_color(p.text).child(self.title.clone())
    }
}

/// What a dragged project row carries (card #735): its folder as the Host stores it, and the name for the preview.
#[derive(Clone)]
pub struct DragProject {
    pub project: String,
    pub name: String,
}

impl Render for DragProject {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        div().px(z(SP_3)).py(z(SP_1)).rounded(z(RAD_MD)).bg(p.card).border_1().border_color(p.border).shadow_md().text_size(z(TXT_BASE)).text_color(p.text).child(self.name.clone())
    }
}

/// The running-row pulse dot: 1100 ms, 11 steps (100 ms), so it re-renders 10 times a second, not per display frame (card #332).
pub fn pulse_animation() -> Animation {
    Animation::new(Duration::from_millis(1100)).repeat().with_easing(gpui::pulsating_between(0.4, 1.)).with_steps(11)
}

/// A card's title for a plain reader: the title first, the number only in the tooltip.
pub fn plain_card_name(card_id: i64, title: Option<&str>, fallback: Option<&str>) -> String {
    title.or(fallback).filter(|t| !t.is_empty()).map_or_else(|| format!("#{card_id}"), str::to_string)
}

/// Shared "trailing meta + hover actions" cell of a sidebar row, used by every row that has
/// hover-only actions. Not hovered: the meta sits flush at the row's right edge. Hovered: the
/// actions fade in at the right edge (an absolute overlay) and the meta slides left to make room.
/// The cell reserves the actions' width only while hovered, so the title is laid out once per
/// hover change (not per frame) and keeps truncating correctly in both states. The row must set
/// `.on_hover` through [`Moe::track_row_hover`] and be `h_full`-compatible (fixed height).
pub fn trailing_with_actions(
    key: (&'static str, u64),
    hover: Option<bool>,
    meta: Option<AnyElement>,
    actions: Vec<AnyElement>,
    icon_w: f32,
) -> AnyElement {
    let n = actions.len() as f32;
    let w = n * icon_w + (n - 1.).max(0.) * 4. + ACTION_GAP;
    let hovered = hover == Some(true);
    let mut cell = div().relative().flex_none().h_full().flex().items_center().justify_end();
    let eid_ = crate::kit::eid(key.0, key.1);
    if let Some(m) = meta {
        let m = div().relative().flex_none().child(m);
        cell = cell.child(match hover {
            None => m.into_any_element(),
            Some(h) => m
                .with_animation(
                    ElementId::from((eid_.clone(), if h { "in" } else { "out" })),
                    crate::motion::timed(crate::motion::SLIDE),
                    move |el, v| el.left(z(meta_slide(h, v, w))),
                )
                .into_any_element(),
        });
    }
    if hovered {
        let row = h_flex().absolute().right_0().top_0().bottom_0().items_center().gap(z(SP_1)).pl(z(ACTION_GAP)).children(actions);
        cell = cell.child(div().flex_none().w(z(w)).h_full()).child(
            row.with_animation(
                ElementId::from((eid_, "actions")),
                crate::motion::timed(crate::motion::SLIDE),
                gpui::Styled::opacity,
            ),
        );
    }
    cell.into_any_element()
}

/// Folders with a live (unarchived) session: a discovered worktree gets its own row only while it is in here.
pub fn live_cwds<'a>(sessions: impl IntoIterator<Item = (&'a std::path::Path, bool)>) -> std::collections::HashSet<&'a std::path::Path> {
    sessions.into_iter().filter(|(_, archived)| !archived).map(|(cwd, _)| cwd).collect()
}

/// Groups agents by card and sorts each card's sessions worker → reviewer → other.
pub fn order_agent_groups(items: &[(u64, Option<i64>, &str)]) -> Vec<AgentGroup> {
    let pairs: Vec<(u64, Option<i64>)> = items.iter().map(|&(id, c, _)| (id, c)).collect();
    let mut groups = group_card_agents(&pairs);
    for g in &mut groups {
        if let AgentGroup::Card { sessions, .. } = g {
            sessions.sort_by_key(|sid| match items.iter().find(|i| i.0 == *sid).map_or("", |i| i.2) {
                "worker" => 0,
                "reviewer" => 1,
                _ => 2,
            });
        }
    }
    groups
}

/// Session ids in the order the groups are drawn.
pub fn drawn_order(groups: &[AgentGroup]) -> Vec<u64> {
    groups
        .iter()
        .flat_map(|g| match g {
            AgentGroup::Single(id) => vec![*id],
            AgentGroup::Card { sessions, .. } => sessions.clone(),
        })
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum AgentGroup {
    Single(u64),
    Card { card_id: i64, sessions: Vec<u64> },
}

/// Groups orchestrator child sessions that share a card id (e.g. Worker + Reviewer on `#72`)
/// into a single task header with role sub-rows; lone sessions stay flat.
pub fn group_card_agents(items: &[(u64, Option<i64>)]) -> Vec<AgentGroup> {
    let mut counts: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    for &(_, cid) in items {
        if let Some(id) = cid {
            *counts.entry(id).or_default() += 1;
        }
    }
    let mut out: Vec<AgentGroup> = Vec::new();
    let mut seen: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    for &(sid, cid) in items {
        if let Some(id) = cid
            && counts.get(&id).copied().unwrap_or(0) > 1
        {
            if let Some(&idx) = seen.get(&id) {
                if let AgentGroup::Card { sessions, .. } = &mut out[idx] {
                    sessions.push(sid);
                }
            } else {
                seen.insert(id, out.len());
                out.push(AgentGroup::Card { card_id: id, sessions: vec![sid] });
            }
        } else {
            out.push(AgentGroup::Single(sid));
        }
    }
    out
}

/// Archived rows per "show more" page (#326).
pub const ARCHIVED_PAGE: usize = 50;

/// How many archived rows to build: `pages` pages of [`ARCHIVED_PAGE`], never more than exist.
pub fn archived_rows_to_build(total: usize, pages: usize) -> usize {
    total.min(pages.max(1).saturating_mul(ARCHIVED_PAGE))
}

/// Lazy loading: another page is due when the last visible row is within [`ARCHIVED_OVERSCAN`] rows of
/// the end of what is built and more exist.
pub fn should_load_next_page(shown: usize, total: usize, last_visible: usize) -> bool {
    shown < total && last_visible + ARCHIVED_OVERSCAN >= shown
}

const ARCHIVED_OVERSCAN: usize = 10;

/// Newest first: ids grow with creation.
pub fn archived_newest_first(ids: impl Iterator<Item = u64>) -> Vec<u64> {
    let mut v: Vec<u64> = ids.collect();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::GLYPH_MD;

    /// A window that draws one project row's icon, the way the sidebar does.
    struct IconHarness;

    impl gpui::Render for IconHarness {
        fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
            use gpui::InteractiveElement as _;
            let pal = Pal::new(true);
            div().flex().items_start().child(div().debug_selector(|| "project-icon".into()).child(project_icon(std::path::Path::new("/work/moe"), None, &pal)))
        }
    }

    /// Proves the headless harness (gpui test-support, no real window): the view renders and
    /// the project icon is laid out at its `GLYPH_MD` size.
    #[gpui::test]
    fn project_row_icon_renders_headless(cx: &mut gpui::TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| IconHarness);
        let b = cx.debug_bounds("project-icon").expect("project icon was laid out");
        // Layout snaps to device pixels, so compare with a tolerance.
        let want = f32::from(z(GLYPH_MD));
        assert!((f32::from(b.size.width) - want).abs() < 1., "width {:?}", b.size.width);
        assert!((f32::from(b.size.height) - want).abs() < 1., "height {:?}", b.size.height);
    }

    #[test]
    fn groups_multiple_sessions_of_same_card_only() {
        let g = group_card_agents(&[(1, Some(72)), (2, Some(73)), (3, Some(72)), (4, None)]);
        assert_eq!(
            g,
            vec![
                AgentGroup::Card { card_id: 72, sessions: vec![1, 3] },
                AgentGroup::Single(2),
                AgentGroup::Single(4),
            ]
        );
    }

    #[test]
    fn shift_range_over_grouped_agents_equals_drawn_order() {
        // shown order: reviewer of #72, lone orchestrator child, worker of #72, worker of #73
        let items = [(1, Some(72), "reviewer"), (2, None, "worker"), (3, Some(72), "worker"), (4, Some(73), "worker")];
        let groups = order_agent_groups(&items);
        // drawn: card #72 (worker 3, reviewer 1), then 2, then 4 — not the raw 1,2,3,4
        assert_eq!(drawn_order(&groups), vec![3, 1, 2, 4]);
        let raw: Vec<u64> = items.iter().map(|i| i.0).collect();
        assert_ne!(raw, drawn_order(&groups));
    }

    #[test]
    fn meta_slide_starts_away_and_lands_at_rest() {
        assert_eq!(meta_slide(true, 0., 40.), 40.);
        assert_eq!(meta_slide(false, 0., 40.), -40.);
        assert_eq!(meta_slide(true, 1., 40.), 0.);
        assert_eq!(meta_slide(false, 1., 40.), 0.);
    }

    #[test]
    fn worktree_with_only_an_archived_session_still_gets_a_row() {
        let wt = std::path::Path::new("/wt/a");
        let other = std::path::Path::new("/wt/b");
        assert!(!live_cwds([(wt, true)]).contains(wt));
        assert!(!live_cwds([(other, false)]).contains(wt));
        assert!(live_cwds([(wt, true), (wt, false)]).contains(wt));
        assert!(!live_cwds([]).contains(wt));
    }

    /// Element count for the archived section (#326): one `session_row` per id drawn, so the rows built
    /// are `archived_rows_to_build`. Before the fix every archived session got a row.
    #[test]
    fn archived_row_tree_for_536_sessions_is_50_not_536() {
        let ids: Vec<u64> = (1..=536).collect();
        let before = ids.len(); // old render: `for s in archived { session_row }`
        let after = archived_newest_first(ids.iter().copied()).into_iter().take(archived_rows_to_build(ids.len(), 1)).count();
        assert_eq!((before, after), (536, 50));
        // Scrolling to the end loads pages until all 536 exist, one page at a time.
        let mut pages = 1;
        while should_load_next_page(archived_rows_to_build(536, pages), 536, archived_rows_to_build(536, pages)) {
            pages += 1;
        }
        assert_eq!((pages, archived_rows_to_build(536, pages)), (11, 536));
    }

    #[test]
    fn archived_rows_are_bounded_by_pages() {
        assert_eq!(archived_rows_to_build(536, 1), 50);
        assert_eq!(archived_rows_to_build(536, 3), 150);
        assert_eq!(archived_rows_to_build(536, 0), 50);
        assert_eq!(archived_rows_to_build(10, 1), 10);
        assert_eq!(archived_rows_to_build(0, 1), 0);
        assert_eq!(archived_rows_to_build(536, 100), 536);
        assert_eq!(archived_rows_to_build(536, usize::MAX), 536);
        assert!(should_load_next_page(50, 536, 45));
        assert!(should_load_next_page(50, 536, 40));
        assert!(!should_load_next_page(50, 536, 20));
        assert!(!should_load_next_page(536, 536, 536));
        assert!(!should_load_next_page(0, 0, 0));
        assert_eq!(archived_newest_first([3, 9, 1].into_iter()), vec![9, 3, 1]);
    }
}
