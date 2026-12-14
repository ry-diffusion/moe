//! Rendering: projects → branches → sessions on
//! the left, an Overview inspector on the right, thinking shown while it streams.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, ElementId, FontWeight, Hsla, IntoElement, Render, Window, div,
    prelude::*, svg};

use gpui::component::button::ButtonVariants as _;
use gpui::component::menu::DropdownMenu as _;
use gpui::component::menu::ContextMenuExt as _;
use gpui::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};

use crate::app::{Moe, NewSession, NewProject, Stop, ToggleSidebar, ToggleInspector, ToggleLang, OpenFolder, AttachImage, CopyLast, OpenSettings, GoBack, ShowTerminal, ShowBrowser, ShowSide, ShowChanges, ShowDesign, ShowResources, ToggleSideArea, OpenBoard, Minimize, Zoom, GoForward, FocusComposer, ClearSelection, FindInChat, FindNext, FindPrev, CloseFind};
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, SP_6, RAD_MD, ROW_LIST, TXT_BASE, GLYPH_MD};
use moe_proto::SessionRead;

pub(crate) mod avatars;
mod ask;
mod bands;
mod card_badge;
mod chat;
pub(crate) use bands::BandInfo;
pub(crate) use chat::rows_in;
#[cfg(test)]
pub(crate) use chat::transcript_rows;
mod chrome;
mod create;
pub(crate) mod composer;
mod inspector;
mod file_chip;
pub(crate) mod group_chat;
pub(crate) use moe_ui::iobox::fence;
pub(crate) use moe_ui::iobox::{dialog_body, open_dialog, open_dialog_with};
pub(crate) use moe_ui::iobox::open_preview_dialog;
use moe_ui::iobox;
mod items;
mod markdown;
pub(crate) mod reveal;
pub(crate) use moe_ui::morph;
mod popovers;
mod progress_chip;
mod session_index;
mod sidebar;
mod sidebar_footer;
mod sidebar_menus;
mod sidebar_recent;
mod sidebar_tabs;
mod sidebar_top;
mod tools;

use popovers::ContextPopover;
use popovers::LimitRow;
use moe_ui::artifacts::artifact_icon;
use chrome::cds_icon_btn;
use moe_ui::artifacts::chart_view;
use popovers::context_ring;
use popovers::context_ring_img;
use moe_ui::artifacts::diff_view;
use markdown::leading_card_id;
use moe_ui::chat::legacy_error_text;
use moe_ui::artifacts::mermaid_view;
use popovers::render_limit_rows;
use popovers::session_context_usage;
use tools::steps_summary;
use moe_ui::artifacts::svg_for_theme;
use moe_ui::artifacts::svg_view;
use tools::tool_label;

// Workspace dimensions shared by the rail, toolbar, and transcript.
const COLUMN: f32 = 744.;

const GUTTER: f32 = SP_6;

const SIDEBAR_W: f32 = 248.;

const INSPECTOR_W: f32 = 292.;

const BAR_H: f32 = 40.;

const ROW_H: f32 = ROW_LIST;

// Claude Desktop (CDS) icon scale calibrated for Moe's ZOOM (1.2):
// md = 20px (z(SP_4) ≈ 20.4px), sm = 16px (z(SP_4) ≈ 16.8px), xs = 12-13px (z(SP_3) ≈ 13.8px).
pub(crate) const IC_XS: f32 = 11.5;

pub(crate) const IC_SM: f32 = 14.;

pub(crate) const IC_MD: f32 = 17.;

/// Keys in `Moe::open` for the inspector's expandable sections (never a transcript index).
const CTX_KEY: usize = usize::MAX - 1;

const MCP_KEY: usize = usize::MAX - 2;

const MCP_MORE_KEY: usize = usize::MAX - 3;

pub(super) fn eid(name: &'static str, n: u64) -> ElementId {
    ElementId::NamedInteger(name.into(), n)
}

/// Stable per-row key across sessions.
pub(super) fn key(sid: u64, idx: usize) -> u64 {
    sid * 1_000_000 + idx as u64
}

