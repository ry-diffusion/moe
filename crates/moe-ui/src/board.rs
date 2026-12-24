//! The board's pieces that need nothing from the shell but their inputs (card #701): the card being dragged, the orchestrator's status
//! strip, the empty-board callout, the Consequences section of a card and the project's badge. The lanes and the cards come next.
//! Clicks on the strip and the callout reach the shell through [`ShellActions::board_open_orchestrator`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui::component::menu::{PopupMenu, PopupMenuItem};
use gpui::component::{h_flex, v_flex, ActiveTheme as _};
use gpui::{div, img, prelude::*, AnyElement, Context, ElementId, Entity, FontWeight, Hsla, Render, Window};
use moe_core::ph;
use moe_i18n::I18n;

use crate::kit::{icon, thinking_glyph};
use crate::shell::ShellActions;
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_LG, LEAD_SM, RAD_MD, RAD_SM, ROW_LIST, SP_1, SP_2, SP_3, SP_4, TXT_BASE, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// Normal icon size of the shell (`IC_MD`).
const IC_MD: f32 = 17.;

/// Most cards drawn in the done lane (#326).
pub const DONE_LANE_MAX: usize = 30;

/// Cards left out of a lane of `count` cards.
pub fn lane_older(count: usize) -> usize {
    count.saturating_sub(DONE_LANE_MAX)
}

/// A card being dragged to another lane, and its drag preview.
#[derive(Clone)]
pub struct DragCard {
    pub id: i64,
    pub code: String,
    pub title: String,
    /// The bundle the card is dragged out of (it is a member shown inside that bundle's card); `None` for a card of a lane.
    pub pack: Option<i64>,
    /// The card may join a bundle now (`moe_core::bundle::join_refusal` found nothing): a bundle in the inbox accepts the drop.
    pub free: bool,
}

impl Render for DragCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let mono = cx.theme().mono_font_family.clone();
        v_flex()
            .w(z(248.))
            .px(z(SP_3))
            .py(z(SP_3))
            .gap(z(SP_1))
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(p.acc.opacity(0.65))
            .shadow_md()
            .child(div().font_family(mono).text_size(z(TXT_SM)).text_color(p.subtle).child(self.code.clone()))
            .child(div().text_size(z(TXT_BASE)).font_weight(FontWeight::MEDIUM).text_color(p.text).line_clamp(2).child(self.title.clone()))
    }
}

/// Strips raw inline markdown (`**`, `__`, `` ` ``, leading `# `) from a single-line status
/// snippet and detects legacy `Error:` / `Erro:` prefixes so raw `**Error:**` never leaks.
pub fn clean_status_line(raw: &str) -> (String, bool) {
    let line = raw
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .trim();
    if line.is_empty() {
        return (String::new(), false);
    }
    let cleaned = line
        .trim_start_matches('#')
        .trim_start()
        .replace("**", "")
        .replace("__", "")
        .replace('`', "");
    let trimmed = cleaned.trim();
    for prefix in ["Error:", "Erro:", "ERROR:", "ERRO:"] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return (rest.trim().to_string(), true);
        }
    }
    (trimmed.to_string(), false)
}

