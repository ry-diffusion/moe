//! The chat's two empty screens as `impl Ui` (card #658): the hero of a new conversation and the orchestrator's welcome. What they do to the
//! shell (open the board, open "create", fill the composer) goes through [`ShellActions`]; what they read comes in as arguments.
//!
//! Since card #740 both have the reference's shape and density: no character and no big icon, a title, one short line, one main action, the
//! ways to start as small pills and a row of shortcuts that show their keys.

use std::path::PathBuf;

use gpui::component::{h_flex, v_flex};
use gpui::{div, prelude::*, Action, AnimationExt as _, AnyElement, App, Context, ElementId, FontWeight, Hsla, SharedString, Window};
use moe_i18n::I18n;

use crate::motion;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal, RAD_SM, SP_1, SP_2, SP_3, SP_6, TXT_HEAD, TXT_SM};
use crate::ui::Ui;

/// The chat's side gutter.
const GUTTER: f32 = SP_6;

fn eid(name: &'static str, n: u64) -> ElementId {
    ElementId::NamedInteger(name.into(), n)
}

/// Claude's step-in: 220 ms ease-out, 4 px rise.
fn enter(el: impl IntoElement, id: ElementId) -> impl IntoElement {
    div().relative().w_full().child(el).with_animation(id, motion::timed(motion::STEP_IN), |el, v| el.opacity(v).top(z(SP_1) * (1. - v)))
}

/// The widest the column of an empty screen grows: the reference keeps it narrow, so nothing floats in a sea of space.
pub const COLUMN_W: f32 = 560.;

/// One suggestion pill: a click puts its text in the composer.
fn suggestion<V: ShellActions>(id: ElementId, text: String, p: Pal, cx: &mut Context<V>) -> gpui::Stateful<gpui::Div> {
    let fill = text.clone();
    div()
        .id(id)
        .px(z(SP_3))
        .py(z(SP_1))
        .rounded(z(999.))
        .border_1()
        .border_color(p.border)
        .text_size(z(TXT_SM))
        .text_color(p.muted)
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover).text_color(p.text))
        .child(text)
        .on_click(cx.listener(move |this: &mut V, _, window, cx| this.fill_composer(fill.clone(), window, cx)))
}

/// The key of an action as the keymap binds it (⌘B on macOS, Ctrl+B elsewhere), or nothing when it is unbound. Drawn when the window is
/// at hand, since the keymap is the window's.
#[derive(IntoElement)]
struct KeyOf(Box<dyn Action>);

impl RenderOnce for KeyOf {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        div().children(gpui::component::kbd::Kbd::binding_for_action(&*self.0, None, window))
    }
}

/// A shortcut of an empty screen: its name and its key; a click runs it like the key would.
fn shortcut(id: &'static str, label: String, action: Box<dyn Action>, p: Pal) -> gpui::Stateful<gpui::Div> {
    let run = action.boxed_clone();
    h_flex()
        .id(SharedString::from(id))
        .debug_selector(move || id.to_string())
        .gap(z(SP_2))
        .px(z(SP_2))
        .py(z(SP_1))
        .rounded(z(RAD_SM))
        .text_size(z(TXT_SM))
        .text_color(p.subtle)
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover).text_color(p.text))
        .child(label)
        .child(KeyOf(action))
        .on_click(move |_, window, cx| window.dispatch_action(run.boxed_clone(), cx))
}

/// The row of shortcuts under an empty screen.
fn shortcuts(items: Vec<gpui::Stateful<gpui::Div>>) -> impl IntoElement {
    h_flex().debug_selector(|| "welcome-shortcuts".into()).gap(z(SP_1)).flex_wrap().justify_center().children(items)
}

/// The main action of an empty screen: the one filled button.
fn primary(id: &'static str, label: String) -> gpui::component::button::Button {
    use gpui::component::button::ButtonVariants as _;
    gpui::component::button::Button::new(id).primary().label(label).debug_selector(move || id.to_string())
}