pub(super) fn hash(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603u64, |h, b| (h ^ u64::from(b)).wrapping_mul(1099511628211))
}

pub(crate) fn icon(path: &'static str, size: f32, color: Hsla) -> gpui::Svg {
    svg().path(path).size(z(size)).flex_none().text_color(color)
}

/// Badge geometry for a busy icon: (spinner size, disc size, offset past the icon's corner), all in
/// unzoomed units and derived from the icon size so the layout box never changes.
pub(crate) fn busy_badge_metrics(icon_size: f32) -> (f32, f32, f32) {
    let spinner = icon_size * 0.55;
    let disc = icon_size * 0.72;
    (spinner, disc, -(disc - icon_size * 0.5).max(0.) * 0.35)
}

/// The icon at its normal size; while `busy` a small spinner badge sits over its bottom-right corner
/// on a `bg` disc. The badge is absolute, so toggling `busy` never changes the box.
pub(crate) fn icon_busy(id: impl Into<ElementId>, path: &'static str, size: f32, color: Hsla, busy: bool, bg: Hsla) -> gpui::Div {
    let el = div().relative().size(z(size)).flex_none().child(icon(path, size, color));
    if busy { el.child(busy_badge(id, size, color, bg)) } else { el }
}

/// The spinner badge itself: absolute, bottom-right of a `size` icon box, on a `bg` disc.
pub(crate) fn busy_badge(id: impl Into<ElementId>, size: f32, color: Hsla, bg: Hsla) -> gpui::Div {
    let (sp, disc, off) = busy_badge_metrics(size);
    div()
        .absolute()
        .bottom(z(off))
        .right(z(off))
        .size(z(disc))
        .rounded_full()
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .child(crate::spinner::ispinner(id, f32::from(z(sp)), color))
}

/// Fixed 18×18 centered slot so leading sidebar icons and labels share one vertical grid.
pub(super) fn icon_slot(el: impl IntoElement) -> gpui::Div {
    div().size(z(GLYPH_MD)).flex_none().flex().items_center().justify_center().child(el)
}

/// Claude's step-in: 220 ms ease-out, 4 px rise.
pub(super) fn enter(el: impl IntoElement, id: ElementId) -> impl IntoElement {
    div().relative().w_full().child(el).with_animation(id, moe_ui::motion::timed(moe_ui::motion::STEP_IN), |el, v| el.opacity(v).top(z(SP_1) * (1. - v)))
}

pub(crate) fn secs_text(s: u64) -> String {
    if s >= 3600 { format!("{}h{:02}m", s / 3600, s / 60 % 60) } else if s >= 60 { format!("{}m{:02}s", s / 60, s % 60) } else { format!("{s}s") }
}

pub(super) fn tokens_text(n: u64) -> String {
    if n >= 1_000_000 { format!("{:.1}M", n as f64 / 1e6) } else if n >= 1000 { format!("{:.1}k", n as f64 / 1e3) } else { n.to_string() }
}

pub(crate) fn color_of(p: &Pal, c: moe_plugins::wit_ui::Color) -> Hsla {
    use moe_plugins::wit_ui::Color;
    match c {
        Color::Accent => p.acc,
        Color::Red => p.red,
        Color::Amber => p.amber,
        Color::Green => p.green,
        Color::Muted => p.subtle,
    }
}

/// [`color_of`] for the neutral notification colour (toasts and the title-bar chip).
pub(crate) fn notice_color_of(p: &Pal, c: moe_core::notice::Color) -> Hsla {
    use moe_core::notice::Color;
    match c {
        Color::Accent => p.acc,
        Color::Red => p.red,
        Color::Amber => p.amber,
        Color::Green => p.green,
        Color::Muted => p.subtle,
    }
}

