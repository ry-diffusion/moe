//! "What do you want to create?" (card #624, ADR 0086) as `impl Ui` (card #685): the idea, the plan in plain words, the yes, and the few steps
//! that only the user can do outside Moe. Plain words only: no branch, gate or worktree anywhere on it. The screen's state lives here; what the
//! buttons do (the Host writes the folder, a terminal tab runs `rojo serve`) goes through [`ShellActions`].

use std::collections::HashSet;
use std::path::PathBuf;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::Textarea;
use gpui::component::{Sizable as _, h_flex, v_flex};
use gpui::{AnyElement, Context, FontWeight, IntoElement, div, prelude::*};
use moe_core::starter::{Created, Plan, SetupId, SetupState};

use crate::kit::eid;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::theme::{SP_2, SP_3, SP_4, SP_5, RAD_MD, RAD_LG, TXT_SM, TXT_MD, TXT_BASE, TXT_TITLE, TXT_HEAD};
use crate::ui::Ui;

const EXAMPLES: [(&str, &str); 3] = [("create-example-roblox", "ex-roblox"), ("create-example-site", "ex-site"), ("create-example-app", "ex-app")];

pub enum Stage {
    /// Writing the idea.
    Idea,
    /// The plan is shown; nothing exists yet.
    Plan(Plan),
    /// The folder is being made.
    Working,
    /// The folder exists; these are the steps left for the user.
    Setup(SetupView),
}

pub struct SetupView {
    pub created: Created,
    /// Each step and what Moe last saw (`None` before the first look).
    pub states: Vec<(SetupId, Option<SetupState>)>,
    /// Steps the user said they did (the ones Moe cannot see).
    pub confirmed: HashSet<SetupId>,
    pub copied: Option<SetupId>,
    /// The terminal tab Moe opened for `rojo serve`: the session it belongs to and the tab.
    pub serve_tab: Option<(u64, u32)>,
}

impl SetupView {
    pub fn is_done(&self, id: SetupId) -> bool {
        self.confirmed.contains(&id) || self.states.iter().any(|(s, st)| *s == id && *st == Some(SetupState::Done))
    }

    pub fn all_done(&self) -> bool {
        self.states.iter().all(|(s, _)| self.is_done(*s))
    }
}

pub struct CreateFlow {
    pub parent: PathBuf,
    pub stage: Stage,
    /// A sentence for the user (already translated) when the last step could not go on.
    pub error: Option<String>,
}