impl Ui {
    /// The orchestrator's welcome: who it is, the board in one line, one main action (the board), ways to start and shortcuts. `name` is the
    /// project's display name.
    pub fn orchestrator_empty<V: ShellActions>(&self, i: &I18n, reads: &impl ShellReads, project: PathBuf, name: String, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        use crate::actions::{OpenBoard, OpenSettings, ShowTerminal};
        let p = *p;
        let count = |l: &str| reads.lane_count(&project, l);
        let stat = |label: String, n: usize, color: Hsla| {
            h_flex()
                .gap(z(SP_1))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(if n > 0 { color } else { p.subtle }).child(n.to_string()))
                .child(div().text_color(p.subtle).child(label))
        };
        let sugs = ["orch-sug-state", "orch-sug-fix", "orch-sug-plan", "orch-sug-review"];
        let (pb, pb2) = (project.clone(), project.clone());
        v_flex()
            .debug_selector(|| "orch-welcome".into())
            .flex_1()
            .items_center()
            .justify_center()
            .gap(z(SP_3))
            .px(z(GUTTER))
            .child(enter(div().debug_selector(|| "orch-title".into()).text_center().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child(i.ta("orch-session", &[("name", name.into())])), eid("orch-e-t", 0)))
            .child(enter(div().flex().justify_center().child(div().w_full().max_w(z(COLUMN_W)).text_center().text_color(p.muted).child(i.t("orch-empty-sub"))), eid("orch-e-s", 0)))
            // The board in one line; a click opens it too.
            .child(
                h_flex()
                    .id("orch-e-board")
                    .debug_selector(|| "orch-e-board".into())
                    .gap(z(SP_3))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded(z(RAD_SM))
                    .text_size(z(TXT_SM))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .child(stat(i.t("lane-inbox"), count("inbox"), p.text))
                    .child(stat(i.t("lane-building"), count("building") + count("validating"), p.acc))
                    .child(stat(i.t("lane-needs_you"), count("needs_you"), p.amber))
                    .child(stat(i.t("lane-ready"), count("ready"), p.green))
                    .on_click(cx.listener(move |this: &mut V, _, _, cx| this.open_board(pb.clone(), cx))),
            )
            .child(primary("orch-open-board", i.t("welcome-open-board")).on_click(cx.listener(move |this: &mut V, _, _, cx| this.open_board(pb2.clone(), cx))))
            .child(h_flex().gap(z(SP_2)).flex_wrap().justify_center().max_w(z(COLUMN_W)).children(sugs.iter().enumerate().map(|(n, k)| suggestion(eid("orch-sug", n as u64), i.t(k), p, cx))))
            .child(shortcuts(vec![
                shortcut("key-board", i.t("welcome-key-board"), Box::new(OpenBoard), p),
                shortcut("key-terminal", i.t("welcome-key-terminal"), Box::new(ShowTerminal), p),
                shortcut("key-settings", i.t("welcome-key-settings"), Box::new(OpenSettings), p),
            ]))
            .into_any_element()
    }

    /// The new conversation's hero: a title, one short line, one main action ("create"), ways to start and shortcuts (no character since
    /// card #732). `folder` is the working folder's name.
    pub fn hero<V: ShellActions>(&self, i: &I18n, folder: String, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        use crate::actions::{OpenFolder, OpenSettings, ShowTerminal};
        let sugs = ["sug-build", "sug-review", "sug-audit", "sug-feature"];
        let p = *p;
        v_flex()
            .debug_selector(|| "hero".into())
            .flex_1()
            .items_center()
            .justify_center()
            .gap(z(SP_3))
            .px(z(GUTTER))
            .child(enter(div().debug_selector(|| "hero-title".into()).text_center().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child(i.t("hero-title")), eid("hero-t", 0)))
            .child(enter(div().flex().justify_center().child(div().max_w(z(COLUMN_W)).text_center().text_color(p.muted).child(i.ta("hero-sub-in", &[("name", folder.into())]))), eid("hero-s", 0)))
            .child(primary("hero-create", i.t("create-hero")).on_click(cx.listener(|this: &mut V, _, _, cx| this.open_create(cx))))
            .child(h_flex().gap(z(SP_2)).flex_wrap().justify_center().max_w(z(COLUMN_W)).children(sugs.iter().enumerate().map(|(n, k)| {
                suggestion(eid("sug", n as u64), i.t(k), p, cx).with_animation(eid("sug-in", n as u64), motion::stagger(n), gpui::Styled::opacity)
            })))
            .child(shortcuts(vec![
                shortcut("key-folder", i.t("welcome-key-folder"), Box::new(OpenFolder), p),
                shortcut("key-terminal", i.t("welcome-key-terminal"), Box::new(ShowTerminal), p),
                shortcut("key-settings", i.t("welcome-key-settings"), Box::new(OpenSettings), p),
            ]))
            .into_any_element()
    }
}