/// Expanded content at its full height, fading and sliding in as it opens. A measured
/// height reveal clipped text that grew after it was measured (streamed, selectable).
pub(super) fn reveal(id: ElementId, open: bool, content: impl IntoElement) -> AnyElement {
    if !open {
        return div().into_any_element();
    }
    div()
        .w_full()
        .child(content)
        .with_animation(id, moe_ui::motion::timed(moe_ui::motion::STEP_IN), |el, v| el.opacity(v).mt(z(-SP_2) * (1. - v)))
        .into_any_element()
}

/// What a dragged session row carries, and its drag preview.
#[derive(Clone)]
pub struct DragSession {
    id: u64,
    title: String,
}

impl Render for DragSession {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        div().px(z(SP_3)).py(z(SP_1)).rounded(z(RAD_MD)).bg(p.card).border_1().border_color(p.border).shadow_md().text_size(z(TXT_BASE)).text_color(p.text).child(self.title.clone())
    }
}

/// Claude Code's working glyph: ·✢✳✶✻✽ and back, 120 ms a frame.
///
/// The animation is stepped (one step per glyph frame), so gpui re-renders the owning view only when
/// the glyph changes (a timer, 8.3 Hz) and not on every display-link frame (card #332): before, a
/// working agent forced a full-window layout 60-120 times a second.
pub(crate) fn glyph(id: &'static str, color: Hsla) -> impl IntoElement {
    thinking_glyph(ElementId::Name(id.into()), color)
}

pub(super) fn thinking_glyph(id: ElementId, color: Hsla) -> impl IntoElement {
    div().w(z(SP_4)).flex().justify_center().text_color(color).font_weight(FontWeight::BOLD).with_animation(id, Animation::new(Duration::from_millis(GLYPH_CYCLE_MS)).repeat().with_steps(GLYPH_FRAMES.len()), |el, v| el.child(glyph_frame(v)))
}

/// The running-row pulse dot: 1100 ms, 11 steps (100 ms), so it re-renders 10 times a second, not per display frame (card #332).
pub(super) fn pulse_animation() -> Animation {
    Animation::new(Duration::from_millis(1100)).repeat().with_easing(gpui::pulsating_between(0.4, 1.)).with_steps(11)
}

/// Steps in one cycle of the rotating "thinking" verbs (~44 min before the sequence repeats).
pub(super) const VERB_STEPS: usize = 1024;

/// The live "thinking" word: a gerund from the whole list, a new one every 2.6 s, the same sequence for the same `seed` (a turn).
pub(crate) fn thinking_verb_label(id: ElementId, lang: moe_i18n::Lang, seed: u64, highlight: Hsla) -> AnyElement {
    div()
        .with_animation(id, verbs_animation(VERB_STEPS), move |el, v| {
            let n = ((v * VERB_STEPS as f32) as u64).min(VERB_STEPS as u64 - 1);
            el.child(crate::shimmer::ShimmerText::new(format!("{}…", lang.thinking_verb(seed, n))).id("working").highlight_color(highlight).duration(Duration::from_millis(moe_i18n::THINKING_VERB_MS)))
        })
        .into_any_element()
}

/// The rotating "thinking" verbs: one step per verb of a 2600 ms-per-verb cycle (card #332).
pub(super) fn verbs_animation(len: usize) -> Animation {
    Animation::new(Duration::from_millis(moe_i18n::THINKING_VERB_MS * len as u64)).repeat().with_steps(len)
}

const GLYPH_FRAMES: [&str; 10] = ["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"];
const GLYPH_CYCLE_MS: u64 = 1200;

/// The glyph drawn at animation progress `v` (0..1).
fn glyph_frame(v: f32) -> &'static str {
    GLYPH_FRAMES[((v * GLYPH_FRAMES.len() as f32) as usize).min(GLYPH_FRAMES.len() - 1)]
}

