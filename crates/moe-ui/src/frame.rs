//! The window's frame (card #691): the title bar, the sidebar, the chat (or the board, or the start flow), the dock's panes, the bands, the
//! composer, the inspector, the toasts and the splash, composed from the screens that are `impl Ui`. It reads the shell through
//! [`ShellReads`] and acts through [`ShellActions`], so a client that implements the two draws the same window. The shell is the native
//! window: it hands the frame its entity, its events and the platform's `Render` trait.

use gpui::component::{h_flex, v_flex};
use gpui::{Context, IntoElement, Window, div, prelude::*};

use crate::actions::{
    AttachImage, ClearSelection, CloseFind, CopyLast, FindInChat, FindNext, FindPrev, FocusComposer, GoBack, GoForward, Minimize, NewProject, NewSession, OpenBoard, OpenFolder,
    OpenSettings, ShowBrowser, ShowChanges, ShowDesign, ShowResources, ShowSide, ShowTerminal, Stop, ToggleInspector, ToggleLang, ToggleSideArea, ToggleSidebar, Zoom,
};
use crate::chrome::BAR_H;
use crate::scale::{SP_4, SP_6};
use crate::shell::{OutgoingTab, ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::{morph, motion};

/// Workspace dimensions shared by the rail, toolbar, and transcript.
const GUTTER: f32 = SP_6;

impl crate::Ui {
    /// The whole window. `shell` is the entity being drawn; the caller owns the platform's `Render` impl.
    pub fn frame<V: ShellActions + ShellReads>(shell: &mut V, window: &mut Window, cx: &mut Context<V>) -> impl IntoElement + use<V> {
        shell.ui().avatar_frame();
        let p = Pal::of(cx);
        // The chat column (the transcript, the bands and the composer) draws with its style's colours over the theme's (card #756);
        // read at every frame, so a new style is on screen at once. The default style returns the palette untouched.
        let chat_p = shell.ui().look().pal(p);
        shell.begin_frame(window, cx);
        let board = shell.board_project();
        let viewport = window.viewport_size().width;
        let mut chat_width = viewport;
        if shell.sidebar_open() {
            chat_width -= z(crate::sidebar::left_width(shell.ui()));
        }
        if let (Some(sid), None) = (shell.current_id(), &board) {
            if shell.is_group_chat(sid) {
                if shell.members_open() {
                    chat_width -= z(crate::group_view::MEMBERS_W);
                }
            } else if shell.inspector_open() {
                chat_width -= crate::inspector::inspector_width(viewport);
            }
            let layout = shell.layout_mut(sid);
            if layout.side_open()
                && let Some(flex) = layout.side_flex()
            {
                chat_width = (chat_width - gpui::px(crate::dock::SPLITTER_LINE)) / (1. + flex);
            }
        }
        let gutter = if chat_width <= z(560.) { z(SP_4) } else { z(GUTTER) };
        let creating = shell.creating();
        let chat = match &board {
            _ if creating => shell.ui().create_view(&*shell, &p, cx),
            Some(project) => {
                let cards = shell.board_cards(project, cx);
                shell.ui().board_view(&*shell, project, &cards, &p, cx)
            }
            None => crate::regions::Regions::of(&*shell, chat_p, gutter, cx).chat_view().into_any_element(),
        };
        // Card #621: an answer being revealed asks for its own frames, and stops asking when it is all drawn.
        if shell.ui().reveal_pending.get() {
            window.request_animation_frame();
        }
        // The chat column is the session's main tile; panes open beside it (crate::tiles).
        // The board and the start flow are not the chat: they keep the theme's palette.
        let chat_p = if board.is_some() || creating { p } else { chat_p };
        let acc = p.acc;
        // A design element dragged from the Design tab lands in the composer wherever it is dropped on the chat.
        let mut chat_col = v_flex()
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .bg(chat_p.content)
            .drag_over::<crate::design_ref::DesignDrag>(move |st, _, _, _| st.bg(acc.opacity(0.06)))
            .on_drop(cx.listener(|this, d: &crate::design_ref::DesignDrag, _, cx| this.add_design_ref(d, cx)))
            .child(chat);
        if board.is_none() && !creating {
            let props = shell.composer_props(&chat_p, gutter, cx);
            // The plugins' status band is out of the transcript column (card #734): `chat_look::status_place` says where it goes.
            let place = crate::chat_look::status_place(shell.ui().chat_look);
            let status = shell.ui().bands(&*shell, &chat_p, gutter, cx);
            let (over, foot) = if place == crate::chat_look::StatusPlace::OverComposer { (Some(status), None) } else { (None, Some(div().debug_selector(|| "status-foot".into()).flex_none().w_full().when(shell.plugin_bands().iter().any(|b| place != crate::chat_look::StatusPlace::Chin || b.notice.is_some()), |d| d.pb(z(crate::scale::SP_2))).child(status))) };
            chat_col = chat_col.children(over).child(shell.ui().agent_band(&*shell, &chat_p, gutter, cx)).child(shell.ui().composer(&*shell, props, &chat_p, cx)).children(foot);
        }
        let chat_col = chat_col.into_any_element();
        // Orchestrator ⇄ Board: the incoming tab fades in (the id differs per tab, so it plays on a switch only, not on a session change).
        let chat_col = motion::toggle(div().size_full().child(chat_col), if board.is_some() { "tab-board" } else { "tab-chat" }, motion::Kind::Crossfade, true, cx);
        // The tab that just left fades out under it, closed to input, until its exit is over (card #633).
        let outgoing = shell.outgoing_tab().map(|was| {
            let id = if matches!(was, OutgoingTab::Board(_)) { "tab-board" } else { "tab-chat" };
            let (body, p) = match was {
                OutgoingTab::Board(project) => {
                    let cards = shell.board_cards(&project, cx);
                    (shell.ui().board_view(&*shell, &project, &cards, &p, cx), p)
                }
                OutgoingTab::Chat => {
                    let chat_p = shell.ui().look().pal(p);
                    (crate::Ui::chat(shell, &chat_p, gutter, cx), chat_p)
                }
            };
            div().absolute().top(z(BAR_H)).left_0().right_0().bottom_0().child(motion::leaving(div().size_full().min_w_0().overflow_hidden().bg(p.content).child(body), id, motion::Kind::Crossfade, false, cx))
        });
        let main_area = if let (Some(sid), None) = (shell.current_id(), &board) {
            div().relative().flex_1().min_w_0().h_full().pt(z(BAR_H)).child(crate::Ui::tiles_view(shell, sid, chat_col, &p, window, cx)).children(outgoing).into_any_element()
        } else {
            shell.hide_browser();
            div().relative().flex_1().min_w_0().h_full().pt(z(BAR_H)).child(chat_col).children(outgoing).into_any_element()
        };
        let booting = shell.booting();
        let sidebar = shell.ui().sidebar(&*shell, &p, cx);
        let right = shell.current_id().filter(|_| board.is_none()).and_then(|sid| {
            if shell.is_group_chat(sid) {
                // A group chat has its members at the right, where a session has its overview (card #647).
                shell.members_open().then(|| div().h_full().pt(z(BAR_H)).child(div().h_full().bg(p.content).child(shell.ui().members_panel(&*shell, sid, &p, cx))))
            } else {
                Some(div().h_full().pt(z(BAR_H)).child(div().h_full().bg(p.content).child(shell.ui().inspector(&*shell, &p, viewport, cx))))
            }
        });
        let title_bar = shell.ui().title_bar(&*shell, &p, viewport, cx).into_any_element();
        let toasts = shell.ui().toast_stack(&*shell, &p, cx).into_any_element();
        let splash = booting.then(|| shell.ui().splash(&*shell, &p));
        v_flex()
            .relative()
            .size_full()
            // One material behind the rail and its part of the title bar avoids stacking translucent fills (card #732).
            .bg(p.frame_surfaces(shell.sidebar_open()).0)
            .key_context("Moe")
            .track_focus(shell.frame_focus())
            .text_color(p.text)
            .on_action(cx.listener(|this, _: &NewSession, window, cx| this.new_session(window, cx)))
            .on_action(cx.listener(|this, _: &NewProject, _, cx| this.new_project(cx)))
            .on_action(cx.listener(|this, _: &Stop, window, cx| this.stop(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| this.toggle_sidebar(cx)))
            .on_action(cx.listener(|this, _: &ToggleInspector, _, cx| this.toggle_inspector(cx)))
            .on_action(cx.listener(|this, _: &ToggleLang, window, cx| this.toggle_lang(window, cx)))
            .on_action(cx.listener(|this, _: &OpenFolder, _, cx| this.pick_folder(cx)))
            .on_action(cx.listener(|this, _: &AttachImage, _, cx| this.composer_pick_images(cx)))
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
            .on_action(cx.listener(|this, _: &OpenBoard, _, cx| this.open_current_board(cx)))
            .on_action(cx.listener(|_, _: &Minimize, window, _| window.minimize_window()))
            .on_action(cx.listener(|_, _: &Zoom, window, _| window.zoom_window()))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go(false, cx)))
            .on_action(cx.listener(|this, _: &FocusComposer, window, cx| this.focus_composer(window, cx)))
            .on_action(cx.listener(|this, _: &ClearSelection, _, cx| this.clear_session_selection(cx)))
            .on_action(cx.listener(|this, _: &FindInChat, window, cx| this.open_chat_find(window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| this.step_chat_find(true, cx)))
            .on_action(cx.listener(|this, _: &FindPrev, _, cx| this.step_chat_find(false, cx)))
            .on_action(cx.listener(|this, _: &CloseFind, window, cx| this.close_chat_find(window, cx)))
            // The workspace bar stays above the scrollable columns.
            .child(h_flex().flex_1().min_h_0().child(sidebar).child(main_area).children(right))
            .child(div().debug_selector(|| "tb-wrap".into()).absolute().top_0().left_0().right_0().child(title_bar))
            .child(toasts)
            .child(morph::layer(cx))
            // The image viewer covers the whole window, the sidebar and the title bar included (card #738).
            .child(crate::lightbox::layer(cx))
            .children(splash)
    }
}
