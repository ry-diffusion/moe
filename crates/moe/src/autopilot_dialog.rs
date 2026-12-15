//! The Autopilot settings dialog: Autopilot, the consequence gate and the agent council
//! (ADR 0029) in one place. Settings stay per project (the gate is global, as before); every
//! switch writes the same keys the old toolbar pills did.

use std::path::{Path, PathBuf};

use gpui::{Context, Entity, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*};
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::Disableable as _;
use gpui::component::menu::DropdownMenu as _;
use gpui::component::switch::Switch;
use gpui::component::{Sizable as _, h_flex, v_flex};
use moe_acp::AgentKind;
use moe_proto::Command;

use crate::app::Moe;
use crate::board_view::{ModelClick, PickSpec, pick_menu};
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, TXT_SM, TXT_MD, TXT_BASE, LEAD_SM};

pub(crate) struct AutopilotDialog {
    main: Entity<Moe>,
    project: PathBuf,
    _sub: gpui::Subscription,
}

/// Key of the toolbar button the dialog morphs out of (`crate::view::morph::tracker`).
pub(crate) const TRIGGER: &str = "autopilot-button";

/// Opens the dialog for `project`.
pub(crate) fn open(window: &mut Window, cx: &mut gpui::App, main: Entity<Moe>, project: &Path) {
    let title = main.read(cx).i18n.t("autopilot-settings-title");
    let project = project.to_path_buf();
    let view = cx.new(|cx| AutopilotDialog { _sub: cx.observe(&main, |_, _, cx| cx.notify()), main, project });
    tracing::info!("autopilot settings opened");
    let bg = Pal::of(cx).content;
    crate::view::morph::open(window, cx, TRIGGER, crate::view::morph::Kind::Panel { bg }, move |d, _, _, probe| {
        d.bg(bg).title(probe.title(title.clone())).w(z(560.)).child(view.clone())
    });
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

impl Render for AutopilotDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let (main, project) = (self.main.clone(), self.project.clone());
        let m = main.read(cx);
        let i = &m.i18n;
        let has_orch = m.coordinator(&project).is_some();
        let auto_on = moe_host::orchestra::autopilot_enabled(&project, has_orch);
        let gate_on = moe_host::orchestra::gate_enabled();
        let fsd_on = moe_host::orchestra::fsd_enabled(&project, has_orch);
        let decisions = m.council_decisions(&project.display().to_string());
        let (t_auto, t_gate, t_council) = (i.t("autopilot-section-autopilot"), i.t("autopilot-section-gate"), i.t("autopilot-section-council"));
        let (d_auto, d_gate, d_council) = (i.t("autopilot-tip"), i.t("consequences-gate-tip"), i.t("fsd-tip"));
        let (t_members, t_auto_pick, t_head, t_none, t_undo) = (i.t("council-members"), i.t("orch-reviewers-auto"), i.t("council-decisions"), i.t("council-empty"), i.t("council-overturn"));
        let roles: Vec<String> = moe_core::council::ROLES.iter().map(|r| i.t(&format!("council-role-{r}"))).collect();

        let (m_a, p_a) = (main.clone(), project.clone());
        let auto_row = row(&p, "ap-dlg-autopilot", t_auto, d_auto, Switch::new("ap-dlg-autopilot").checked(auto_on).on_click(move |checked: &bool, _, cx| {
            let cmd = Command::SetAutopilot { project: p_a.display().to_string(), on: *checked };
            m_a.update(cx, |this, cx| this.set_setting_via_client(cmd, cx));
        }));
        let m_g = main.clone();
        let gate_row = row(&p, "ap-dlg-gate", t_gate, d_gate, Switch::new("ap-dlg-gate").checked(gate_on).on_click(move |checked: &bool, _, cx| {
            let cmd = Command::SetGate { on: *checked };
            m_g.update(cx, |this, cx| this.set_setting_via_client(cmd, cx));
        }));
        let (m_c, p_c) = (main.clone(), project.clone());
        let council_row = row(&p, "ap-dlg-council", t_council, d_council, Switch::new("ap-dlg-council").checked(fsd_on).on_click(move |checked: &bool, _, cx| {
            let cmd = Command::SetFsd { project: p_c.display().to_string(), on: *checked };
            m_c.update(cx, |this, cx| this.set_setting_via_client(cmd, cx));
        }));

        // Who sits on the council, per role; read when the menu opens (it looks up the CLIs).
        let members = moe_host::orchestra::council_roster(&project).into_iter().zip(roles).map(|(member, role_name)| {
            let engine = match member.engine {
                moe_core::council::Engine::Claude => AgentKind::Claude,
                moe_core::council::Engine::Codex => AgentKind::Codex,
            };
            let key = format!("council_{}", member.role);
            let cur = moe_host::orchestra::project_pick(&project, &format!("{key}_agent")).as_deref().and_then(AgentKind::from_code);
            let model = (!member.model.is_empty()).then(|| member.model.clone());
            let label = match &model {
                Some(md) => format!("{engine_name} · {md}", engine_name = engine.name()),
                None => engine.name().to_string(),
            };
            let (e, proj, auto, id) = (main.clone(), project.clone(), t_auto_pick.clone(), SharedString::from(format!("ap-dlg-member-{key}")));
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(div().text_size(z(TXT_MD)).text_color(p.text).child(role_name))
                .child(Button::new(id).outline().small().label(label).dropdown_menu(move |menu, _, cx| {
                    let models = e.read(cx).models_for(engine);
                    pick_menu(menu.min_w(z(220.)), &e, &proj, PickSpec::new(&key, &[AgentKind::Claude, AgentKind::Codex], cur, (engine, model.clone()), models).auto(auto.clone()).click(ModelClick::PinEngine))
                }))
        });

        let recent = decisions.iter().take(8).map(|d| {
            let (e, id) = (main.clone(), d.id);
            let text = format!("#{} {}{}", d.card_id, if d.overturned { "↩ " } else { "" }, d.choice.chars().take(70).collect::<String>());
            h_flex()
                .w_full()
                .gap(z(SP_2))
                .items_center()
                .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(if d.overturned { p.subtle } else { p.text }).child(text))
                .child(
                    Button::new(("ap-dlg-undo", id as u64))
                        .ghost()
                        .xsmall()
                        .label(t_undo.clone())
                        .disabled(d.overturned)
                        .on_click(move |_, _, cx| e.update(cx, |this, cx| this.overturn_via_client(id, cx))),
                )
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
                    .when(decisions.is_empty(), |d| d.child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(t_none.clone())))
                    .children(recent),
            )
            .into_any_element()
    }
}