#[cfg(test)]
mod glyph_tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    struct Host {
        renders: Rc<Cell<usize>>,
        glyph: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            div().child(if self.glyph { thinking_glyph(ElementId::Name("g".into()), Hsla::default()).into_any_element() } else { div().into_any_element() })
        }
    }

    #[test]
    fn frames_are_unchanged() {
        // Same frame the old continuous mapping gave at every 120 ms step and mid-step.
        let want = ["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"];
        for (i, w) in want.iter().enumerate() {
            assert_eq!(glyph_frame(i as f32 / 10.), *w);
            assert_eq!(glyph_frame((i as f32 + 0.5) / 10.), *w);
        }
        assert_eq!(glyph_frame(1.0), "✢");
    }

    /// A working glyph re-renders its view once per 120 ms frame (10 a cycle) and requests no display-link
    /// frames, so the window is not laid out every frame.
    #[gpui::test]
    fn glyph_tick_renders_at_frame_rate_not_per_display_frame(cx: &mut gpui::TestAppContext) {
        let renders = Rc::new(Cell::new(0));
        let r = renders.clone();
        let (_, vcx) = cx.add_window_view(move |_, _| Host { renders: r, glyph: true });
        let base = renders.get();
        // No display-link frame is pending: nothing for a 60-120 Hz loop to run.
        let pending = vcx.update(gpui::Window::simulate_next_frame);
        assert_eq!(pending, 0);
        for _ in 0..10 {
            vcx.executor().advance_clock(Duration::from_millis(120));
            vcx.run_until_parked();
        }
        let n = renders.get() - base;
        assert!((9..=11).contains(&n), "10 frames in one 1200 ms cycle, got {n} renders");
    }

    struct AllHost;

    impl Render for AllHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(div().size(z(SP_1)).with_animation("pulse", pulse_animation(), gpui::Styled::opacity))
                .child(crate::spinner::ispinner("spin", 20., Hsla::default()))
                .child(thinking_verb_label(ElementId::Name("verbs".into()), moe_i18n::Lang::PtBr, 1, Hsla::white()))
                // A running tool headline, a thinking preview and the connecting label.
                .child(crate::shimmer::ShimmerText::new("cargo build").id("mc-sh").highlight_color(Hsla::white()).duration(Duration::from_millis(3000)))
                .child(crate::shimmer::ShimmerText::new("compacting").id("compact-sh").duration(Duration::from_millis(3000)))
                .child(thinking_glyph(ElementId::Name("g".into()), Hsla::default()))
        }
    }

    /// A working agent's row pulse, toolbar spinner, verbs and glyph request no display-frame redraws.
    #[gpui::test]
    fn working_animations_request_no_display_frames(cx: &mut gpui::TestAppContext) {
        cx.update(gpui::component::init);
        let (_, vcx) = cx.add_window_view(|_, _| AllHost);
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0);
        for _ in 0..30 {
            vcx.executor().advance_clock(Duration::from_millis(100));
            vcx.run_until_parked();
            assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0);
        }
    }

    #[gpui::test]
    fn no_glyph_no_renders(cx: &mut gpui::TestAppContext) {
        let renders = Rc::new(Cell::new(0));
        let r = renders.clone();
        let (_, vcx) = cx.add_window_view(move |_, _| Host { renders: r, glyph: false });
        let base = renders.get();
        vcx.executor().advance_clock(Duration::from_millis(1200));
        vcx.run_until_parked();
        assert_eq!(renders.get(), base);
    }
}