/// The Consequences section of a card: who is affected, the five axes with their reasons, mitigations.
/// Every row wraps inside the lane (`min_w_0`).
pub fn consequences_section(r: &moe_core::consequences::Report, i: &I18n, p: &Pal) -> gpui::Div {
    let line = |label: String, text: String, color: Hsla| {
        div().w_full().min_w_0().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.muted).child(div().child(format!("{label} {text}")).text_color(color))
    };
    let head = |key: &str| div().w_full().min_w_0().pt(z(SP_1)).text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).text_color(p.subtle).child(i.t(key));
    let mut d = v_flex().w_full().min_w_0().gap(z(SP_1)).p(z(SP_2)).rounded(z(RAD_MD)).bg(p.fill).child(head("consequences-title"));
    if r.irreversible {
        d = d.child(div().w_full().min_w_0().text_size(z(TXT_SM)).font_weight(FontWeight::MEDIUM).text_color(p.red).child(i.t("consequences-irreversible")));
    }
    if !r.affected.is_empty() {
        d = d.child(head("consequences-affected"));
        for a in &r.affected {
            d = d.child(line(format!("{}:", a.who), a.how.clone(), p.muted));
        }
    }
    d = d.child(head("consequences-friction"));
    for (name, a) in moe_core::consequences::AXES.iter().zip(&r.axes) {
        let color = if a.score >= 4 { p.red } else if a.score >= 2 { p.amber } else { p.muted };
        d = d.child(line(format!("{} {}/5", i.t(&format!("consequences-axis-{name}")), a.score), a.reason.clone(), color));
    }
    if !r.mitigations.is_empty() {
        d = d.child(head("consequences-mitigations"));
        for m in &r.mitigations {
            d = d.child(line("•".into(), m.clone(), p.muted));
        }
    }
    d
}

/// The project's icon file, else its initial on a tinted square.
pub fn project_badge(dir: &Path, icon_file: Option<PathBuf>, p: &Pal) -> AnyElement {
    if let Some(f) = icon_file {
        return img(f).size(z(GLYPH_LG)).rounded(z(RAD_SM)).flex_none().into_any_element();
    }
    let initial = dir
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|s| s.chars().next())
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    div()
        .size(z(GLYPH_LG))
        .rounded(z(RAD_SM))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(p.acc.opacity(if p.dark { 0.18 } else { 0.14 }))
        .border_1()
        .border_color(p.acc.opacity(0.32))
        .text_size(z(TXT_MD))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.acc)
        .child(initial)
        .into_any_element()
}

/// What a click in one of the board's menus asks of the shell (the engine and model pickers, the WIP limit, the restart). The shell
/// decides what each does (settings, protocol commands); the menus only carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardAct {
    /// A role's `<key>_agent` and `<key>_model` together (a council role goes through the protocol).
    Pick { key: String, agent: Option<String>, model: Option<String> },
    /// Only a role's `<key>_model`.
    PickModel { key: String, model: Option<String> },
    /// The workers' "lean" switch, to this value.
    Lean(bool),
    /// The project's WIP limit.
    WipLimit(i64),
    /// Stop the orchestrator and start it again.
    RestartOrchestrator,
    /// A change of bundles (card #697): the Host writes it through the same function as the MCP's `board_bundle`.
    Bundle(BundleOp),
    /// The project's start queue, on or off (setting `queue:<project>`; card #737).
    StartQueue(bool),
    /// Start card `card` through the project's start queue (card #737): `end`, `next` or `now`.
    Queue { card: i64, mode: QueueWhere },
    /// Put the inbox cards in this order at the top of the start queue (a drag in the inbox lane).
    QueueReorder(Vec<i64>),
    /// Open the details of a bundle: its spec and log, and each member's (read off the UI thread into `Ui::board.pack_detail`).
    BundleDetail(i64),
    /// Whether the spec of `card` may go to its issue on GitHub (ADR 0146).
    PublicSpec { card: i64, on: bool },
}

/// Where a card enters the start queue (the menu's three entries).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueWhere {
    End,
    Next,
    Now,
}

/// The inbox lane in queue order: cards with a place first, by place; the rest keep their order after them.
pub fn queue_sorted(mut cards: Vec<&CardView>) -> Vec<&CardView> {
    cards.sort_by_key(|c| c.queue_place.unwrap_or(u32::MAX));
    cards
}

