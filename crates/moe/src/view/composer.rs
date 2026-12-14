
use gpui::{
    AnyElement, Context, ExternalPaths, FontWeight, IntoElement, div,
    img};
use gpui::component::button::Button;
use gpui::component::input::{self, Textarea};
use gpui::component::menu::PopupMenuItem;
use gpui::component::{Icon, h_flex, v_flex};

use crate::app::Moe;
use moe_host::queue::QueueAction;
use crate::ph;
use crate::theme::{Pal, z};
use super::*;

/// Thumbnails a queued message shows before collapsing the rest into "+N".
const THUMBS_SHOWN: usize = 3;

fn extra_thumbs(n: usize) -> usize {
    n.saturating_sub(THUMBS_SHOWN)
}

/// One queued message as the queue band draws it.
pub(crate) struct QueueMsg {
    id: u64,
    text: String,
    images: Vec<moe_core::Img>,
    steering: bool,
    changing: bool,
}

/// The queue band's content (owned, so it can be drawn while it leaves).
pub(crate) struct QueueSnap {
    pub(crate) sid: u64,
    collapsed: bool,
    messages: Vec<QueueMsg>,
}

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
                .gap(z(5.))
                .items_center()
                .child(img(format!("agents/{}.svg", agent.code())).size(z(13.)).flex_none())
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
        h_flex().w_full().items_center().gap(z(8.)).px(z(12.)).py(z(6.)).text_size(z(12.5)).text_color(p.muted)
            .child(icon(ph!("clock"), 13., p.amber))
            .child(div().flex_1().min_w_0().truncate().child(i.ta("sleep-composer", &[("at", at.into())])))
            .child(Button::new("wake-now").ghost().xsmall().label(i.t("sleep-wake-now"))
                .on_click(cx.listener(move |this, _, _, cx| this.wake_now(sid, cx))))
            .into_any_element()
    }

    /// What the queue band shows, as owned data: the band keeps drawing it while it leaves (card #633), after the queue is empty.
    pub(crate) fn queue_snap(&self) -> Option<QueueSnap> {
        let s = self.current()?;
        let queued: Vec<_> = s.queued().filter(|m| m.system.is_none()).collect();
        let mut messages = Vec::new();
        for steering in [true, false] {
            messages.extend(queued.iter().filter(|m| m.steering == steering).map(|m| QueueMsg { id: m.id, text: m.text.to_string(), images: m.images.to_vec(), steering: m.steering, changing: m.changing }));
        }
        (!messages.is_empty()).then(|| QueueSnap { sid: s.id(), collapsed: s.queue_collapsed(), messages })
    }

    fn queue_band(&self, snap: &QueueSnap, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let sid = snap.sid;
        let messages: Vec<&QueueMsg> = snap.messages.iter().collect();
        let first = messages[0];
        let i = &self.i18n;
        let header = h_flex().w_full().justify_between().gap(z(8.))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(i.ta("queue-count", &[("n", (messages.len() as u64).into())])))
            .when(snap.collapsed, |d| d.child(h_flex().flex_1().min_w_0().overflow_hidden().gap(z(6.)).text_color(p.muted)
                .children(first.images.iter().take(THUMBS_SHOWN).map(|im| self.thumb(im, 20., p)))
                .when(extra_thumbs(first.images.len()) > 0, |d| d.child(format!("+{}", extra_thumbs(first.images.len()))))
                .child(div().min_w_0().truncate().child(first.text.clone()))))
            .child(Button::new("queue-toggle").ghost().xsmall()
                .icon(Icon::empty().path(if snap.collapsed { ph!("caret-down") } else { ph!("caret-up") }))
                .tooltip(i.t(if snap.collapsed { "queue-expand" } else { "queue-collapse" }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_queue_collapsed(sid, cx);
                })));
        let entity = cx.entity();
        let labels = [(QueueAction::Edit, i.t("queue-edit")), (QueueAction::SendNow, i.t("queue-now")), (QueueAction::Remove, i.t("queue-remove"))];
        let rows = div().id("queue-rows").w_full().max_h(z(168.)).overflow_y_scroll().children(messages.iter().map(|m| {
            let mid = m.id;
            let entity = entity.clone();
            let labels = labels.clone();
            h_flex().id(eid("queue-row", mid)).items_center().w_full().gap(z(8.)).py(z(5.)).border_t_1().border_color(p.line)
                .child(icon(if m.steering { ph!("lightning") } else { ph!("clock") }, 15., if m.steering { p.acc } else { p.subtle }))
                .child(div().flex_1().min_w_0().line_clamp(2).child(m.text.clone()))
                .when(!m.images.is_empty(), |d| d.child(h_flex().flex_none().items_center().gap(z(4.)).children(m.images.iter().take(THUMBS_SHOWN).map(|im| self.thumb(im, 28., p)))
                    .when(extra_thumbs(m.images.len()) > 0, |d| d.child(div().text_color(p.muted).child(format!("+{}", extra_thumbs(m.images.len())))))))
                .when(m.steering, |d| d.child(Button::new(eid("queue-now", mid)).ghost().xsmall().icon(Icon::empty().path(ph!("paper-plane-tilt")))
                    .tooltip(i.t("queue-now")).disabled(m.changing)
                    .on_click(cx.listener(move |this, _, window, cx| this.queue_action(sid, mid, QueueAction::SendNow, window, cx)))))
                .child(Button::new(eid("queue-actions", mid)).ghost().xsmall().icon(Icon::empty().path(ph!("dots-three")))
                    .tooltip(i.t("queue-actions")).disabled(m.changing)
                    .dropdown_menu(move |mut menu, _, _| {
                        for (action, label) in &labels {
                            let entity = entity.clone();
                            let action = *action;
                            menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, window, cx| {
                                entity.update(cx, |this, cx| this.queue_action(sid, mid, action, window, cx));
                            }));
                        }
                        menu
                    }))
        }));
        v_flex().mb(z(7.)).px(z(11.)).py(z(4.)).rounded(z(10.)).border_1().border_color(p.line).bg(p.fill)
            .text_size(z(13.)).child(header).when(!snap.collapsed, |d| d.child(rows)).into_any_element()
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
            .size(z(28.))
            .flex_none()
            .rounded(z(8.))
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
            .size(z(28.))
            .flex_none()
            .rounded(z(8.))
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
        let mut atts = h_flex().gap(z(8.)).flex_wrap();
        for (n, im) in self.attachments.iter().enumerate() {
            atts = atts.child(
                div()
                    .relative()
                    .child(self.thumb(im, 72., &p))
                    .child(
                        div()
                            .id(eid("rm", n as u64))
                            .absolute()
                            .top(z(-6.))
                            .right(z(-6.))
                            .size(z(20.))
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
                .size(z(20.))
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
                .mb(z(6.))
                .p(z(4.))
                .rounded(z(12.))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .shadow(p.card_shadow())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.slash_open = false;
                    cx.notify();
                }));
            for (n, c) in cmds.into_iter().enumerate() {
                let desc = if c.hint.is_empty() { c.description } else { format!("{} {}", c.hint, c.description) };
                list = list.child(
                    h_flex()
                        .id(eid("slash", n as u64))
                        .gap(z(10.))
                        .px(z(10.))
                        .py(z(6.))
                        .rounded(z(8.))
                        .cursor_pointer()
                        .when(n == sel, |d| d.bg(p.hover))
                        .hover(move |st| st.bg(p.hover))
                        .child(div().flex_none().text_size(z(14.)).text_color(p.text).child(format!("{mark}{}", c.name)))
                        .child(div().min_w_0().truncate().text_size(z(13.)).text_color(p.subtle).child(desc))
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
            .size(z(28.))
            .rounded(z(8.))
            .on_click(cx.listener(|this, _, _, cx| this.pick_images(cx)));
        // New Claude Code composer: clean floating rounded input pill + external chin bar beneath.
        div()
            .w_full()
            .max_w(z(COLUMN) + gutter * 2.)
            .mx_auto()
            .px(gutter)
            .pt(z(6.))
            .pb(z(10.))
            .when_some(slash_list, |d, list| d.child(moe_ui::motion::leaving(list, "slash-list-in", moe_ui::motion::Kind::Slide, !slash_leaving, cx)))
            .children(self.exits.sleep.shown().map(|(snap, leaving)| moe_ui::motion::leaving(div().w_full().child(self.sleep_band(snap, &p, cx)), "sleep-band-in", moe_ui::motion::Kind::Banner, !leaving, cx)))
            .children(self.exits.queue.shown().map(|(snap, leaving)| moe_ui::motion::leaving(div().w_full().child(self.queue_band(snap, &p, cx)), "queue-band-in", moe_ui::motion::Kind::Banner, !leaving, cx)))
            .child(
                v_flex()
                    .id("composer")
                    .key_context("Composer")
                    .rounded(z(14.))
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
                            t.slash_open = false;
                            cx.notify();
                        });
                    }))
                    .capture_action(cx.listener(|this, _: &input::Enter, window, cx| {
                        let sel = this.slash_sel;
                        this.slash_key(cx, |t, cx| t.slash_pick(sel, window, cx));
                    }))
                    .capture_action(cx.listener(|this, _: &input::IndentInline, window, cx| {
                        let sel = this.slash_sel;
                        this.slash_key(cx, |t, cx| t.slash_pick(sel, window, cx));
                        this.suggest_accept(window, cx); // no-op unless empty with no popup
                    }))
                    .capture_action(cx.listener(|this, _: &input::MoveRight, window, cx| this.suggest_accept(window, cx)))
                    .capture_action(cx.listener(|this, _: &input::Paste, _, cx| {
                        if this.paste_image(cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .when(has_atts, |d| d.child(atts.px(z(12.)).pt(z(10.)).pb(z(4.))))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .when(typed.contains('\n'), gpui::Styled::items_end)
                            .when(!typed.contains('\n'), gpui::Styled::items_center)
                            .gap(z(6.))
                            .px(z(8.))
                            .py(z(7.))
                            .child(attach_btn)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(z(15.))
                                    .child(Textarea::new(&self.composer).appearance(false)),
                            )
                            .child(
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(z(4.))
                                    .when(running, |d| d.child(stop))
                                    .when(!running || !empty, |d| d.child(send)),
                            ),
                    ),
            )
            .child(
                // External chin row below the composer card, matching Claude Desktop's new Code composer.
                h_flex()
                    .w_full()
                    .min_w_0()
                    .h(z(28.))
                    .items_center()
                    .justify_between()
                    .gap(z(8.))
                    .px(z(4.))
                    .pt(z(4.))
                    .child(
                        h_flex()
                            .min_w_0()
                            .items_center()
                            .gap(z(12.))
                            .text_size(z(12.5))
                            .text_color(p.muted)
                            .child(
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(z(5.))
                                    .child(icon(ph!("laptop"), IC_SM, p.muted))
                                    .child(i.t("this-computer")),
                            )
                            .child(
                                h_flex()
                                    .id("chin-folder")
                                    .min_w_0()
                                    .items_center()
                                    .gap(z(5.))
                                    .px(z(4.))
                                    .py(z(2.))
                                    .rounded(z(6.))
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
                                        .gap(z(5.))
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
                            .gap(z(4.))
                            .child(self.model_picker(&p, cx))
                            .child(self.mode_picker(&p, cx))
                            .child(self.composer_context_ring(&p, cx)),
                    ),
            )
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
                    .w(z(26.))
                    .h(z(26.))
                    .p_0()
                    .child(img(context_ring_img(pct, &p)).size(z(16.))),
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
                    v_flex().py(z(2.)).child(div().text_size(z(14.)).child(l.clone())).child(div().text_size(z(13.)).text_color(p.subtle).child(d.clone()))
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

#[cfg(test)]
mod tests {

    #[test]
    fn queue_thumbs_cap_at_three() {
        assert_eq!([0, 1, 3, 4, 7].map(super::extra_thumbs), [0, 0, 0, 1, 4]);
    }
}
