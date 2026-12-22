//! The inspector, the Overview at the right of a session (card #702): where the session runs, its context and cost, the connectors, the
//! changes git sees, the artifacts, what the agent reviewed, the Subagentes list and the plugins' sections. `inspector` is `impl Ui`; the
//! shell tells it what it reads (`ShellReads`: the digest, the plugin sections as plain data, git, limits) and what a click does
//! (`ShellActions`), so the screen builds for wasm32 and a remote client draws the same panel.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::component::button::Button;
use gpui::component::{h_flex, v_flex, Sizable as _};
use gpui::{div, img, prelude::*, relative, AnimationExt as _, AnyElement, Context, FontWeight, SharedString};
use moe_core::{ph, Artifact};
use moe_proto::SessionRead;

use crate::artifacts::artifact_icon;
use crate::context_ring::{context_ring, render_limit_rows, session_context_usage};
use crate::kit::{eid, icon, icon_slot, secs_text, tokens_text};
use crate::plugin::color_of;
use crate::shell::{ShellActions, ShellReads};
use crate::status::step_status_icon;
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_LG, GLYPH_MD, RAD_MD, RAD_SM, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, SP_5, SP_6, TXT_BASE, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// The inspector's width.
pub const INSPECTOR_W: f32 = 292.;
const ROW_H: f32 = ROW_LIST;

/// Keys in the shell's open set for the inspector's expandable sections (never a transcript index).
pub const CTX_KEY: usize = usize::MAX - 1;
pub const MCP_KEY: usize = usize::MAX - 2;
pub const MCP_MORE_KEY: usize = usize::MAX - 3;

/// The width the inspector takes in a window `viewport` wide.
pub fn inspector_width(viewport: gpui::Pixels) -> gpui::Pixels {
    z(INSPECTOR_W).min((viewport * 0.28).max(z(180.)))
}

/// What the inspector remembers between frames.
#[derive(Default)]
pub struct InspectorState {
    /// Sessions whose Subagentes list is expanded past `SUBS_SHOWN` rows.
    pub subs_open: HashSet<u64>,
    /// Expanded subagent tool rows (`(session_id, tool_id)`): their steps show.
    pub sub_detail_open: HashSet<(u64, String)>,
}

/// A plugin's section in the inspector, as plain data: what the plugin host holds (`wit_ui::Panel`) is converted by the shell
/// (`ShellReads::inspector_panels`), so this crate never names `moe-plugins` (ADR 0005).
#[derive(Clone, Debug, PartialEq)]
pub struct PluginPanel {
    pub plugin: String,
    pub title: String,
    pub items: Vec<PanelItem>,
    /// What a click on the title sends back to the plugin.
    pub action: Option<String>,
}

/// One row of a plugin's section: a coloured dot and a line, clickable when it carries an action.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelItem {
    pub text: String,
    pub color: crate::plugin::Color,
    pub action: Option<String>,
}

impl Ui {
    // ---- right: Overview ----------------------------------------------------

