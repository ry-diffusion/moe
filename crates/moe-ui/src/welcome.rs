//! The chat's two empty screens as `impl Ui` (card #658): the hero of a new conversation and the orchestrator's welcome. What they do to the
//! shell (open the board, open "create", fill the composer) goes through [`ShellActions`]; what they read comes in as arguments.

use std::path::PathBuf;

use gpui::component::{h_flex, v_flex};
use gpui::{div, prelude::*, AnimationExt as _, AnyElement, Context, ElementId, FontWeight, Hsla};
use moe_i18n::I18n;

use crate::avatar::Character;
use crate::avatar_stage::Slot;
use crate::motion;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal, RAD_LG, SP_1, SP_2, SP_3, SP_4, SP_6, TXT_HEAD, TXT_MD, TXT_SM};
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

/// One suggestion pill: a click puts its text in the composer.
fn suggestion<V: ShellActions>(id: ElementId, text: String, p: Pal, cx: &mut Context<V>) -> gpui::Stateful<gpui::Div> {
    let fill = text.clone();
    div()
        .id(id)
        .px(z(SP_3))
        .py(z(SP_2))
        .rounded(z(999.))
        .border_1()
        .border_color(p.border)
        .text_size(z(TXT_MD))
        .text_color(p.muted)
        .cursor_pointer()
        .hover(move |s| s.bg(p.hover).text_color(p.text))
        .child(text)
        .on_click(cx.listener(move |this: &mut V, _, window, cx| this.fill_composer(fill.clone(), window, cx)))
}

impl Ui {
    /// The orchestrator's welcome: what it does, the board at a glance, ways to start. `name` is the project's display name.
    pub fn orchestrator_empty<V: ShellActions>(&self, i: &I18n, reads: &impl ShellReads, project: PathBuf, name: String, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let count = |l: &str| reads.lane_count(&project, l);
        let stat = |label: String, n: usize, color: Hsla| {
            v_flex()
                .items_center()
                .gap(z(SP_1))
                .px(z(SP_4))
                .py(z(SP_3))
                .rounded(z(RAD_LG))
                .bg(p.fill)
                .min_w(z(96.))
                .child(div().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).text_color(if n > 0 { color } else { p.subtle }).child(n.to_string()))
                .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(label))
        };
        let sugs = ["orch-sug-state", "orch-sug-fix", "orch-sug-plan", "orch-sug-review"];
        let pb = project.clone();
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(z(SP_4))
            .px(z(GUTTER))
            // enter() spans the width: each piece centers itself inside it.
            .child(enter(
                div().flex().justify_center().child(div().size(z(64.)).rounded(z(RAD_LG)).bg(p.acc.opacity(0.14)).flex().items_center().justify_center().child(
                    gpui::svg().path(moe_core::ph!("tree-structure")).size(z(30.)).flex_none().text_color(p.acc),
                )),
                eid("orch-e-i", 0),
            ))
            .child(enter(div().text_center().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child(i.ta("orch-session", &[("name", name.into())])), eid("orch-e-t", 0)))
            .child(enter(div().flex().justify_center().child(div().w_full().max_w(z(560.)).text_center().text_color(p.muted).child(i.t("orch-empty-sub"))), eid("orch-e-s", 0)))
            .child(enter(
                h_flex()
                    .w_full()
                    .justify_center()
                    .flex_wrap()
                    .id("orch-e-board")
                    .gap(z(SP_2))
                    .cursor_pointer()
                    .child(stat(i.t("lane-inbox"), count("inbox"), p.text))
                    .child(stat(i.t("lane-building"), count("building") + count("validating"), p.acc))
                    .child(stat(i.t("lane-needs_you"), count("needs_you"), p.amber))
                    .child(stat(i.t("lane-ready"), count("ready"), p.green))
                    .on_click(cx.listener(move |this: &mut V, _, _, cx| this.open_board(pb.clone(), cx))),
                eid("orch-e-b", 0),
            ))
            .child(h_flex().gap(z(SP_2)).flex_wrap().justify_center().max_w(z(640.)).children(sugs.iter().enumerate().map(|(n, k)| suggestion(eid("orch-sug", n as u64), i.t(k), p, cx))))
            .into_any_element()
    }

    /// The new conversation's hero: the chibi, a title, ways to start and "create". `folder` is the working folder's name.
    pub fn hero<V: ShellActions>(&self, i: &I18n, folder: String, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let sugs = ["sug-build", "sug-review", "sug-audit", "sug-feature"];
        let p = *p;
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(z(SP_4))
            .px(z(GUTTER))
            .child(enter(div().flex().justify_center().child(self.avatar_view(Slot::Hero, Character::Moe, f32::from(z(120.)), cx)), eid("hero-i", 0)))
            .child(enter(div().text_center().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child(i.t("hero-title")), eid("hero-t", 0)))
            .child(enter(div().text_center().text_color(p.muted).child(i.ta("hero-sub-in", &[("name", folder.into())])), eid("hero-s", 0)))
            .child(h_flex().gap(z(SP_2)).flex_wrap().justify_center().children(sugs.iter().enumerate().map(|(n, k)| {
                suggestion(eid("sug", n as u64), i.t(k), p, cx).with_animation(eid("sug-in", n as u64), motion::stagger(n), gpui::Styled::opacity)
            })))
            .child(gpui::component::button::Button::new("hero-create").label(i.t("create-hero")).on_click(cx.listener(|this: &mut V, _, _, cx| this.open_create(cx))))
            .into_any_element()
    }
}