impl Render for Moe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Nothing a frame reads may wait for the Host's mailbox (card #502): the guard counts it if something does.
        let _no_waiting = moe_host::actor::render_scope();
        self.ui.avatar_frame();
        self.sync_card_titles();
        let p = Pal::of(cx);
        self.sync_exits(cx);
        self.sync_placeholder(window, cx);
        // A new question card takes the keyboard, unless the user is mid-message (Claude yields to a draft too).
        if self.ask_autofocus.is_some() && self.ask_autofocus == self.current_id() {
            self.ask_autofocus = None;
            if self.composer.read(cx).value().trim().is_empty() {
                window.focus(&self.ask_focus, cx);
            }
        }
        for im in self.attachments.iter().cloned().chain(self.design_refs.list.iter().filter_map(|r| r.img.clone())).collect::<Vec<_>>() {
            self.texture(&im);
        }
        let board = self.board.clone();
        let viewport = window.viewport_size().width;
        let mut chat_width = viewport;
        if self.sidebar_open {
            chat_width -= z(SIDEBAR_W);
        }
        if let (Some(sid), None) = (self.current_id(), &board) {
            if self.is_group_chat(sid) {
                if self.members_open {
                    chat_width -= z(group_chat::MEMBERS_W);
                }
            } else if self.inspector_open {
                chat_width -= Self::inspector_width(viewport);
            }
            let layout = self.layout_mut(sid);
            if layout.side_open()
                && let Some(flex) = layout.side_flex()
            {
                chat_width = (chat_width - gpui::px(crate::panels::SPLITTER_LINE)) / (1. + flex);
            }
        }
        let gutter = if chat_width <= z(560.) { z(SP_4) } else { z(GUTTER) };
        let creating = self.create.is_some();
        let chat = match &board {
            _ if creating => self.create_view(&p, cx),
            Some(project) => self.board_view(project, &p, cx),
            None => self.chat(&p, gutter, cx),
        };
        // Card #621: an answer being revealed asks for its own frames, and stops asking when it is all drawn.
        if self.ui.reveal_pending.get() {
            window.request_animation_frame();
        }
        // The chat column is the session's main tile; panes open beside it (crate::tiles).
        let acc = p.acc;
        // A design element dragged from the Design tab lands in the composer wherever it is dropped on the chat.
        let chat_col = v_flex().size_full().min_w_0().overflow_hidden().bg(p.content).drag_over::<crate::design_ref::DesignDrag>(move |st, _, _, _| st.bg(acc.opacity(0.06))).on_drop(cx.listener(|this, d: &crate::design_ref::DesignDrag, _, cx| this.add_design_ref(d, cx))).child(chat).when(board.is_none() && !creating, |d| d.child(self.bands(&p, gutter, cx)).child(self.agent_band(&p, gutter, cx)).child(self.composer(&p, gutter, cx))).into_any_element();
        // Orchestrator ⇄ Board: the incoming tab fades in (the id differs per tab, so it plays on a switch only, not on a session change).
        let chat_col = moe_ui::motion::toggle(div().size_full().child(chat_col), if board.is_some() { "tab-board" } else { "tab-chat" }, moe_ui::motion::Kind::Crossfade, true, cx);
        // The tab that just left fades out under it, closed to input, until its exit is over (card #633).
        let outgoing = self.exits.tab.leaving.shown().map(|(was, _)| was.clone()).map(|was| {
            let body = match &was {
                crate::app::exits::Tab::Board(project) => self.board_view(project, &p, cx),
                crate::app::exits::Tab::Chat => self.chat(&p, gutter, cx),
            };
            let id = if was.is_board() { "tab-board" } else { "tab-chat" };
            div().absolute().top(z(BAR_H)).left_0().right_0().bottom_0().child(moe_ui::motion::leaving(div().size_full().min_w_0().overflow_hidden().bg(p.content).child(body), id, moe_ui::motion::Kind::Crossfade, false, cx))
        });
        let main_area = if let (Some(sid), None) = (self.current_id(), &board) { div().relative().flex_1().min_w_0().h_full().pt(z(BAR_H)).child(self.tiles_view(sid, chat_col, &p, window, cx)).children(outgoing).into_any_element() } else {
            self.hide_browser();
            div().relative().flex_1().min_w_0().h_full().pt(z(BAR_H)).child(chat_col).children(outgoing).into_any_element()
        };
        let booting = self.booting;
        v_flex()
            .relative()
            .size_full()
            // One material behind the rail and title bar avoids stacking translucent fills.
            .bg(if self.sidebar_open { p.rail() } else { p.chrome })
            .key_context("Moe")
            .track_focus(&self.focus)
            .text_color(p.text)
            .on_action(cx.listener(|this, _: &NewSession, window, cx| this.new_session(window, cx)))
            .on_action(cx.listener(|this, _: &NewProject, _, cx| this.new_project(cx)))
            .on_action(cx.listener(|this, _: &Stop, window, cx| this.stop(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| this.toggle_inspector(cx)))
            .on_action(cx.listener(|this, _: &ToggleLang, window, cx| this.toggle_lang(window, cx)))
            .on_action(cx.listener(|this, _: &OpenFolder, _, cx| this.pick_folder(cx)))
            .on_action(cx.listener(|this, _: &AttachImage, _, cx| this.pick_images(cx)))
            .on_action(cx.listener(|this, _: &CopyLast, _, cx| this.copy_last(cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.go(true, cx)))
            .on_action(cx.listener(|this, _: &ShowTerminal, window, cx| this.toggle_pane(crate::tiles::Pane::Terminal, window, cx)))
            .on_action(cx.listener(|this, _: &ShowBrowser, window, cx| this.toggle_pane(crate::tiles::Pane::Browser, window, cx)))
            .on_action(cx.listener(|this, _: &ShowSide, window, cx| this.toggle_pane(crate::tiles::Pane::Side, window, cx)))
            .on_action(cx.listener(|this, _: &ShowDesign, window, cx| this.toggle_pane(crate::tiles::Pane::Design, window, cx)))
            .on_action(cx.listener(|this, _: &ShowResources, window, cx| this.toggle_pane(crate::tiles::Pane::Resources, window, cx)))
            .on_action(cx.listener(|this, _: &ShowChanges, window, cx| this.toggle_pane(crate::tiles::Pane::Changes, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSideArea, window, cx| this.toggle_side_area(window, cx)))
            .on_action(cx.listener(|this, _: &OpenBoard, _, cx| {
                let project = this.current().map_or_else(|| this.cwd.clone(), |s| s.card_id().and_then(|c| moe_host::store::read("card", |db| db.card(c))).map_or_else(|| s.cwd().to_path_buf(), |c| PathBuf::from(c.project)));
                this.open_board(project, cx);
            }))
            .on_action(cx.listener(|_, _: &Minimize, window, _| window.minimize_window()))
            .on_action(cx.listener(|_, _: &Zoom, window, _| window.zoom_window()))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go(false, cx)))
            .on_action(cx.listener(|this, _: &FocusComposer, window, cx| this.composer.update(cx, |s, cx| s.focus(window, cx))))
            .on_action(cx.listener(|this, _: &ClearSelection, _, cx| this.clear_session_selection(cx)))
            .on_action(cx.listener(|this, _: &FindInChat, window, cx| this.open_chat_find(window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| this.step_chat_find(true, cx)))
            .on_action(cx.listener(|this, _: &FindPrev, _, cx| this.step_chat_find(false, cx)))
            .on_action(cx.listener(|this, _: &CloseFind, window, cx| this.close_chat_find(window, cx)))
            // The workspace bar stays above the scrollable columns.
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(&p, cx))
                    .child(main_area)
                    .when(self.current_id().is_some() && board.is_none(), |d| {
                        match self.current_id().filter(|&sid| self.is_group_chat(sid)) {
                            // A group chat has its members at the right, where a session has its overview (card #647).
                            Some(sid) => d.when(self.members_open, |d| d.child(div().h_full().pt(z(BAR_H)).child(div().h_full().bg(p.content).child(self.members_panel(sid, &p, cx))))),
                            None => d.child(div().h_full().pt(z(BAR_H)).child(div().h_full().bg(p.content).child(self.inspector(&p, viewport, cx)))),
                        }
                    }),
            )
            .child(div().debug_selector(|| "tb-wrap".into()).absolute().top_0().left_0().right_0().child(self.title_bar(&p, viewport, cx)))
            .child(self.toast_stack(&p, cx))
            .child(morph::layer(cx))
            .when(booting, |d| d.child(self.splash(&p)))
    }
}