    pub fn inspector<S: ShellActions + ShellReads>(&self, reads: &S, p: &Pal, viewport: gpui::Pixels, cx: &mut Context<S>) -> AnyElement {
        let Some(s) = reads.current_id().and_then(|id| reads.sessions().get(id)) else { return div().into_any_element() };
        let i = reads.i18n();
        let p = *p;
        let open = reads.inspector_open();
        let w = inspector_width(viewport);
        let u = &s.transcript().usage;
        let section = |title: String| div().px(z(SP_1)).pt(z(SP_4)).pb(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(title);
        let row = |ic: &'static str, text: String| h_flex().h(z(ROW_H)).gap(z(SP_2)).text_size(z(TXT_BASE)).child(icon(ic, 15., p.muted)).child(div().min_w_0().truncate().child(text));
        let (_, ctx_size, ctx_pct) = session_context_usage(s);
        // Review: every diff of the session, per file.
        let digest = reads.digest(s);
        let files = &digest.review_files;
        let (add, rem) = files.iter().fold((0, 0), |acc, f| (acc.0 + f.added, acc.1 + f.removed));
        let children: Vec<&dyn SessionRead> = reads.sessions().children(s.id()).collect();
        let panels = reads.inspector_panels();
        let cost = u.cost.as_ref().map(|(a, c)| if c == "USD" { format!("{}{a:.2}", '$') } else { format!("{a:.2} {c}") });
        let home = reads.home_dir();
        let parent = s.cwd().parent().map_or_default(|p| {
            let s = p.display().to_string();
            if home.is_empty() { s } else { s.replace(&home, "~") }
        });
        let connectors = if s.transcript().mcp.is_empty() { reads.plugin_mcp_names().len() + 1 } else { s.transcript().mcp.len() };
        let attention = s.transcript().mcp.iter().filter(|m| matches!(m.status.as_str(), "failed" | "needs-auth")).count();
        let sid = s.id();
        let (ctx_open, mcp_open) = (reads.is_open(sid, CTX_KEY), reads.is_open(sid, MCP_KEY));
        let changes = reads.git_changes_of(s.cwd());
        let label_row = |t: String| h_flex().h(z(ROW_H)).text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(t);
        let content = v_flex()
            .w(w)
            .min_h_full()
            .flex_none()
            .px(z(SP_4))
            .pt(z(SP_2))
            .debug_selector(|| "insp".into())
            .bg(p.card)
            .border_l_1()
            .border_color(p.line)
            .child(label_row(i.t("env")))
            .child(row(ph!("laptop"), i.t("this-computer")))
            .child(row(ph!("folder-simple"), format!("{} · {parent}", s.folder())))
            .when_some(s.branch_name().map(str::to_string), |d, b| d.child(row(ph!("git-branch"), b)))
            .child(div().h(z(1.)).my(z(SP_3)).bg(p.line))
            .child(
                h_flex()
                    .id("insp-ctx")
                    .debug_selector(|| "insp-ctx".into())
                    .h(z(ROW_MAIN))
                    .px(z(SP_1))
                    .gap(z(SP_3))
                    .text_size(z(TXT_BASE))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, CTX_KEY, cx)))
                    .child(i.t("context-title"))
                    .child(icon(if ctx_open { ph!("caret-down") } else { ph!("caret-right") }, 14., p.subtle))
                    .child(div().flex_1())
                    .child(div().text_color(p.muted).child(if ctx_size > 0 { format!("{:.0}%", ctx_pct * 100.) } else { "—".into() }))
                    .child(context_ring(ctx_pct, &p)),
            )
            .child(
                h_flex()
                    .px(z(SP_1))
                    .pb(z(SP_1))
                    .gap(z(SP_2))
                    .text_size(z(TXT_MD))
                    .text_color(p.subtle)
                    .child(
                        [cost, Some(format!("{} {}", tokens_text(u.tokens), i.t("st-tokens"))), Some(i.ta("st-turns", &[("n", u.turns.into())])), Some(secs_text(u.agent_secs + reads.turn_secs(s)))]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · "),
                    ),
            )
            .when(ctx_open, |d| d.child(self.context_breakdown(reads, s, &p)))
            .when_some(reads.idle_compact_row(s), |d, (lbl, val, accent)| {
                d.child(
                    h_flex()
                        .px(z(SP_1))
                        .pt(z(SP_1))
                        .gap(z(SP_2))
                        .text_size(z(TXT_SM))
                        .child(div().flex_1().min_w_0().truncate().text_color(p.subtle).child(lbl))
                        .child(div().text_color(if accent { p.acc } else { p.muted }).child(val)),
                )
            })
            .when_some(reads.limit_rows().filter(|rows| !rows.is_empty()), |d, rows| {
                d.child(div().h(z(1.)).my(z(SP_3)).bg(p.line))
                    .child(label_row(i.t("limits-title")))
                    .child(render_limit_rows(&rows, &p))
            })
            .child(div().h(z(1.)).my(z(SP_3)).bg(p.line))
            .child(
                h_flex()
                    .id("insp-mcp")
                    .debug_selector(|| "insp-mcp".into())
                    .h(z(ROW_MAIN))
                    .px(z(SP_1))
                    .gap(z(SP_3))
                    .text_size(z(TXT_BASE))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, MCP_KEY, cx)))
                    .child(i.t("connectors"))
                    .child(icon(if mcp_open { ph!("caret-down") } else { ph!("caret-right") }, 14., p.subtle))
                    .child(div().flex_1())
                    .child(div().text_color(if attention > 0 { p.amber } else { p.muted }).child(if attention > 0 { i.ta("connectors-attention", &[("n", attention.into())]) } else { i.ta("connectors-n", &[("n", connectors.into())]) })),
            )
            .when(mcp_open, |d| d.child(self.connectors_list(reads, s, &p, cx)))
            .when_some(changes, |d, (add, del, n)| {
                d.child(div().h(z(1.)).my(z(SP_3)).bg(p.line)).child(label_row(i.t("changes"))).child(
                    h_flex()
                        .h(z(40.))
                        .px(z(SP_1))
                        .gap(z(SP_3))
                        .text_size(z(TXT_BASE))
                        .child(icon(ph!("file-text"), 18., p.muted))
                        .child(div().text_color(p.green).child(format!("+{add}")))
                        .child(div().text_color(p.red).child(format!("−{del}")))
                        .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(i.ta("files-n", &[("n", n.into())]))),
                )
                .when(n > 0, |d| {
                    d.child(div().debug_selector(|| "insp-commit".into()).px(z(SP_1)).pt(z(SP_1)).child(Button::new("commit").small().w_full().label(i.t("commit-changes")).on_click(cx.listener(|this, _, _, cx| this.commit_changes(cx)))))
                })
            })
            .when(!s.transcript().artifacts.is_empty(), |d| {
                let mut latest: Vec<&Artifact> = vec![];
                for a in s.transcript().artifacts.iter().rev() {
                    if !latest.iter().any(|x| x.id == a.id) {
                        latest.push(a);
                    }
                }
                d.child(div().h(z(1.)).my(z(SP_3)).bg(p.line)).child(section(i.ta("artifacts-n", &[("n", latest.len().into())]))).children(latest.into_iter().map(|a| {
                    let (sid, id) = (s.id(), a.id.clone());
                    h_flex()
                        .id(SharedString::from(format!("insp-art-{}", a.id)))
                        .debug_selector({
                            let aid = a.id.clone();
                            move || format!("insp-art-{aid}")
                        })
                        .h(z(ROW_MAIN))
                        .px(z(SP_1))
                        .gap(z(SP_3))
                        .rounded(z(RAD_MD))
                        .cursor_pointer()
                        .text_size(z(TXT_BASE))
                        .hover(move |st| st.bg(p.hover))
                        .child(icon(artifact_icon(&a.kind), 18., p.muted))
                        .child(div().min_w_0().truncate().child(a.title.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_artifact(sid, id.clone(), None, cx);
                        }))
                }))
            })
            .when(!files.is_empty(), |d| {
                d.child(div().h(z(1.)).my(z(SP_2)).bg(p.line)).child(
                    h_flex()
                        .debug_selector(|| "insp-review".into())
                        .h(z(ROW_LIST))
                        .px(z(SP_1))
                        .gap(z(SP_3))
                        .text_size(z(TXT_BASE))
                        .child(icon(ph!("file-text"), 16., p.muted))
                        .child(i.t("review"))
                        .child(div().text_color(p.green).child(format!("+{add}")))
                        .child(div().text_color(p.red).child(format!("−{rem}"))),
                )
                .children(files.iter().take(12).map(|moe_proto::ReviewFile { path: f, added: a, removed: r }| {
                    h_flex()
                        .h(z(GLYPH_LG))
                        .pl(z(SP_6))
                        .pr(z(SP_1))
                        .gap(z(SP_2))
                        .text_size(z(TXT_MD))
                        .text_color(p.muted)
                        .child(div().flex_1().min_w_0().truncate().child(f.clone()))
                        .child(div().text_color(p.green).child(format!("+{a}")))
                        .child(div().text_color(p.red).child(format!("−{r}")))
                }))
            })
            ;
        let mut content = content;
        let digest = reads.digest(s);
        let own: Vec<&moe_core::Tool> = digest.agent_tools.iter().map(|t| &t.tool).collect();
        if !children.is_empty() || !own.is_empty() {
            use crate::tasks::{SubEntry, SubKey, fold_subs};
            let child_ids = Arc::new(children.iter().map(|c| c.id()).collect::<Vec<_>>());
            let mut entries: Vec<SubEntry> = own
                .iter()
                .rev()
                .map(|t| SubEntry { key: SubKey::Own(t.id.clone()), running: s.running() && matches!(t.status, moe_core::ToolStatus::Running | moe_core::ToolStatus::Pending), at: s.last_activity() })
                .collect();
            entries.extend(children.iter().map(|c| SubEntry { key: SubKey::Session(c.id()), running: c.working(), at: c.last_activity() }));
            let total = entries.len();
            let open = self.inspector.subs_open.contains(&s.id());
            let (rows, hidden) = fold_subs(entries, open);
            content = content.child(div().h(z(1.)).my(z(SP_2)).bg(p.line)).child(section(i.ta("subagents", &[("n", total.into())])));
            for r in rows {
                content = match r.key {
                    SubKey::Session(id) => match children.iter().find(|c| c.id() == id) {
                        Some(c) => content.child(self.session_row_compact(reads, *c, 4., &child_ids, p, cx)),
                        None => content,
                    },
                    SubKey::Own(tid) => {
                        let Some(t) = own.iter().find(|t| t.id == tid) else { continue };
                        let has_steps = !t.subagent_steps.is_empty();
                        let expanded = has_steps && self.inspector.sub_detail_open.contains(&(s.id(), tid.clone()));
                        let tid_hash = {
                            use std::hash::{Hash, Hasher};
                            let mut h = std::collections::hash_map::DefaultHasher::new();
                            (s.id(), &tid).hash(&mut h);
                            h.finish()
                        };
                        let dot = div().size(z(SP_1)).flex_none().rounded_full().bg(if r.running { p.acc } else if t.status == moe_core::ToolStatus::Failed { p.red } else { p.green });
                        let dot = if r.running {
                            dot.with_animation(eid("subpulse", tid_hash), crate::sidebar_list::pulse_animation(), gpui::Styled::opacity).into_any_element()
                        } else {
                            dot.into_any_element()
                        };
                        let tid_click = tid.clone();
                        let base_dir = format!("{}/", s.cwd().display());
                        let mut block = v_flex().w_full().child(
                            h_flex()
                                .id(eid("subown", tid_hash))
                        .debug_selector({
                            let tid = tid.clone();
                            move || format!("insp-subown-{tid}")
                        })
                                .w_full()
                                .h(z(ROW_H))
                                .pl(z(SP_1))
                                .pr(z(SP_2))
                                .gap(z(SP_2))
                                .rounded(z(RAD_SM))
                                .text_size(z(TXT_BASE))
                                .text_color(p.muted)
                                .when(has_steps, |d| d.cursor_pointer().hover(move |st| st.bg(p.hover).text_color(p.text)))
                                .child(icon_slot(img(format!("agents/{}.svg", s.agent_code())).size(z(SP_4))))
                                .child(div().flex_1().min_w_0().truncate().child(t.title.trim_start_matches("Agent: ").to_string()))
                                .when_some(t.activity.as_ref().filter(|_| r.running), |d, (l, n)| d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(format!("{l} · {n}"))))
                                .when(!r.running && has_steps, |d| d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(t.subagent_steps.len().to_string())))
                                .when(has_steps, |d| d.child(icon(if expanded { ph!("caret-down") } else { ph!("caret-right") }, 11., p.subtle)))
                                .child(dot)
                                .when(has_steps, |d| {
                                    d.on_click(cx.listener(move |this, _, _, cx| {
                                        let key = (sid, tid_click.clone());
                                        if !this.ui_mut().inspector.sub_detail_open.remove(&key) {
                                            this.ui_mut().inspector.sub_detail_open.insert(key);
                                        }
                                        cx.notify();
                                    }))
                                }),
                        );
                        if expanded {
                            block = block.child(
                                v_flex()
                                    .w_full()
                                    .pl(z(SP_5))
                                    .pr(z(SP_2))
                                    .pb(z(SP_2))
                                    .gap(z(SP_1))
                                    .children(t.subagent_steps.iter().enumerate().map(|(si, st)| {
                                        let st_ic = step_status_icon(eid("isubsp", tid_hash.wrapping_add(si as u64)), 10., st, &p);
                                        h_flex()
                                            .w_full()
                                            .min_w_0()
                                            .gap(z(SP_2))
                                            .items_center()
                                            .text_size(z(TXT_SM))
                                            .child(st_ic)
                                            .child(div().flex_none().text_color(if st.failed { p.red } else { p.text }).child(st.name.clone()))
                                            .when_some(st.detail.as_ref(), |row, det| {
                                                row.child(div().flex_1().min_w_0().truncate().text_color(p.subtle).child(det.replace(&base_dir, "")))
                                            })
                                    })),
                            );
                        }
                        content.child(block)
                    }
                };
            }
            if total > crate::tasks::SUBS_SHOWN {
                let sid = s.id();
                let label = if open { i.t("subagents-less") } else { i.ta("subagents-more", &[("n", hidden.into())]) };
                content = content.child(
                    h_flex()
                        .id(eid("subs-more", sid))
                        .debug_selector(|| "insp-subs-more".into())
                        .w_full()
                        .h(z(ROW_H))
                        .pl(z(SP_5))
                        .text_size(z(TXT_BASE))
                        .text_color(p.subtle)
                        .cursor_pointer()
                        .hover(move |st| st.text_color(p.text))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.ui_mut().inspector.subs_open.remove(&sid) {
                                this.ui_mut().inspector.subs_open.insert(sid);
                            }
                            cx.notify();
                        })),
                );
            }
        }
                for panel in panels {
            let plugin = panel.plugin.clone();
            let is_busy = reads.plugin_is_busy(&plugin);
            content = content.child({
                let action = panel.action.clone();
                let plugin2 = plugin.clone();
                v_flex()
                    .child(div().h(z(1.)).my(z(SP_2)).bg(p.line))
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("panel-{plugin}")))
                            .debug_selector({
                                let plugin = plugin.clone();
                                move || format!("insp-panel-{plugin}")
                            })
                            .px(z(SP_1))
                            .pt(z(SP_2))
                            .pb(z(SP_2))
                            .gap(z(SP_2))
                            .items_center()
                            .text_size(z(TXT_MD))
                            .text_color(p.subtle)
                            .when(action.is_some(), |d| d.cursor_pointer().hover(move |st| st.text_color(p.text)))
                            .child(panel.title.clone())
                            .when(is_busy, |d| d.child(crate::spinner::ispinner(SharedString::from(format!("insp-pl-sp-{plugin}")), 12., p.muted)))
                            .on_click(cx.listener(move |this, _, _, _| {
                                if let Some(a) = &action {
                                    this.plugin_action(&plugin2, a.clone());
                                }
                            })),
                    )
                    .children({
                        let mut rows = vec![];
                        for (n, it) in panel.items.into_iter().enumerate() {
                        let plugin = plugin.clone();
                        let act = it.action.clone();
                        rows.push(h_flex()
                            .id(SharedString::from(format!("panel-{plugin}-{n}")))
                            .debug_selector({
                                let plugin = plugin.clone();
                                move || format!("insp-panel-{plugin}-{n}")
                            })
                            .h(z(GLYPH_LG))
                            .px(z(SP_1))
                            .gap(z(SP_2))
                            .text_size(z(TXT_MD))
                            .text_color(p.muted)
                            .when(act.is_some(), |d| d.cursor_pointer().hover(move |st| st.text_color(p.text)))
                            .child(div().size(z(SP_2)).flex_none().rounded_full().bg(color_of(&p, it.color)))
                            .child(div().truncate().child(it.text))
                            .on_click(cx.listener(move |this, _, _, _| {
                                if let Some(a) = &act {
                                    this.plugin_action(&plugin, a.clone());
                                }
                            })));
                        }
                        rows
                    })
            });
        }
        div()
            .flex_none()
            .h_full()
            .overflow_hidden()
            .flex()
            .justify_end()
            .debug_selector(|| "insp-box".into())
            .child(div().id("inspector").h_full().overflow_y_scroll().child(content))
            .with_animation(eid("inspector", reads.inspector_anim()), crate::motion::timed(crate::motion::PANEL), move |el, v| {
                let t = if open { v } else { 1. - v };
                el.w(w * t).opacity(t)
            })
            .into_any_element()
    }

    // ---- chat ------------------------------------------------------------

    /// Contexto, expanded: what fills the window, by category (Claude's /context).
    fn context_breakdown(&self, reads: &impl ShellReads, s: &dyn SessionRead, p: &Pal) -> AnyElement {
        let i = reads.i18n();
        let p = *p;
        let Some(c) = &s.transcript().context else {
            return div().px(z(SP_1)).pb(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(i.t("ctx-after-turn")).into_any_element();
        };
        let max = c.max.max(1) as f64;
        let color = |name: &str| match name {
            "Messages" => p.acc,
            "MCP tools" => gpui::hsla(0.06, 0.75, 0.55, 1.),
            "System tools" => p.green,
            "Skills" => p.amber,
            _ => p.subtle,
        };
        let mut bar = h_flex().w_full().h(z(SP_2)).rounded_full().bg(p.fill).overflow_hidden().debug_selector(|| "insp-ctx-bar".into());
        for (name, tokens, kind) in &c.categories {
            if kind == "used" && *tokens > 0 {
                bar = bar.child(div().h_full().w(relative((*tokens as f64 / max) as f32)).bg(color(name)));
            }
        }
        let mut rows = v_flex().gap(z(SP_1)).pt(z(SP_2));
        for (name, tokens, kind) in &c.categories {
            let pct = if kind == "deferred" { "—".to_string() } else { format!("{:.1}%", *tokens as f64 / max * 100.) };
            rows = rows.child(
                h_flex()
                    .gap(z(SP_2))
                    .text_size(z(TXT_MD))
                    .child(div().size(z(SP_2)).rounded(z(2.)).flex_none().bg(if kind == "free" { p.fill } else { color(name) }))
                    .child(div().flex_1().min_w_0().truncate().text_color(p.muted).child(i.t_or(&format!("ctx-{}", name.to_lowercase().replace([' ', '(', ')'], "-").trim_end_matches('-')), name)))
                    .child(div().text_color(p.subtle).child(tokens_text(*tokens)))
                    .child(div().w(z(44.)).text_right().text_color(p.subtle).child(pct)),
            );
        }
        v_flex()
            .px(z(SP_1))
            .pb(z(SP_2))
            .gap(z(SP_2))
            .child(h_flex().text_size(z(TXT_MD)).child(div().flex_1().text_color(p.text).child(i.ta("ctx-used", &[("pct", format!("{:.0}", c.total as f64 / max * 100.).into())]))).child(div().text_color(p.subtle).child(format!("{} / {}", tokens_text(c.total), tokens_text(c.max)))))
            .child(bar)
            .child(rows)
            .into_any_element()
    }

    /// Conectores, expanded: the agent's MCP servers with their state.
    fn connectors_list<S: ShellActions + ShellReads>(&self, reads: &S, s: &dyn SessionRead, p: &Pal, cx: &mut Context<S>) -> AnyElement {
        let i = reads.i18n();
        let p = *p;
        let sid = s.id();
        let servers: Vec<moe_core::McpServer> = if s.transcript().mcp.is_empty() {
            let mut v: Vec<moe_core::McpServer> = reads.plugin_mcp_names().into_iter().map(|n| moe_core::McpServer { name: n, status: "pending".into(), error: None }).collect();
            v.push(moe_core::McpServer { name: "moe".into(), status: "pending".into(), error: None });
            v
        } else {
            s.transcript().mcp.clone()
        };
        let more = reads.is_open(sid, MCP_MORE_KEY);
        let n = servers.len();
        let mut list = v_flex().gap(z(SP_1)).pb(z(SP_1));
        for m in servers.iter().take(if more { usize::MAX } else { 6 }) {
            // "plugin:linear:linear" → "linear"
            let name = m.name.rsplit(':').next().unwrap_or(&m.name).to_string();
            let (dot, label) = match m.status.as_str() {
                "connected" => (p.green, String::new()),
                "needs-auth" => (p.amber, i.t("mcp-needs-auth")),
                "failed" => (p.red, i.t("mcp-failed")),
                "disabled" => (p.subtle, i.t("mcp-disabled")),
                _ => (p.subtle, i.t("mcp-pending")),
            };
            let err = m.error.clone();
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("mcp-{}", m.name)))
                    .debug_selector({
                        let n = m.name.clone();
                        move || format!("insp-mcp-{n}")
                    })
                    .h(z(ROW_LIST))
                    .px(z(SP_1))
                    .gap(z(SP_3))
                    .rounded(z(RAD_SM))
                    .text_size(z(TXT_BASE))
                    .child(div().size(z(GLYPH_MD)).rounded(z(RAD_SM)).bg(p.fill).flex().items_center().justify_center().text_size(z(TXT_SM)).text_color(p.muted).child(name.chars().next().map_or_default(|c| c.to_uppercase().to_string())))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .when(!label.is_empty(), |d| d.child(div().text_size(z(TXT_SM)).text_color(dot).child(label)))
                    .child(div().size(z(SP_2)).rounded_full().bg(dot))
                    .when_some(err, |d, e| d.tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(e.clone()).build(window, cx))),
            );
        }
        if n > 6 {
            list = list.child(
                div()
                    .id("mcp-more")
                    .debug_selector(|| "insp-mcp-more".into())
                    .px(z(SP_1))
                    .py(z(SP_1))
                    .text_size(z(TXT_MD))
                    .text_color(p.subtle)
                    .cursor_pointer()
                    .hover(move |st| st.text_color(p.text))
                    .child(i.t(if more { "show-less" } else { "show-more" }))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, MCP_MORE_KEY, cx))),
            );
        }
        list.into_any_element()
    }
}
