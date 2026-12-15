
use gpui::{
    AnyElement, Context, ExternalPaths, IntoElement, div,
    img};
use gpui::component::button::Button;
use gpui::component::input::{self, Textarea};
use gpui::component::menu::PopupMenuItem;
use gpui::component::{h_flex, v_flex};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, RAD_SM, RAD_MD, RAD_LG, ROW_LIST, TXT_MD, TXT_BASE, GLYPH_MD, GLYPH_LG};
use super::*;

impl Moe {
    /// The model picker: engine (before the first turn), model and effort in one menu.
    fn model_picker(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let i = &self.i18n;
        let entity = cx.entity();
        let (agent, models, model, effort, locked) = match self.current() {
            Some(s) => {
                let agent = Self::agent_of(s);
                let models = if moe_host::session::is_placeholder_models(s.models()) { self.models_for(agent) } else { s.models().to_vec() };
                (agent, models, s.model().map(str::to_string), s.effort().map(str::to_string), s.engine_locked())
            }
            None => (self.agent, self.models_for(self.agent), self.new_model.clone(), self.new_effort.clone(), false),
        };
        let current = model.as_ref().and_then(|id| models.iter().find(|m| &m.id == id)).or(models.first()).cloned();
        // Claude shows "Opus 5.5 Alto": engine icon + model + effort; engine switcher inside the menu.
        let model_name = current.as_ref().map_or_else(|| agent.name().to_string(), |m| m.name.clone());
        let label = match &effort {
            Some(e) => format!("{model_name}  {}", i.t(&format!("effort-{e}"))),
            None => model_name,
        };
        let (agents_t, model_t, effort_t, migrate_t) = (i.t("pick-agent"), i.t("pick-model"), i.t("pick-effort"), i.t("m-migrate"));
        let sid = self.current_id();
        let effort_names: std::collections::HashMap<String, String> = ["low", "medium", "high", "xhigh", "max", "minimal", "none"].iter().map(|e| ((*e).to_string(), i.t(&format!("effort-{e}")))).collect();
        Button::new("model-picker").ghost().small().child(
            h_flex()
                .gap(z(SP_1))
                .items_center()
                .child(img(format!("agents/{}.svg", agent.code())).size(z(SP_3)).flex_none())
                .child(div().text_color(p.text).child(label)),
        ).dropdown_menu(move |menu, _, _| {
            let mut menu = menu.min_w(z(220.));
            if let (true, Some(sid)) = (locked, sid) {
                menu = menu.label(agent.name()).label(migrate_t.clone());
                for a in moe_acp::AgentKind::ALL.into_iter().filter(|a| *a != agent) {
                    let e = entity.clone();
                    menu = menu.item(PopupMenuItem::new(a.name()).on_click(move |_, _, cx| e.update(cx, |m, cx| m.migrate_session(sid, a, None, cx))));
                }
                menu = menu.separator();
            } else {
                menu = menu.label(agents_t.clone());
                for a in moe_acp::AgentKind::ALL {
                    let e = entity.clone();
                    menu = menu.item(PopupMenuItem::new(a.name()).checked(a == agent).on_click(move |_, _, cx| e.update(cx, |m, cx| m.set_agent(a, cx))));
                }
                menu = menu.separator();
            }
            menu = menu.label(model_t.clone());
            for m in &models {
                let (e, id) = (entity.clone(), m.id.clone());
                let eff = effort.clone();
                menu = menu.item(PopupMenuItem::new(m.name.clone()).checked(current.as_ref().is_some_and(|c| c.id == m.id)).on_click(move |_, _, cx| {
                    let (id, eff) = (id.clone(), eff.clone());
                    e.update(cx, |m, cx| m.set_choice(Some(id), eff, cx));
                }));
            }
            if let Some(c) = current.as_ref().filter(|c| !c.efforts.is_empty()) {
                menu = menu.separator().label(effort_t.clone());
                for ef in &c.efforts {
                    let (e, id, ef2) = (entity.clone(), c.id.clone(), ef.clone());
                    menu = menu.item(PopupMenuItem::new(effort_names.get(ef).cloned().unwrap_or_else(|| ef.clone())).checked(effort.as_ref() == Some(ef)).on_click(move |_, _, cx| {
                        let (id, ef2) = (id.clone(), ef2.clone());
                        e.update(cx, |m, cx| m.set_choice(Some(id), Some(ef2), cx));
                    }));
                }
            }
            menu.max_h(z(420.)).scrollable(true)
        })
    }