/// The order a drag in the inbox asks for: `dragged` goes right before `target` (or to the end when `target` is `None`); only cards with a place
/// count, in the order shown. `None` when nothing changes.
pub fn queue_drop(shown: &[i64], dragged: i64, target: Option<i64>) -> Option<Vec<i64>> {
    if Some(dragged) == target || !shown.contains(&dragged) {
        return None;
    }
    let mut order: Vec<i64> = shown.iter().copied().filter(|id| *id != dragged).collect();
    let at = target.and_then(|t| order.iter().position(|id| *id == t)).unwrap_or(order.len());
    order.insert(at, dragged);
    (order != shown).then_some(order)
}

/// What the board asks of a bundle: the three gestures (the "Bundle" menu, a card dropped on a bundle, a member dragged out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleOp {
    Create { title: String, cards: Vec<i64> },
    Add { pack: i64, cards: Vec<i64> },
    Remove { pack: i64, card: i64 },
}

/// One line of a board menu, as data: a remote client draws the same menu from the same entries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    Label(String),
    Separator,
    Item { label: String, checked: bool, disabled: bool, act: Option<BoardAct> },
}

impl MenuEntry {
    pub fn item(label: impl Into<String>, checked: bool, act: BoardAct) -> Self {
        Self::Item { label: label.into(), checked, disabled: false, act: Some(act) }
    }
    pub fn note(label: impl Into<String>) -> Self {
        Self::Item { label: label.into(), checked: false, disabled: true, act: None }
    }
}

/// Puts `entries` in `menu`; a click on an item runs [`ShellActions::board_act`] for `project`.
pub fn fill_menu<V: ShellActions>(mut menu: PopupMenu, entity: &Entity<V>, project: &Path, entries: Vec<MenuEntry>) -> PopupMenu {
    for e in entries {
        menu = match e {
            MenuEntry::Label(l) => menu.label(l),
            MenuEntry::Separator => menu.separator(),
            MenuEntry::Item { label, checked, disabled, act } => {
                let (entity, project) = (entity.clone(), project.to_path_buf());
                let mut item = PopupMenuItem::new(label).checked(checked).disabled(disabled);
                if let Some(act) = act {
                    item = item.on_click(move |_, _, cx| {
                        let (project, act) = (project.clone(), act.clone());
                        entity.update(cx, |m, cx| m.board_act(&project, act, cx));
                    });
                }
                menu.item(item)
            }
        };
    }
    menu
}

/// What the orchestrator's strip says (the shell works it out from the coordinator's session).
pub struct OrchStatus {
    /// "Working", "Idle", "Error", "Off", "Starting".
    pub state: String,
    /// The sanitized last line of its output.
    pub line: String,
    pub is_error: bool,
    pub busy: bool,
    /// A coordinator session exists.
    pub running: bool,
}