#[cfg(test)]
mod busy_badge_tests {
    use super::busy_badge_metrics;

    #[test]
    fn badge_is_a_fraction_of_the_icon() {
        let (sp, disc, _) = busy_badge_metrics(20.);
        assert!((0.5..=0.6).contains(&(sp / 20.)));
        assert!(disc > sp && disc < 20.);
    }
}

/// The shared status glyph (card #622): the spinner while running, otherwise the state's icon, all in the state's colour.
pub(crate) fn status_icon(id: impl Into<ElementId>, size: f32, st: moe_ui::status::Status, p: &Pal) -> AnyElement {
    let color = st.color(p);
    match st.icon() {
        // The spinner takes raw pixels, the icons are zoomed: scale it so a row does not shift when it finishes.
        None => crate::spinner::ispinner(id, size * moe_ui::theme::ZOOM, color).into_any_element(),
        Some(path) => icon(path, size, color).into_any_element(),
    }
}

/// Status icon of a subagent step: spinner while running, failure or done icon after.
pub(crate) fn step_status_icon(id: impl Into<ElementId>, size: f32, st: &moe_core::SubagentStep, p: &Pal) -> AnyElement {
    use moe_ui::status::Status;
    status_icon(id, size, if !st.done { Status::Running } else if st.failed { Status::Failed } else { Status::Ok }, p)
}

