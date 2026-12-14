use std::path::PathBuf;

use gpui::{Context, FontWeight, IntoElement, div};
use gpui::component::WindowExt as _;
use gpui::component::button::Button;
use gpui::component::{Icon, h_flex, v_flex};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, RAD_SM, RAD_MD, TXT_SM, TXT_MD};
use super::changes::git_out;
use super::*;

impl Moe {
    pub fn open_blast_radius(&mut self, cwd: PathBuf, files: Vec<(String, u64, u64)>, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.blast_busy {
            return;
        }
        self.panels.blast_busy = true;
        let wh = window.window_handle();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_executor()
                .spawn(async move {
                    let mut diff = git_out(&cwd, &["diff", "HEAD"]);
                    // `git diff HEAD` skips untracked files: add them as all-added diffs.
                    for f in git_out(&cwd, &["ls-files", "--others", "--exclude-standard"]).lines() {
                        diff.push_str(&git_out(&cwd, &["diff", "--no-index", "--", "/dev/null", f]));
                    }
                    moe_core::blast_radius::analyze_blast_radius(&cwd, &files, &diff)
                })
                .await;
            let _ = wh.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.panels.blast_busy = false;
                    this.render_blast_radius_dialog(report, window, cx);
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn render_blast_radius_dialog(&mut self, report: moe_core::blast_radius::BlastReport, window: &mut Window, cx: &mut Context<Self>) {
        use moe_core::blast_radius::{RiskFlag, RiskLevel};

        let i = &self.i18n;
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
        let entity = cx.entity();
        crate::view::open_dialog(window, cx, title, 780., move |_, cx| {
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
            let e_audit = entity.clone();
            let audit_prompt = report.audit_prompt();
            v_flex()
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
                                let e_pick = entity.clone();
                                let syms_text = if node.symbols.is_empty() {
                                    String::new()
                                } else {
                                    format!(" · {}", node.symbols.join(", "))
                                };
                                v_flex()
                                    .id(("br-node", idx))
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
                                        e_pick.update(cx, |m, cx| {
                                            m.panels.change_open = Some(fp);
                                            cx.notify();
                                        });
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
                                    e_audit.update(cx, |m, cx| {
                                        m.composer.update(cx, |st, cx| {
                                            st.set_value(prompt, window, cx);
                                            st.focus(window, cx);
                                        });
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .into_any_element()
        });
    }
}
