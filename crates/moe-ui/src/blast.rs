//! The blast radius dialog (card #687): the risk, the files the change reaches and who calls them, drawn from a finished report. The
//! report is worked out by the shell (it reads git and the disk); a click on a node opens that file in the Alterações pane, "audit"
//! puts the audit prompt in the composer.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, WindowExt as _};
use std::rc::Rc;

use gpui::{div, prelude::*, App, Context, FontWeight, Window};
use moe_core::ph;
use moe_i18n::I18n;

use crate::iobox::open_dialog;
use crate::shell::ShellActions;
use crate::theme::{z, Pal};
use crate::theme::{RAD_MD, RAD_SM, SP_1, SP_2, SP_3, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// What a click in the dialog does in the shell: gets the file of a node, or the audit prompt.
pub type Pick = Rc<dyn Fn(String, &mut Window, &mut App)>;

impl Ui {
    /// The dialog for a finished report; a click on a node opens that file in the Alterações pane, "audit" fills the composer.
    pub fn blast_dialog<V: ShellActions>(i: &I18n, report: moe_core::blast_radius::BlastReport, window: &mut Window, cx: &mut Context<V>) {
        let entity = cx.entity();
        let open_file = entity.clone();
        let pick: Pick = Rc::new(move |file, _, cx| {
            open_file.update(cx, |m, cx| {
                m.ui_mut().changes.open = Some(file);
                cx.notify();
            });
        });
        let audit: Pick = Rc::new(move |prompt, window, cx| {
            entity.update(cx, |m, cx| {
                m.fill_composer(prompt, window, cx);
                cx.notify();
            });
        });
        Self::blast_dialog_with(i, report, pick, audit, window, cx);
    }

    /// The dialog itself, with its two actions handed in (the shell's, or a test's).
    pub fn blast_dialog_with(i: &I18n, report: moe_core::blast_radius::BlastReport, pick: Pick, audit: Pick, window: &mut Window, cx: &mut App) {
        use moe_core::blast_radius::{RiskFlag, RiskLevel};

        let title = i.t("br-title");
        let risk_label = match report.risk_level {
            RiskLevel::Low => i.t("br-risk-low"),
            RiskLevel::Medium => i.t("br-risk-med"),
            RiskLevel::High => i.t("br-risk-high"),
        };
        let callers_label = i.ta("br-callers", &[("n", (report.total_callers as u64).into())]);
        let no_callers_lbl = i.t("br-no-callers");
        let audit_lbl = i.t("br-audit");
        let cancel_lbl = i.t("proj-cancel");
        let flag_labels: Vec<(RiskFlag, String)> = [
            (RiskFlag::DependencyChanged, i.t("br-flag-dep")),
            (RiskFlag::MigrationOrSchema, i.t("br-flag-schema")),
            (RiskFlag::AuthOrSecurity, i.t("br-flag-auth")),
            (RiskFlag::EnvOrConfig, i.t("br-flag-env")),
            (RiskFlag::TestsWeakened, i.t("br-flag-tests")),
        ]
        .into_iter()
        .collect();
        open_dialog(window, cx, title, 780., move |_, cx| {
            let p = Pal::of(cx);
            let mono = cx.theme().mono_font_family.clone();
            let (risk_bg, risk_fg) = match report.risk_level {
                RiskLevel::Low => (p.green.opacity(if p.dark { 0.16 } else { 0.12 }), p.green),
                RiskLevel::Medium => (p.amber.opacity(if p.dark { 0.16 } else { 0.12 }), p.amber),
                RiskLevel::High => (p.red.opacity(if p.dark { 0.16 } else { 0.12 }), p.red),
            };
            let flag_name = |f: RiskFlag| -> String {
                flag_labels.iter().find(|(k, _)| *k == f).map_or_default(|(_, s)| s.clone())
            };
            let audit_prompt = report.audit_prompt();
            let audit = audit.clone();
            v_flex()
                .debug_selector(|| "br-root".into())
                .gap(z(SP_3))
                .child(
                    h_flex()
                        .w_full()
                        .gap(z(SP_2))
                        .flex_wrap()
                        .items_center()
                        .child(
                            div()
                                .px(z(SP_2))
                                .py(z(SP_1))
                                .rounded_full()
                                .bg(risk_bg)
                                .text_size(z(TXT_SM))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(risk_fg)
                                .child(risk_label.clone()),
                        )
                        .child(div().text_size(z(TXT_MD)).text_color(p.muted).child(callers_label.clone()))
                        .children(report.summary_flags.iter().map(|&rf| {
                            div()
                                .px(z(SP_2))
                                .py(z(SP_1))
                                .rounded(z(RAD_SM))
                                .border_1()
                                .border_color(p.line)
                                .bg(p.chrome)
                                .text_size(z(TXT_SM))
                                .text_color(p.text)
                                .child(flag_name(rf))
                        })),
                )
                .child(
                    div()
                        .id("br-node-list")
                        .max_h(z(420.))
                        .overflow_y_scroll()
                        .child(
                            v_flex().gap(z(SP_2)).children(report.nodes.iter().enumerate().map(|(idx, node)| {
                                let path_pick = node.path.clone();
                                let e_pick = pick.clone();
                                let syms_text = if node.symbols.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {}", node.symbols.join(", "))
                                };
                                v_flex()
                                    .id(("br-node", idx))
                                    .debug_selector(move || format!("br-node-{idx}"))
                                    .w_full()
                                    .p(z(SP_3))
                                    .gap(z(SP_2))
                                    .rounded(z(RAD_MD))
                                    .bg(p.chrome)
                                    .border_1()
                                    .border_color(p.line)
                                    .cursor_pointer()
                                    .hover(move |st| st.border_color(p.acc.opacity(0.5)))
                                    .on_click(move |_, window, cx| {
                                        let fp = path_pick.clone();
                                        window.close_dialog(cx);
                                        e_pick(fp, window, cx);
                                    })
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .gap(z(SP_2))
                                            .items_center()
                                            .child(div().font_family(mono.clone()).text_size(z(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(format!("{}{}", node.path, syms_text)))
                                            .child(div().flex_1())
                                            .child(div().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.green).child(format!("+{}", node.added)))
                                            .child(div().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.red).child(format!("-{}", node.removed))),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(z(SP_2))
                                            .flex_wrap()
                                            .items_center()
                                            .children(node.risks.iter().map(|&rf| {
                                                div()
                                                    .px(z(SP_2))
                                                    .py(z(SP_1))
                                                    .rounded_full()
                                                    .bg(p.red.opacity(if p.dark { 0.16 } else { 0.10 }))
                                                    .text_size(z(TXT_SM))
                                                    .text_color(p.red)
                                                    .child(flag_name(rf))
                                            }))
                                            .when(node.callers.is_empty(), |d| {
                                                d.child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(no_callers_lbl.clone()))
                                            })
                                            .children(node.callers.iter().map(|c| {
                                                div()
                                                    .px(z(SP_2))
                                                    .py(z(SP_1))
                                                    .rounded(z(RAD_SM))
                                                    .bg(p.fill)
                                                    .font_family(mono.clone())
                                                    .text_size(z(TXT_SM))
                                                    .text_color(p.muted)
                                                    .child(format!("← {c}"))
                                            })),
                                    )
                            })),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(z(SP_2))
                        .child(
                            Button::new("br-close")
                                .outline()
                                .small()
                                .label(cancel_lbl.clone())
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("br-audit")
                                .primary()
                                .small()
                                .icon(Icon::empty().path(ph!("shield")))
                                .label(audit_lbl.clone())
                                .on_click(move |_, window, cx| {
                                    let prompt = audit_prompt.clone();
                                    window.close_dialog(cx);
                                    audit(prompt, window, cx);
                                }),
                        ),
                )
                .into_any_element()
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::TestAppContext;
    use moe_core::blast_radius::{BlastReport, ImpactNode, RiskFlag, RiskLevel};

    use super::*;
    use crate::morph::testkit;

    fn report() -> BlastReport {
        BlastReport {
            nodes: vec![
                ImpactNode { path: "src/a.rs".into(), added: 3, removed: 1, symbols: vec!["f".into()], callers: vec!["src/b.rs".into()], risks: vec![RiskFlag::AuthOrSecurity] },
                ImpactNode { path: "src/c.rs".into(), added: 0, removed: 2, symbols: vec![], callers: vec![], risks: vec![] },
            ],
            total_callers: 1,
            risk_level: RiskLevel::Medium,
            summary_flags: vec![RiskFlag::AuthOrSecurity],
        }
    }

    /// Card #687: the dialog draws in the light and the dark theme, a node hands its file to the shell and closes the dialog.
    #[gpui::test]
    fn the_blast_dialog_draws_in_light_and_dark_and_a_node_picks_its_file(cx: &mut TestAppContext) {
        let vcx = testkit::host(cx, gpui::size(gpui::px(1000.), gpui::px(800.)));
        let i = I18n::new(moe_i18n::Lang::En);
        for mode in ["light", "dark"] {
            vcx.update(|w, cx| crate::theme::apply_theme_with(Some(mode), Some(w), cx));
            let picked = Rc::new(RefCell::new(Vec::<String>::new()));
            let p2 = picked.clone();
            let pick: Pick = Rc::new(move |f, _, _| p2.borrow_mut().push(f));
            let audit: Pick = Rc::new(|_, _, _| {});
            testkit::open(vcx, |w, cx| Ui::blast_dialog_with(&i, report(), pick, audit, w, cx));
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            for sel in ["br-root", "br-node-0", "br-node-1"] {
                assert!(vcx.debug_bounds(sel).is_some(), "{mode}: {sel} draws");
            }
            let at = vcx.debug_bounds("br-node-1").expect("node").center();
            vcx.simulate_click(at, gpui::Modifiers::none());
            vcx.run_until_parked();
            assert_eq!(*picked.borrow(), ["src/c.rs"], "{mode}: the click picks the node's file");
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            assert!(vcx.debug_bounds("br-root").is_none(), "{mode}: and closes the dialog");
        }
    }
}