    /// "Sleeping until 13:00 · Message will be sent at 13:00" with a Wake now button (card #151).
    pub(crate) fn sleep_snap(&self) -> Option<(u64, String)> {
        let sid = self.current_id()?;
        Some((sid, Self::sleep_clock(self.sleeping_until(sid)?)))
    }

    fn sleep_band(&self, snap: &(u64, String), p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let (sid, at) = (snap.0, snap.1.clone());
        let i = &self.i18n;
        h_flex().debug_selector(|| "sleep-band".into()).w_full().items_center().gap(z(SP_2)).px(z(SP_3)).py(z(SP_2)).text_size(z(TXT_MD)).text_color(p.muted)
            .child(icon(ph!("clock"), 13., p.amber))
            .child(div().flex_1().min_w_0().truncate().child(i.ta("sleep-composer", &[("at", at.into())])))
            .child(div().debug_selector(|| "wake-now".into()).child(Button::new("wake-now").ghost().xsmall().label(i.t("sleep-wake-now"))
                .on_click(cx.listener(move |this, _, _, cx| this.wake_now(sid, cx)))))
            .into_any_element()
    }

    pub(super) fn composer(&self, p: &Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let p = *p;
        let running = self.current().is_some_and(moe_proto::SessionRead::running);
        let empty = self.composer.read(cx).value().trim().is_empty() && self.attachments.is_empty() && self.files.is_empty() && self.design_refs.list.is_empty();
        let send_tip = i.t(if running { "queue-send" } else { "u-send" });
        let stop_tip = i.t("m-stop");
        let stop = div()
            .id("stop")
            .debug_selector(|| "composer-stop".into())
            .size(z(GLYPH_LG))
            .flex_none()
            .rounded(z(RAD_MD))
            .border_1()
            .border_color(p.border)
            .bg(p.hover)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |st| st.bg(p.fill).border_color(p.subtle))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(stop_tip.clone()).build(window, cx))
            .child(icon(ph!("stop"), IC_SM, p.text))
            .on_click(cx.listener(|this, _, window, cx| this.stop(window, cx)));
        let send = div()
            .id("send")
            .debug_selector(|| "composer-send".into())
            .size(z(GLYPH_LG))
            .flex_none()
            .rounded(z(RAD_MD))
            .flex()
            .items_center()
            .justify_center()
            .when(!empty, |d| {
                d.bg(p.text)
                    .cursor_pointer()
                    .hover(move |st| st.opacity(0.88))
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
            })
            .when(empty, |d| d.bg(p.hover.opacity(0.5)))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(send_tip.clone()).build(window, cx))
            .child(icon(ph!("arrow-up"), IC_SM, if empty { p.subtle.opacity(0.55) } else { p.content }));
        let mut atts = h_flex().gap(z(SP_2)).flex_wrap();
        for (n, im) in self.attachments.iter().enumerate() {
            atts = atts.child(
                div()
                    .relative()
                    .child(self.thumb(im, 72., &p))
                    .child(
                        div()
                            .id(eid("rm", n as u64))
                            .debug_selector(move || format!("att-rm-{n}"))
                            .absolute()
                            .top(z(-SP_2))
                            .right(z(-SP_2))
                            .size(z(GLYPH_MD))
                            .rounded_full()
                            .bg(p.text)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(icon(ph!("x"), IC_XS, p.card))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if n < this.attachments.len() {
                                    this.attachments.remove(n);
                                }
                                cx.notify();
                            })),
                    )
                    .with_animation(eid("att", n as u64), moe_ui::motion::timed(moe_ui::motion::PANEL), gpui::Styled::opacity),
            );
        }
        let mut atts = atts;
        for (n, f) in self.files.iter().enumerate() {
            let rm = div()
                .id(eid("frm", n as u64))
                .debug_selector(move || format!("file-rm-{n}"))
                .size(z(GLYPH_MD))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |st| st.bg(p.hover))
                .child(icon(ph!("x"), IC_XS, p.subtle))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if n < this.files.len() {
                        this.files.remove(n);
                    }
                    cx.notify();
                }));
            atts = atts.child(super::file_chip::file_chip(eid("fchip", n as u64), f, i, &p, Some(rm.into_any_element())));
        }
        let atts = atts.children(self.design_chips(&p, cx));
        let has_atts = !self.attachments.is_empty() || !self.files.is_empty() || !self.design_refs.list.is_empty();
        let typed = self.composer.read(cx).value().to_string();
        // "/" lists the agent's commands and skills (slash.rs); Up/Down/Enter/Tab/Esc are caught below.
        // The list is drawn from what `sync_exits` saw this frame: it keeps its last content while it leaves (card #633).
        let slash_leaving = self.exits.slash.is_leaving();
        let slash_list = self.exits.slash.shown().map(|(snap, _)| {
            let (cmds, sel, mark) = (snap.cmds.clone(), snap.sel, snap.mark);
            let mut list = v_flex()
                .id("slash-list")
                .debug_selector(|| "slash-list".into())
                .mb(z(SP_2))
                .p(z(SP_1))
                .rounded(z(RAD_LG))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .shadow(p.card_shadow())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.ui.slash_open = false;
                    cx.notify();
                }));
            for (n, c) in cmds.into_iter().enumerate() {
                let desc = if c.hint.is_empty() { c.description } else { format!("{} {}", c.hint, c.description) };
                list = list.child(
                    h_flex()
                        .id(eid("slash", n as u64))
                        .debug_selector(move || format!("slash-{n}"))
                        .gap(z(SP_3))
                        .px(z(SP_3))
                        .min_h(z(ROW_LIST))
                        .items_center()
                        .rounded(z(RAD_MD))
                        .cursor_pointer()
                        .when(n == sel, |d| d.bg(p.hover))
                        .hover(move |st| st.bg(p.hover))
                        .child(div().flex_none().text_size(z(TXT_BASE)).text_color(p.text).child(format!("{mark}{}", c.name)))
                        .child(div().min_w_0().truncate().text_size(z(TXT_MD)).text_color(p.subtle).child(desc))
                        .on_click(cx.listener(move |this, _, window, cx| this.slash_pick(n, window, cx))),
                );
            }
            list
        });
        let cur_folder = self.current().map_or_else(
            || self.cwd.file_name().map_or_else(|| self.cwd.display().to_string(), |n| n.to_string_lossy().into_owned()),
            moe_proto::SessionRead::folder,
        );
        let cur_branch = self.current().and_then(|s| s.branch_name().map(str::to_string));
        let can_pick_folder = self.current().is_none();
        let attach_btn = cds_icon_btn("attach", ph!("plus"), IC_MD, false, true, i.t("attach"), p)
            .debug_selector(|| "composer-attach".into())
            .size(z(GLYPH_LG))
            .rounded(z(RAD_MD))
            .on_click(cx.listener(|this, _, _, cx| this.pick_images(cx)));
        // New Claude Code composer: clean floating rounded input pill + external chin bar beneath.
        let wide = self.writing_in_group();
        let reply_bar = if wide { self.ui.reply_bar(self, &p, cx) } else { None };
        let typing = if wide { self.ui.typing_line(self, &p, cx) } else { None };
        div()
            .w_full()
            .when(!wide, |d| d.max_w(z(COLUMN) + gutter * 2.).mx_auto())
            .px(if wide { z(SP_4) } else { gutter })
            .pt(z(SP_2))
            .pb(z(SP_3))
            .children(reply_bar)
            .when_some(slash_list, |d, list| d.child(moe_ui::motion::leaving(list, "slash-list-in", moe_ui::motion::Kind::Slide, !slash_leaving, cx)))
            .children(self.exits.sleep.shown().map(|(snap, leaving)| moe_ui::motion::leaving(div().w_full().child(self.sleep_band(snap, &p, cx)), "sleep-band-in", moe_ui::motion::Kind::Banner, !leaving, cx)))
            .child(
                v_flex()
                    .id("composer")
                    .debug_selector(|| "composer-box".into())
                    .key_context("Composer")
                    .rounded(z(RAD_LG))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.card)
                    .shadow(p.card_shadow())
                    .overflow_hidden()
                    // Files dragged over the composer: the border says it takes them.
                    .drag_over::<ExternalPaths>(move |st, _, _, _| st.border_color(p.acc).bg(p.acc.opacity(0.06)))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| this.attach_paths(paths.paths(), cx)))
                    .capture_action(cx.listener(|this, _: &input::MoveUp, _, cx| this.slash_key(cx, |t, cx| t.slash_move(-1, cx))))
                    .capture_action(cx.listener(|this, _: &input::MoveDown, _, cx| this.slash_key(cx, |t, cx| t.slash_move(1, cx))))
                    .capture_action(cx.listener(|this, _: &input::Escape, _, cx| {
                        this.slash_key(cx, |t, cx| {
                            t.ui.slash_open = false;
                            cx.notify();
                        });
                    }))
                    .capture_action(cx.listener(|this, _: &input::Enter, window, cx| {
                        let sel = this.ui.slash_sel;
                        this.slash_key(cx, |t, cx| t.slash_pick(sel, window, cx));
                    }))
                    .capture_action(cx.listener(|this, _: &input::IndentInline, window, cx| {
                        let sel = this.ui.slash_sel;
                        this.slash_key(cx, |t, cx| t.slash_pick(sel, window, cx));
                        this.suggest_accept(window, cx); // no-op unless empty with no popup
                    }))
                    .capture_action(cx.listener(|this, _: &input::MoveRight, window, cx| this.suggest_accept(window, cx)))
                    .capture_action(cx.listener(|this, _: &input::Paste, _, cx| {
                        if this.paste_image(cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .when(has_atts, |d| d.child(atts.px(z(SP_3)).pt(z(SP_3)).pb(z(SP_1))))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .when(typed.contains('\n'), gpui::Styled::items_end)
                            .when(!typed.contains('\n'), gpui::Styled::items_center)
                            .gap(z(SP_2))
                            .px(z(SP_2))
                            .py(z(SP_2))
                            .child(attach_btn)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(z(TXT_BASE))
                                    .child(Textarea::new(&self.composer).appearance(false)),
                            )
                            .child(
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(z(SP_1))
                                    .when(running, |d| d.child(stop))
                                    .when(!running || !empty, |d| d.child(send)),
                            ),
                    ),
            )
            .when(!wide, |d| d.child(
                // External chin row below the composer card, matching Claude Desktop's new Code composer.
                h_flex()
                    .debug_selector(|| "composer-chin".into())
                    .w_full()
                    .min_w_0()
                    .h(z(GLYPH_LG))
                    .items_center()
                    .justify_between()
                    .gap(z(SP_2))
                    .px(z(SP_1))
                    .pt(z(SP_1))
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(z(SP_3))
                            .text_size(z(TXT_MD))
                            .text_color(p.muted)
                            .child(
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(z(SP_1))
                                    .child(icon(ph!("laptop"), IC_SM, p.muted))
                                    .child(i.t("this-computer")),
                            )
                            .child(
                                h_flex()
                                    .id("chin-folder")
                                    .min_w_0()
                                    .items_center()
                                    .gap(z(SP_1))
                                    .px(z(SP_1))
                                    .py(z(SP_1))
                                    .rounded(z(RAD_SM))
                                    .when(can_pick_folder, |d| {
                                        d.cursor_pointer()
                                            .hover(move |st| st.bg(p.hover).text_color(p.text))
                                            .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx)))
                                    })
                                    .child(icon(ph!("folder-simple"), IC_SM, p.muted))
                                    .child(div().min_w_0().truncate().child(cur_folder)),
                            )
                            .when_some(cur_branch, |d, b| {
                                d.child(
                                    h_flex()
                                        .min_w_0()
                                        .items_center()
                                        .gap(z(SP_1))
                                        .text_color(p.subtle)
                                        .child(icon(ph!("git-branch"), IC_SM, p.subtle))
                                        .child(div().min_w_0().truncate().max_w(z(140.)).child(b)),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap(z(SP_1))
                            .child(div().debug_selector(|| "composer-model".into()).child(self.model_picker(&p, cx)))
                            .child(div().debug_selector(|| "composer-mode".into()).child(self.mode_picker(&p, cx)))
                            .child(div().debug_selector(|| "composer-ring".into()).child(self.composer_context_ring(&p, cx))),
                    ),
            ))
            .children(typing)
            .into_any_element()
    }

    pub(super) fn idle_compact_row(&self, s: &dyn SessionRead) -> Option<(String, String, bool)> {
        use moe_host::session::IdleCompactState;
        let i = &self.i18n;
        let now = std::time::SystemTime::now();
        let label = i.t("idle-compact-label");
        match s.idle_compact_state(self.idle_compaction_enabled, self.limits_for(Self::agent_of(s), s.profile_id()).is_some_and(|l| l.near_limit()), now) {
            IdleCompactState::Scheduled(at) => {
                let rem = at.duration_since(now).unwrap_or_default().as_secs();
                let val = if rem < 60 {
                    i.t("idle-compact-soon")
                } else {
                    let mins = (rem + 30) / 60;
                    i.ta("idle-compact-in", &[("t", format!("{mins}m").into())])
                };
                Some((label, val, true))
            }
            IdleCompactState::Running => Some((label, i.t("idle-compact-running"), true)),
            IdleCompactState::BelowThreshold { min_tokens } => {
                Some((label, i.ta("idle-compact-at", &[("tokens", tokens_text(min_tokens).into())]), false))
            }
            IdleCompactState::NearLimit => Some((label, i.t("idle-compact-near-limit"), false)),
            IdleCompactState::Done => Some((label, i.t("idle-compact-done"), false)),
            IdleCompactState::Disabled => Some((label, i.t("idle-compact-off"), false)),
            IdleCompactState::Inactive => None,
        }
    }

    pub(super) fn limit_rows(&self) -> Option<Vec<LimitRow>> {
        let (agent, profile_id) = self.current().map_or((self.agent, None), |s| (Self::agent_of(s), s.profile_id()));
        let lim = self.limits_for(agent, profile_id)?;
        let i = &self.i18n;
        let now = moe_host::limits::now_secs();
        let make = |label: String, w: &moe_host::limits::LimitWindow| LimitRow {
            label,
            pct: w.utilization.clamp(0., 1.),
            reset: w
                .resets_at
                .and_then(|ts| moe_host::limits::format_reset_in(ts, now))
                .map(|t| i.ta("limits-resets-in", &[("t", t.into())])),
        };
        let mut rows = vec![];
        if let Some(w) = &lim.five_hour {
            rows.push(make(i.t("limits-5h"), w));
        }
        if let Some(w) = &lim.seven_day {
            rows.push(make(i.t("limits-7d"), w));
        }
        if let Some(w) = &lim.seven_day_opus
            && w.utilization > 0.0
        {
            rows.push(make(i.t("limits-7d-opus"), w));
        }
        if let Some(w) = &lim.seven_day_sonnet
            && w.utilization > 0.0
        {
            rows.push(make(i.t("limits-7d-sonnet"), w));
        }
        (!rows.is_empty()).then_some(rows)
    }

    /// Composer context ring with Claude Desktop-style hover popover (percentage, progress bar,
    /// category breakdown, usage limits, stats). Hover-only — clicking does not open the inspector.
    fn composer_context_ring(&self, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let p = *p;
        let (pct, ctx_used, ctx_size, ctx_detail, cost, tokens, turns, elapsed_secs) = match self.current() {
            Some(s) => {
                let u = &s.transcript().usage;
                let (used, size, pct) = session_context_usage(s);
                let cost = u.cost.as_ref().map(|(a, c)| if c == "USD" { format!("{}{a:.2}", '$') } else { format!("{a:.2} {c}") });
                let elapsed = u.agent_secs + s.turn_started().map_or(0, |t| t.elapsed().as_secs());
                (pct, used, size, s.transcript().context.clone(), cost, u.tokens, u.turns, elapsed)
            }
            None => (0., 0, 0, None, None, 0, 0, 0),
        };
        let categories: Vec<(String, u64, String, String)> = ctx_detail
            .as_ref()
            .map_or_default(|c| {
                c.categories
                    .iter()
                    .map(|(name, tok, kind)| {
                        let key = format!("ctx-{}", name.to_lowercase().replace([' ', '(', ')'], "-").trim_end_matches('-'));
                        (name.clone(), *tok, kind.clone(), i.t_or(&key, name))
                    })
                    .collect()
            });
        let idle_compact = self.current().and_then(|s| self.idle_compact_row(s));
        let popover = ContextPopover {
            pct,
            ctx_used,
            ctx_size,
            categories,
            idle_compact,
            limits: self.limit_rows().unwrap_or_default(),
            limits_title: i.t("limits-title"),
            cost,
            tokens,
            turns,
            elapsed_secs,
            title: i.t("ctx-window"),
            send_hint: i.t("ctx-send-hint"),
            used_label: i.ta("ctx-used", &[("pct", format!("{:.0}", pct * 100.).into())]),
            tokens_label: i.t("st-tokens"),
            turns_label: i.ta("st-turns", &[("n", turns.into())]),
        };
        let (open, leaving) = self.pop_state(crate::app::exits::Pop::Ctx);
        let moe = cx.entity();
        gpui::component::popover::Popover::new("composer-ctx-popover")
            .open(open)
            .on_open_change(move |open, _, cx| {
                let open = *open;
                moe.update(cx, |this, cx| this.pop_set(crate::app::exits::Pop::Ctx, open, cx));
            })
            .anchor(gpui::Anchor::BottomRight)
            .appearance(false)
            .trigger(
                Button::new("composer-ctx-ring")
                    .ghost()
                    .xsmall()
                    .rounded_full()
                    .w(z(GLYPH_LG))
                    .h(z(GLYPH_LG))
                    .p_0()
                    .child(img(context_ring_img(pct, &p)).size(z(SP_4))),
            )
            .content(move |_, _, cx| {
                let e = cx.new(|_| popover.clone());
                moe_ui::motion::leaving(gpui::div().child(e), "composer-ctx-in", moe_ui::motion::Kind::Slide, !leaving, cx)
            })
            .into_any_element()
    }

    /// Permission mode for the session (Claude's "Automático / Ignorar permissões").
    fn mode_picker(&self, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let i = &self.i18n;
        let _ = p;
        let entity = cx.entity();
        let current = self.current().map_or_else(|| self.new_perm_mode.clone(), |s| s.perm_mode().to_string());
        // Claude's order and copy: label over a one-line description, check on the right.
        let modes: Vec<(String, String, String)> =
            ["auto", "default", "acceptEdits", "plan", "bypassPermissions"].iter().map(|m| ((*m).to_string(), i.t(&format!("perm-{m}")), i.t(&format!("perm-{m}-d")))).collect();
        let label = modes.iter().find(|(m, ..)| *m == current).map_or_else(|| current.clone(), |(_, l, _)| l.clone());
        let header = i.t("mode");
        Button::new("mode-picker").ghost().small().label(label).dropdown_menu(move |menu, _, _| {
            let mut menu = menu.min_w(z(280.)).check_side(gpui::component::Side::Right).label(header.clone());
            for (m, l, d) in &modes {
                let (e, m2) = (entity.clone(), m.clone());
                let (l, d) = (l.clone(), d.clone());
                let item = PopupMenuItem::element(move |_, cx| {
                    let p = Pal::of(cx);
                    v_flex().py(z(SP_1)).child(div().text_size(z(TXT_BASE)).child(l.clone())).child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(d.clone()))
                });
                menu = menu.item(item.checked(*m == current).on_click(move |_, _, cx| {
                    let m3 = m2.clone();
                    e.update(cx, |me, cx| me.set_perm_mode(m3, cx));
                }));
            }
            menu.max_h(z(420.)).scrollable(true)
        })
    }
}