impl Ui {
    pub fn create_view<V: ShellReads + ShellActions>(&self, shell: &V, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let i = shell.i18n();
        let Some(CreateFlow { parent, stage, error }) = shell.create_flow() else { return div().into_any_element() };
        // The screen settles in like a dialog; the stage is part of the id so each step (idea, plan, setup) plays it once.
        let stage_id = match stage {
            Stage::Idea => "create-idea",
            Stage::Plan(_) => "create-plan",
            Stage::Working => "create-working",
            Stage::Setup(_) => "create-setup",
        };
        let mut col = v_flex().debug_selector(move || format!("{stage_id}-screen")).w_full().max_w(z(640.)).gap(z(SP_4)).px(z(SP_5)).py(z(40.));
        col = col.child(div().text_size(z(TXT_HEAD)).font_weight(FontWeight::SEMIBOLD).child(i.t("create-title")));
        let where_row = h_flex()
            .gap(z(SP_2))
            .items_center()
            .text_size(z(TXT_MD))
            .text_color(p.muted)
            .child(format!("{}: {}", i.t("create-where"), parent.display()))
            .child(Button::new("create-change").ghost().xsmall().label(i.t("create-change")).on_click(cx.listener(|this: &mut V, _, _, cx| this.create_change_parent(cx))));
        match stage {
            Stage::Idea => {
                col = col
                    .child(div().text_color(p.muted).child(i.t("create-sub")))
                    .child(div().w_full().rounded(z(RAD_LG)).border_1().border_color(p.border).bg(p.card).px(z(SP_3)).py(z(SP_3)).text_size(z(TXT_BASE)).child(Textarea::new(shell.create_input()).appearance(false)))
                    .child(div().text_size(z(TXT_MD)).text_color(p.muted).child(i.t("create-examples")))
                    .child(h_flex().gap(z(SP_2)).flex_wrap().children(EXAMPLES.iter().enumerate().map(|(n, (key, id))| {
                        let key = *key;
                        div()
                            .id(eid(id, n as u64))
                            .px(z(SP_3))
                            .py(z(SP_2))
                            .rounded(z(999.))
                            .border_1()
                            .border_color(p.border)
                            .text_size(z(TXT_MD))
                            .text_color(p.muted)
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.hover).text_color(p.text))
                            .child(format!("{}…", i.t(key)))
                            .on_click(cx.listener(move |this: &mut V, _, window, cx| this.create_example(key, window, cx)))
                    })))
                    .child(where_row)
                    .child(h_flex().gap(z(SP_2)).child(Button::new("create-see-plan").primary().label(i.t("create-see-plan")).on_click(cx.listener(|this: &mut V, _, _, cx| this.create_see_plan(cx)))))
                    .child(Button::new("create-advanced").ghost().xsmall().label(i.t("create-advanced")).on_click(cx.listener(|this: &mut V, _, _, cx| this.new_project(cx))));
            }
            Stage::Plan(plan) => {
                col = col
                    .child(div().text_size(z(TXT_TITLE)).font_weight(FontWeight::MEDIUM).child(plan.idea.clone()))
                    .child(div().text_color(p.muted).child(format!("{} {}", i.t("create-plan-title"), i.t("create-plan-sub"))))
                    .child(v_flex().gap(z(SP_2)).children(plan.steps.iter().enumerate().map(|(n, k)| {
                        h_flex().gap(z(SP_3)).items_start().child(div().w(z(SP_5)).flex_none().text_color(p.acc).font_weight(FontWeight::SEMIBOLD).child(format!("{}.", n + 1))).child(div().flex_1().min_w_0().child(plan.text(i, k)))
                    })))
                    .child(where_row)
                    .child(
                        h_flex()
                            .gap(z(SP_2))
                            .child(Button::new("create-go").primary().label(i.t("create-go")).on_click(cx.listener(|this: &mut V, _, _, cx| this.create_confirm(cx))))
                            .child(Button::new("create-edit").ghost().label(i.t("create-edit")).on_click(cx.listener(|this: &mut V, _, _, cx| this.create_edit_idea(cx)))),
                    );
            }
            Stage::Working => {
                col = col.child(div().text_color(p.muted).child(i.t("create-working")));
            }
            Stage::Setup(s) => {
                col = col.child(div().text_color(p.muted).child(format!("{} {}", s.created.plan.name, ""))).child(div().text_size(z(TXT_TITLE)).font_weight(FontWeight::MEDIUM).child(i.t("setup-title")));
                for (n, (id, seen)) in s.states.iter().enumerate() {
                    let id = *id;
                    let done = s.is_done(id);
                    let key = id.key();
                    let ask = !done && (matches!(seen, Some(SetupState::AskUser)) || id == SetupId::Connect);
                    let mut card = v_flex().debug_selector(move || format!("setup-step-{n}")).gap(z(SP_2)).p(z(SP_3)).rounded(z(RAD_MD)).border_1().border_color(if done { p.green } else { p.border }).bg(p.card);
                    card = card.child(div().font_weight(FontWeight::MEDIUM).child(format!("{} {}", if done { "✓" } else { "•" }, i.t(&format!("{key}-{}", if done { "done" } else { "title" })))));
                    if !done {
                        let mut row = h_flex().gap(z(SP_2)).items_center();
                        card = card.child(div().text_color(p.muted).child(i.t(&format!("{key}-body"))));
                        if id.action().is_some() {
                            if s.serve_tab.is_some() && id == SetupId::Serve {
                                row = row.child(div().text_size(z(TXT_SM)).text_color(p.muted).child(i.t("setup-serve-running"))).child(Button::new(eid("setup-stop", n as u64)).small().label(i.t("setup-serve-stop")).on_click(cx.listener(|this: &mut V, _, _, cx| this.setup_stop(cx))));
                            } else {
                                row = row.child(Button::new(eid("setup-act", n as u64)).primary().small().label(i.t(&format!("{key}-button"))).on_click(cx.listener(move |this: &mut V, _, _, cx| this.setup_act(id, cx))));
                            }
                        }
                        if ask {
                            row = row.child(Button::new(eid("setup-ok", n as u64)).small().label(i.t("setup-i-did-it")).on_click(cx.listener(move |this: &mut V, _, _, cx| this.setup_confirm(id, cx))));
                        } else {
                            row = row.child(div().text_size(z(TXT_SM)).text_color(p.muted).child(i.t("setup-waiting")));
                        }
                        card = card.child(row);
                        if id.copy_command().is_some() && shell.board_details() {
                            let copied = s.copied == Some(id);
                            card = card.child(div().id(eid("setup-copy", n as u64)).text_size(z(TXT_SM)).text_color(p.muted).cursor_pointer().hover(move |s| s.text_color(p.text)).child(if copied { i.t("setup-copied") } else { i.t("setup-serve-copy") }).on_click(cx.listener(move |this: &mut V, _, _, cx| this.setup_copy(id, cx))));
                        }
                    }
                    col = col.child(card);
                }
                if s.all_done() {
                    col = col.child(div().text_color(p.green).child(i.t("setup-all-done")));
                }
                col = col.child(h_flex().child(Button::new("create-board").ghost().small().label(i.t("plain-details")).on_click(cx.listener(|this: &mut V, _, _, cx| this.create_open_board(cx)))));
            }
        }
        if let Some(e) = error {
            col = col.child(div().text_color(p.red).child(e.clone()));
        }
        crate::motion::enter(v_flex().flex_1().size_full().items_center().overflow_y_hidden().child(col), stage_id, crate::motion::Kind::Settle, cx)

    }
}
