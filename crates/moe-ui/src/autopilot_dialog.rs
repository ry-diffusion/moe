//! The Autopilot settings dialog (card #701): Autopilot, the consequence gate and the agent council (ADR 0029) in one place. Settings stay
//! per project (the gate is global, as before); every switch writes the same keys the old toolbar pills did, through
//! [`ShellActions::set_setting`]. What the dialog shows comes from [`ShellReads::autopilot_model`] as plain data.

use std::path::{Path, PathBuf};

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::switch::Switch;
use gpui::component::{h_flex, v_flex, Disableable as _, Sizable as _};
use gpui::{div, prelude::*, App, Context, Entity, FontWeight, IntoElement, Render, SharedString, Window};
use moe_proto::Command;

use crate::menu::{MoeDropdown as _};
use crate::board::fill_menu;
use crate::board_view::Picker;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{LEAD_SM, SP_1, SP_2, SP_3, SP_4, TXT_BASE, TXT_MD, TXT_SM};

/// Key of the toolbar button the dialog morphs out of (`crate::morph::tracker`).
pub const TRIGGER: &str = "autopilot-button";

/// One seat of the council: the role's name, the settings key (`council_<role>`), and the engine and model it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CouncilSeat {
    pub role: &'static str,
    pub role_name: String,
    pub label: String,
}

/// One decision of the council, as the dialog lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CouncilDecisionView {
    pub id: i64,
    /// The card it is about, as it is written.
    pub code: String,
    pub choice: String,
    pub overturned: bool,
}

/// What the dialog shows for `project`.
pub struct AutopilotModel {
    pub auto_on: bool,
    pub gate_on: bool,
    pub fsd_on: bool,
    pub seats: Vec<CouncilSeat>,
    pub decisions: Vec<CouncilDecisionView>,
}

pub struct AutopilotDialog<V: ShellReads + ShellActions> {
    main: Entity<V>,
    project: PathBuf,
    _sub: gpui::Subscription,
}

/// Opens the dialog for `project`. The title comes from the caller: the shell is being updated when its button asks, and cannot be read.
pub fn open<V: ShellReads + ShellActions>(window: &mut Window, cx: &mut App, main: Entity<V>, project: &Path, title: String) {
    let project = project.to_path_buf();
    let view = cx.new(|cx| AutopilotDialog { _sub: cx.observe(&main, |_, _, cx| cx.notify()), main, project });
    tracing::info!("autopilot settings opened");
    let bg = Pal::of(cx).content;
    crate::morph::open(window, cx, TRIGGER, crate::morph::Kind::Panel { bg }, move |d, _, _, probe| d.bg(bg).title(probe.title(title.clone())).w(z(560.)).child(view.clone()));
}

fn row(p: &Pal, sel: &'static str, title: String, desc: String, switch: Switch) -> gpui::Div {
    h_flex()
        .w_full()
        .gap(z(SP_4))
        .items_start()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(z(SP_1))
                .child(div().text_size(z(TXT_BASE)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
                .child(div().text_size(z(TXT_MD)).line_height(z(LEAD_SM)).text_color(p.muted).child(desc)),
        )
        .child(div().debug_selector(move || sel.into()).pt(z(SP_1)).flex_none().child(switch))
}

impl<V: ShellReads + ShellActions> Render for AutopilotDialog<V> {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let (main, project) = (self.main.clone(), self.project.clone());
        let m = main.read(cx);
        let i = m.i18n();
        let model = m.autopilot_model(&project);
        let (t_auto, t_gate, t_council) = (i.t("autopilot-section-autopilot"), i.t("autopilot-section-gate"), i.t("autopilot-section-council"));
        let (d_auto, d_gate, d_council) = (i.t("autopilot-tip"), i.t("consequences-gate-tip"), i.t("fsd-tip"));
        let (t_members, t_head, t_none, t_undo) = (i.t("council-members"), i.t("council-decisions"), i.t("council-empty"), i.t("council-overturn"));

        let (m_a, p_a) = (main.clone(), project.clone());
        let auto_row = row(&p, "ap-dlg-autopilot", t_auto, d_auto, Switch::new("ap-dlg-autopilot").checked(model.auto_on).on_click(move |checked: &bool, _, cx| {
            let cmd = Command::SetAutopilot { project: p_a.display().to_string(), on: *checked };
            m_a.update(cx, |this, cx| this.set_setting(cmd, cx));
        }));
        let m_g = main.clone();
        let gate_row = row(&p, "ap-dlg-gate", t_gate, d_gate, Switch::new("ap-dlg-gate").checked(model.gate_on).on_click(move |checked: &bool, _, cx| {
            let cmd = Command::SetGate { on: *checked };
            m_g.update(cx, |this, cx| this.set_setting(cmd, cx));
        }));
        let (m_c, p_c) = (main.clone(), project.clone());
        let council_row = row(&p, "ap-dlg-council", t_council, d_council, Switch::new("ap-dlg-council").checked(model.fsd_on).on_click(move |checked: &bool, _, cx| {
            let cmd = Command::SetFsd { project: p_c.display().to_string(), on: *checked };
            m_c.update(cx, |this, cx| this.set_setting(cmd, cx));
        }));

        // Who sits on the council, per role; the menu reads the models when it opens (it looks up the CLIs).
        let members = model.seats.iter().map(|seat| {
            let (e, proj, role) = (main.clone(), project.clone(), seat.role);
            let id = SharedString::from(format!("ap-dlg-member-council_{role}"));
            h_flex().w_full().justify_between().items_center().child(div().text_size(z(TXT_MD)).text_color(p.text).child(seat.role_name.clone())).child(Button::new(id).outline().small().label(seat.label.clone()).moe_dropdown(move |menu, _, cx| {
                let entries = e.read(cx).board_picker_entries(&proj, Picker::Council(role));
                fill_menu(menu.min_w(z(220.)), &e, &proj, entries)
            }))
        });

        let recent = model.decisions.iter().take(8).map(|d| {
            let (e, id) = (main.clone(), d.id);
            let text = format!("{} {}{}", d.code, if d.overturned { "↩ " } else { "" }, d.choice.chars().take(70).collect::<String>());
            h_flex()
                .w_full()
                .gap(z(SP_2))
                .items_center()
                .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(if d.overturned { p.subtle } else { p.text }).child(text))
                .child(Button::new(("ap-dlg-undo", id as u64)).ghost().xsmall().label(t_undo.clone()).disabled(d.overturned).on_click(move |_, _, cx| e.update(cx, |this, cx| this.council_overturn_decision(id, cx))))
        });
        let section = |label: String| div().pt(z(SP_1)).text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).text_color(p.subtle).child(label);

        v_flex()
            .gap(z(SP_4))
            .child(auto_row)
            .child(gate_row)
            .child(council_row)
            .child(
                v_flex()
                    .gap(z(SP_2))
                    .pl(z(SP_3))
                    .border_l_1()
                    .border_color(p.line)
                    .child(section(t_members))
                    .children(members)
                    .child(section(t_head))
                    .when(model.decisions.is_empty(), |d| d.child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(t_none.clone())))
                    .children(recent),
            )
            .into_any_element()
    }
}