/// Card #460 (ADR 0055, follow-up 1): the views read sessions through `Moe::sessions()`, not `host.sessions`. This
/// counts the reads that still go around that door and only lets the number go down; lower `BYPASS_READS` in the same
/// commit that removes a read. The goal is 0, so Host can leave the `Moe` entity without a view noticing.
#[cfg(test)]
mod session_reads_ratchet {
    /// Reads (and writes) that go around the door under `crates/moe/src/view`, comment lines excluded: the host's
    /// sessions, the host's concrete current session (`.cur()`), the selection (`host.current`) and `session_mut`.
    const BYPASS_READS: usize = 0;
    const PATTERNS: [&str; 4] = ["host.sessions", ".cur()", "host.current", "session_mut"];

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).expect("the views directory") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    fn count() -> usize {
        let mut files = Vec::new();
        rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/view"), &mut files);
        files
            .iter()
            .map(|p| {
                let src = std::fs::read_to_string(p).expect("a view file");
                // The test module of this file names the pattern in its own text.
                let src = src.split("mod session_reads_ratchet").next().unwrap_or_default();
                let code: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
                let squeezed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
                PATTERNS.iter().map(|pat| squeezed.matches(pat).count()).sum::<usize>()
            })
            .sum()
    }

    #[test]
    fn views_read_sessions_through_the_accessor() {
        let n = count();
        // Equal, not just "at most": a read removed must lower the constant in the same commit, so it can never creep back.
        assert_eq!(n, BYPASS_READS, "{n} bypass reads in the views ({PATTERNS:?}), the ratchet holds {BYPASS_READS}: read through `Moe::sessions()`/`current()`/`current_id()`, and lower BYPASS_READS when a read goes");
    }
}

/// Card #622: every state renders through `status_icon` in light and dark, in a box of the same size,
/// so a row never shifts when its state changes.
#[cfg(test)]
mod status_icon_tests {
    use gpui::{Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px};
    use moe_ui::status::Status;

    use super::{Pal, status_icon};

    struct Probe(Status, bool);

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (st, dark) = (self.0, self.1);
            div().size(px(200.)).child(div().debug_selector(|| "probe".into()).child(status_icon("probe-sp", 16., st, &Pal::new(dark))))
        }
    }

    #[gpui::test]
    fn each_state_draws_in_light_and_dark_in_one_box(cx: &mut TestAppContext) {
        let mut sizes = vec![];
        for dark in [false, true] {
            for st in Status::ALL {
                let (_, vcx) = cx.add_window_view(|_, _| Probe(st, dark));
                vcx.run_until_parked();
                let b = vcx.debug_bounds("probe").unwrap_or_else(|| panic!("{st:?} dark={dark} drew nothing"));
                sizes.push((st, dark, b.size));
            }
        }
        let first = sizes[0].2;
        for (st, dark, s) in &sizes {
            assert_eq!(*s, first, "{st:?} dark={dark} changes the box");
        }
    }
}