impl Ui {
    /// The orchestrator's state and last line: a click opens its session, or starts it.
    pub fn orch_status_strip<V: ShellActions>(&self, i: &I18n, project: &Path, st: OrchStatus, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let (is_error, coord_busy) = (st.is_error, st.busy);
        let cta = if st.running { i.t("orch-open") } else { i.t("orch-start") };
        let status_bg = if is_error {
            p.red.opacity(if p.dark { 0.10 } else { 0.07 })
        } else if coord_busy {
            p.acc.opacity(if p.dark { 0.10 } else { 0.08 })
        } else {
            p.chrome
        };
        let status_border = if is_error {
            p.red.opacity(0.32)
        } else if coord_busy {
            p.acc.opacity(0.35)
        } else {
            p.line
        };
        let status_icon: AnyElement = if coord_busy {
            thinking_glyph(ElementId::Name("orch-glyph".into()), p.acc).into_any_element()
        } else if is_error {
            icon(ph!("warning-circle"), IC_MD, p.red).into_any_element()
        } else {
            icon(ph!("tree-structure"), IC_MD, if st.running { p.muted } else { p.subtle }).into_any_element()
        };
        let state_color = if is_error {
            p.red
        } else if coord_busy {
            p.text
        } else {
            p.muted
        };
        let has_line = !st.line.is_empty();
        let proj = project.to_path_buf();
        h_flex()
            .id("orch-status")
            .debug_selector(|| "orch-status".into())
            .w_full()
            .min_w_0()
            .gap(z(SP_3))
            .px(z(SP_3))
            .py(z(SP_2))
            .items_center()
            .rounded(z(RAD_MD))
            .bg(status_bg)
            .border_1()
            .border_color(status_border)
            .cursor_pointer()
            .hover(move |s| s.bg(if is_error { p.red.opacity(if p.dark { 0.14 } else { 0.10 }) } else { p.hover }))
            .on_click(cx.listener(move |this, _, _, cx| this.board_open_orchestrator(proj.clone(), cx)))
            .child(status_icon)
            .child(div().flex_none().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(state_color).child(st.state))
            .when(has_line, |d| {
                d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle.opacity(0.6)).child("·"))
                    .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(if is_error { p.text.opacity(0.88) } else { p.subtle }).child(st.line))
            })
            .when(!has_line, |d| d.child(div().flex_1()))
            .child(
                h_flex()
                    .flex_none()
                    .gap(z(SP_1))
                    .items_center()
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_error { p.red } else { p.acc })
                    .child(cta)
                    .child(icon(ph!("caret-right"), 11., if is_error { p.red } else { p.acc })),
            )
            .into_any_element()
    }

    /// The compact callout of a board with no cards, with the button that opens or starts the orchestrator.
    pub fn board_empty_banner<V: ShellActions>(&self, i: &I18n, project: &Path, orch_running: bool, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let proj = project.to_path_buf();
        h_flex()
            .w_full()
            .px(z(SP_4))
            .py(z(SP_3))
            .gap(z(SP_3))
            .items_center()
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(p.line)
            .child(
                div()
                    .size(z(ROW_LIST))
                    .flex_none()
                    .rounded(z(RAD_MD))
                    .bg(p.acc.opacity(0.12))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(ph!("columns"), IC_MD, p.acc)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_1))
                    .child(div().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i.t("board-empty")))
                    .child(div().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.subtle).child(i.t("board-empty-hint"))),
            )
            .child(
                h_flex()
                    .id("board-empty-cta")
                    .flex_none()
                    .h(z(GLYPH_LG))
                    .px(z(SP_3))
                    .gap(z(SP_1))
                    .items_center()
                    .rounded(z(RAD_SM))
                    .bg(p.fill)
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(move |st| st.bg(p.hover).border_color(p.acc.opacity(0.5)))
                    .text_size(z(TXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .child(if orch_running { i.t("orch-open") } else { i.t("orch-start") })
                    .on_click(cx.listener(move |this, _, _, cx| this.board_open_orchestrator(proj.clone(), cx))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_lane_leaves_out_only_the_oldest() {
        assert_eq!(lane_older(0), 0);
        assert_eq!(lane_older(30), 0);
        assert_eq!(lane_older(31), 1);
        assert_eq!(lane_older(500), 470);
    }

    #[test]
    fn clean_status_line_strips_markdown_and_detects_errors() {
        assert_eq!(
            clean_status_line("**Error:** You've hit your 5-hour limit"),
            ("You've hit your 5-hour limit".into(), true)
        );
        assert_eq!(
            clean_status_line("line 1\n\n### Working on `auth.rs` now"),
            ("Working on auth.rs now".into(), false)
        );
        assert_eq!(clean_status_line("   \n  "), (String::new(), false));
    }
}

// ---- Bundles (card #697, ADR 0095). The rule is `moe_core::bundle`'s, the one the database and the MCP apply. ----

use moe_core::bundle::{join_refusal, MAX_MEMBERS};
use moe_proto::CardView;

/// The title a bundle made from the board gets: the first card's, with how many more joined.
pub fn default_bundle_title(i: &I18n, titles: &[&str]) -> String {
    let first = titles.first().copied().unwrap_or_default();
    let title = i.ta("bundle-default-title", &[("first", first.into())]);
    match titles.len() {
        0 | 1 => title,
        n => i.ta("bundle-default-more", &[("title", title.into()), ("n", (n - 1).into())]),
    }
}

/// The cards of `picked` plus `card` that may join a new bundle (inbox, no worker, no bundle), by id.
pub fn joinable_selection<S: std::hash::BuildHasher>(cards: &[CardView], picked: &HashSet<i64, S>, card: &CardView) -> Vec<i64> {
    let mut ids: Vec<i64> = cards.iter().filter(|c| (picked.contains(&c.id) || c.id == card.id) && join_refusal(*c, &card.project, 0).is_none()).map(|c| c.id).collect();
    ids.sort_unstable();
    ids
}

/// The "Bundle" entries of an inbox card's menu; empty when the card cannot join (so nothing else changes in the menu).
pub fn join_menu<S: std::hash::BuildHasher>(i: &I18n, cards: &[CardView], picked: &HashSet<i64, S>, card: &CardView) -> Vec<MenuEntry> {
    if join_refusal(card, &card.project, 0).is_some() {
        return vec![];
    }
    let ids = joinable_selection(cards, picked, card);
    if ids.len() > MAX_MEMBERS {
        return vec![MenuEntry::note(i.ta("bundle-join-max", &[("max", MAX_MEMBERS.into())]))];
    }
    let label = if ids.len() > 1 { i.ta("bundle-join-n", &[("n", ids.len().into())]) } else { i.t("bundle-join") };
    let titles: Vec<&str> = ids.iter().filter_map(|id| cards.iter().find(|c| c.id == *id)).map(|c| c.title.as_str()).collect();
    vec![MenuEntry::item(label, false, BoardAct::Bundle(BundleOp::Create { title: default_bundle_title(i, &titles), cards: ids }))]
}

/// The entry of a member's menu: take it out of its bundle. No rule of its own: the write is the MCP's `remove`, which the database judges.
pub fn member_menu(i: &I18n, member: &CardView) -> Vec<MenuEntry> {
    match member.pack_id {
        Some(pack) => vec![MenuEntry::item(i.t("bundle-take-out"), false, BoardAct::Bundle(BundleOp::Remove { pack, card: member.id }))],
        _ => vec![],
    }
}

/// The bundles the board really draws: every bundle, except the done ones the done lane leaves out (it draws only the newest
/// [`DONE_LANE_MAX`]). Only members of these are hidden, so a member of a bundle that is not drawn stays in its lane.
pub fn drawn_bundles(cards: &[CardView]) -> HashSet<i64> {
    let mut done: Vec<i64> = cards.iter().filter(|c| c.lane == moe_proto::Lane::Done && c.pack_id.is_none()).map(|c| c.id).collect();
    done.sort_unstable_by_key(|id| std::cmp::Reverse(*id));
    let cut = done.get(DONE_LANE_MAX.saturating_sub(1)).copied();
    cards.iter().filter(|c| c.bundle && (c.lane != moe_proto::Lane::Done || cut.is_none_or(|cut| c.id >= cut))).map(|c| c.id).collect()
}

/// The cards the lane `lane` draws: its own, less the members drawn inside their bundle's card. A member whose bundle is not among `cards`
/// stays in its lane, so hiding members never loses a card.
pub fn lane_cards<'a, S: std::hash::BuildHasher>(cards: &'a [CardView], lane: &str, packs: &HashSet<i64, S>) -> Vec<&'a CardView> {
    cards.iter().filter(|c| c.lane.code() == lane && !moe_core::bundle::is_hidden_member(*c, packs)).collect()
}

/// What dropping `dragged` on bundle `pack` asks: add it, when it is free to join and the bundle has not started. `None` otherwise (a member
/// dropped on a bundle, even its own, changes nothing: take it out first).
pub fn drop_on_bundle(pack: &CardView, dragged: &DragCard) -> Option<BundleOp> {
    (pack.bundle && pack.lane == moe_proto::Lane::Inbox && dragged.pack.is_none() && dragged.free && dragged.id != pack.id).then(|| BundleOp::Add { pack: pack.id, cards: vec![dragged.id] })
}

/// What dropping a member of a bundle on bundle `pack` asks: the same `Add` a free card sends, so the host refuses it with the rule's reason
/// (card #719: the board says it in a toast). `None` for a drop on anything that is not an inbox bundle, or on the member's own card.
pub fn drop_member_on_bundle(pack: &CardView, dragged: &DragCard) -> Option<BundleOp> {
    (pack.bundle && pack.lane == moe_proto::Lane::Inbox && dragged.pack.is_some() && dragged.id != pack.id).then(|| BundleOp::Add { pack: pack.id, cards: vec![dragged.id] })
}

/// What dropping a member dragged out of its bundle on lane `lane` asks: taking it out, when it is dropped on the inbox, outside the bundle's card.
/// A drop on another lane changes nothing (a member does not run alone).
pub fn drop_out_on_lane(dragged: &DragCard, lane: &str) -> Option<BundleOp> {
    let pack = dragged.pack?;
    (lane == "inbox").then_some(BundleOp::Remove { pack, card: dragged.id })
}

#[cfg(test)]
mod bundle_tests {
    use super::*;
    use moe_core::bundle::MAX_MEMBERS;
    use moe_i18n::Lang;
    use moe_proto::Lane;

    fn card(id: i64, lane: Lane) -> CardView {
        serde_json::from_value(serde_json::json!({"id": id, "title": format!("card {id}"), "lane": lane, "project": "p"})).unwrap()
    }

    fn pack(id: i64, lane: Lane) -> CardView {
        CardView { bundle: true, ..card(id, lane) }
    }

    fn member(id: i64, of: i64, lane: Lane) -> CardView {
        CardView { pack_id: Some(of), ..card(id, lane) }
    }

    fn drag(c: &CardView) -> DragCard {
        DragCard { id: c.id, code: c.code(), title: c.title.clone(), pack: c.pack_id, free: moe_core::bundle::join_refusal(c, &c.project, 0).is_none() }
    }

    #[test]
    fn the_join_menu_bundles_the_picked_cards_with_the_clicked_one() {
        let (en, pt) = (I18n::new(Lang::En), I18n::new(Lang::PtBr));
        let all = vec![card(3, Lane::Inbox), card(1, Lane::Inbox), card(2, Lane::Inbox), card(9, Lane::Building)];
        let none = HashSet::new();
        // One card: the plain item, in both languages.
        let one = join_menu(&en, &all, &none, &all[0]);
        assert_eq!(one, vec![MenuEntry::item("Bundle selected cards", false, BoardAct::Bundle(BundleOp::Create { title: "Bundle: card 3".into(), cards: vec![3] }))]);
        assert!(matches!(&join_menu(&pt, &all, &none, &all[0])[0], MenuEntry::Item { label, .. } if label == "Juntar num pacote"));
        // Picked cards join, sorted by id; a picked card that is in building (it moved since) is left out.
        let picked: HashSet<i64> = [1, 9].into();
        let many = join_menu(&pt, &all, &picked, &all[0]);
        assert_eq!(many.len(), 1);
        let MenuEntry::Item { label, act: Some(BoardAct::Bundle(BundleOp::Create { title, cards })), .. } = &many[0] else { panic!("one create item: {many:?}") };
        assert_eq!((label.as_str(), title.as_str(), cards.as_slice()), ("Juntar 2 cards num pacote", "Pacote: card 1 +1", &[1, 3][..]));
    }

    #[test]
    fn the_join_menu_is_empty_for_a_card_that_cannot_join_and_stops_at_the_limit() {
        let en = I18n::new(Lang::En);
        let all: Vec<CardView> = (1..=8).map(|i| card(i, Lane::Inbox)).collect();
        let picked: HashSet<i64> = (1..=8).collect();
        let over = join_menu(&en, &all, &picked, &all[0]);
        assert!(matches!(&over[..], [MenuEntry::Item { disabled: true, act: None, label, .. }] if label == &format!("Bundle (up to {MAX_MEMBERS} cards)")), "{over:?}");
        let picked6: HashSet<i64> = (1..=6).collect();
        assert!(matches!(&join_menu(&en, &all, &picked6, &all[0])[..], [MenuEntry::Item { disabled: false, act: Some(_), .. }]), "six is allowed");
        for blocked in [card(1, Lane::Building), pack(1, Lane::Inbox), member(1, 5, Lane::Inbox)] {
            assert!(join_menu(&en, std::slice::from_ref(&blocked), &HashSet::new(), &blocked).is_empty(), "{blocked:?} gets no bundle entry");
        }
    }

    #[test]
    fn a_member_menu_takes_it_out() {
        let (en, pt) = (I18n::new(Lang::En), I18n::new(Lang::PtBr));
        let m = member(4, 2, Lane::Inbox);
        assert_eq!(member_menu(&en, &m), vec![MenuEntry::item("Take out of bundle", false, BoardAct::Bundle(BundleOp::Remove { pack: 2, card: 4 }))]);
        assert!(matches!(&member_menu(&pt, &m)[0], MenuEntry::Item { label, .. } if label == "Tirar do pacote"));
        assert_eq!(member_menu(&en, &member(4, 2, Lane::Done)).len(), 1, "the menu adds no rule: the database judges the remove, as it does for the MCP");
        assert_eq!(member_menu(&en, &card(4, Lane::Inbox)), vec![]);
    }

    #[test]
    fn a_free_card_dropped_on_an_inbox_bundle_joins_and_nothing_else_does() {
        let inbox_pack = pack(10, Lane::Inbox);
        assert_eq!(drop_on_bundle(&inbox_pack, &drag(&card(1, Lane::Inbox))), Some(BundleOp::Add { pack: 10, cards: vec![1] }));
        assert_eq!(drop_on_bundle(&pack(10, Lane::Building), &drag(&card(1, Lane::Inbox))), None, "a bundle that started takes no one");
        assert_eq!(drop_on_bundle(&inbox_pack, &drag(&card(1, Lane::Building))), None, "only inbox cards join");
        assert_eq!(drop_on_bundle(&inbox_pack, &drag(&member(1, 10, Lane::Inbox))), None, "a member dropped on its own bundle changes nothing");
        assert_eq!(drop_on_bundle(&inbox_pack, &drag(&member(1, 11, Lane::Inbox))), None, "nor on another one: take it out first");
        assert_eq!(drop_on_bundle(&inbox_pack, &drag(&pack(11, Lane::Inbox))), None, "a bundle is not a member");
        assert_eq!(drop_on_bundle(&card(10, Lane::Inbox), &drag(&card(1, Lane::Inbox))), None, "a plain card is not a bundle");
    }

    #[test]
    fn hiding_the_members_never_loses_a_card() {
        let all = vec![pack(1, Lane::Inbox), member(2, 1, Lane::Inbox), member(3, 1, Lane::Done), card(4, Lane::Building), member(5, 99, Lane::Inbox), pack(6, Lane::Done), member(7, 6, Lane::Done)];
        let packs = moe_core::bundle::bundle_ids(&all);
        let mut drawn: Vec<i64> = Lane::ALL.iter().flat_map(|l| lane_cards(&all, l.code(), &packs)).map(|c| c.id).collect();
        for p in all.iter().filter(|c| c.bundle) {
            drawn.extend(moe_core::bundle::members_of(&all, p.id).iter().map(|m| m.id));
        }
        drawn.sort_unstable();
        assert_eq!(drawn, [1, 2, 3, 4, 5, 6, 7], "every card is in a lane or inside the bundle that is in one, exactly once");
        assert_eq!(lane_cards(&all, "inbox", &packs).iter().map(|c| c.id).collect::<Vec<_>>(), [1, 5], "the orphan member stays in the inbox lane");
    }

    #[test]
    fn a_member_of_a_bundle_the_done_lane_leaves_out_stays_in_its_lane() {
        let mut all = vec![pack(1, Lane::Done), member(2, 1, Lane::Inbox)];
        all.extend((10..10 + DONE_LANE_MAX as i64).map(|i| card(i, Lane::Done)));
        let drawn = drawn_bundles(&all);
        assert!(!drawn.contains(&1), "the old done bundle is not drawn");
        assert_eq!(lane_cards(&all, "inbox", &drawn).iter().map(|c| c.id).collect::<Vec<_>>(), [2], "its member is not lost");
        all.remove(2);
        assert!(drawn_bundles(&all).contains(&1), "with room in the done lane the bundle is drawn and holds its member");
    }

    #[test]
    fn a_member_dragged_out_leaves_only_on_the_inbox() {
        let m = drag(&member(4, 2, Lane::Inbox));
        assert_eq!(drop_out_on_lane(&m, "inbox"), Some(BundleOp::Remove { pack: 2, card: 4 }));
        for lane in ["building", "validating", "needs_you", "paused", "ready", "done"] {
            assert_eq!(drop_out_on_lane(&m, lane), None, "{lane}");
        }
        assert_eq!(drop_out_on_lane(&drag(&card(4, Lane::Inbox)), "inbox"), None, "a card of a lane is not taken out of anything");
    }

    #[test]
    fn a_drag_in_the_inbox_moves_the_card_before_its_target_and_nothing_else() {
        let shown = [1, 2, 3, 4];
        assert_eq!(queue_drop(&shown, 4, Some(2)), Some(vec![1, 4, 2, 3]));
        assert_eq!(queue_drop(&shown, 1, None), Some(vec![2, 3, 4, 1]), "dropped past the last card: the end");
        assert_eq!(queue_drop(&shown, 2, Some(3)), None, "already right before it");
        assert_eq!(queue_drop(&shown, 2, Some(2)), None);
        assert_eq!(queue_drop(&shown, 9, Some(2)), None, "a card that is not in the line is not reordered");
    }

    #[test]
    fn the_inbox_shows_queued_cards_by_place_and_the_rest_after_them() {
        let mk = |id, place: Option<u32>| CardView { queue_place: place, ..card(id, Lane::Inbox) };
        let all = [mk(1, None), mk(2, Some(2)), mk(3, Some(1))];
        let ids: Vec<i64> = queue_sorted(all.iter().collect()).iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![3, 2, 1]);
    }
    #[test]
    fn every_bundle_string_is_in_both_languages() {
        let (en, pt) = (I18n::new(Lang::En), I18n::new(Lang::PtBr));
        for key in ["bundle-label", "bundle-state-todo", "bundle-state-done", "bundle-state-back", "bundle-take-out", "bundle-join", "bundle-open", "bundle-collapse", "bundle-expand", "bundle-detail-spec", "bundle-detail-log", "bundle-detail-loading", "bundle-detail-empty", "bundle-select-tip"] {
            let (a, b) = (en.t(key), pt.t(key));
            assert!(!a.is_empty() && a != key && !b.is_empty() && b != key, "{key}: {a:?} / {b:?}");
            if !matches!(key, "bundle-detail-spec" | "bundle-detail-log") {
                assert_ne!(a, b, "{key} is translated");
            }
        }
        assert_eq!(pt.ta("bundle-progress", &[("done", 2.into()), ("n", 3.into())]), "2/3 feitos");
        assert_eq!(en.ta("bundle-progress", &[("done", 2.into()), ("n", 3.into())]), "2/3 done");
    }
}
