//! The permission card and the question card (card #682, A-5), `impl Ui`. They were `view/ask.rs` and `app/queue.rs::permission_card`
//! in the shell. A request that waits for an answer is **pinned above the composer** (the composer's dock, [`crate::composer`]), not in
//! the flow of the chat: the flow keeps the one quiet line of what was answered. The card's layout follows the kind of tool asking (a
//! command, an edit, an MCP call, anything else), its body stops at [`BODY_MAX`] with a fade at the edge, and its answers and keys are
//! the ones they were (`AskPick`, `AskUp`, `AskDown`, `AskEnter`, `AskSubmit` keep their names and the shell's bindings).

use std::time::Duration;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input;
use gpui::component::text::TextView;
use gpui::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _, Disableable as _};
use gpui::{linear_color_stop, linear_gradient, Animation, AnimationExt as _, AnyElement, Context, FontWeight, IntoElement, div, prelude::*, pulsating_between};
use moe_core::permrules::Verdict;
use moe_core::{ph, one_line, Permission};

use crate::kit::{eid, icon, key};
use crate::scale::{RAD_LG, RAD_MD, RAD_SM, SP_1, SP_2, SP_3, SP_4, SP_5, TXT_BASE, TXT_MD, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::ui::Ui;

gpui::actions!(moe, [AskUp, AskDown, AskEnter, AskSubmit]);

/// Picks option N (0-based) of the question card on screen; N = option count is "Other".
#[derive(Clone, gpui::Action, PartialEq, Eq)]
#[action(namespace = moe, no_json)]
pub struct AskPick(pub usize);

/// The most a card's body takes before it scrolls (the research doc's "about 240").
pub const BODY_MAX: f32 = 240.;
/// How tall the fade at the bottom edge of a body that can scroll is.
pub const FADE: f32 = 28.;

/// What a question card's button asks the shell to do to the form (the shell maps it to the Host's edit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskStep {
    /// Next, or Submit on the last question.
    Next,
    /// "[No preference]".
    Skip,
    /// Show question `n`.
    Go(usize),
    /// Move the highlight.
    Cursor { down: bool },
}

/// The kind of tool that asks, which picks the card's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    /// A shell command.
    Command,
    /// A change to a file.
    Edit,
    /// A tool of an MCP server (`mcp__server__tool`).
    Mcp,
    /// Anything else (the old card).
    Other,
}

/// The layout a request gets, from the tool the adapter named (and whether it carries a command).
pub fn tool_kind(perm: &Permission) -> ToolKind {
    let tool = perm.tool.as_deref().map(str::to_ascii_lowercase);
    match tool.as_deref() {
        Some(t) if t.starts_with("mcp__") => ToolKind::Mcp,
        Some("bash" | "shell" | "execute" | "exec" | "terminal" | "run" | "powershell" | "cmd") => ToolKind::Command,
        Some("edit" | "write" | "multiedit" | "notebookedit" | "applypatch" | "apply_patch" | "patch" | "create") => ToolKind::Edit,
        _ if perm.tool.is_none() && perm.command.is_some() => ToolKind::Command,
        _ => ToolKind::Other,
    }
}

/// `mcp__github__create_issue` → (`github`, `create_issue`).
pub fn mcp_parts(tool: &str) -> (String, String) {
    let rest = tool.strip_prefix("mcp__").unwrap_or(tool);
    match rest.split_once("__") {
        Some((server, name)) => (server.to_string(), name.to_string()),
        None => (String::new(), rest.to_string()),
    }
}

/// Whether a body of `text` is likely to reach [`BODY_MAX`]: it decides if the fade is drawn (no measuring in a pure view).
fn tall(text: &str) -> bool {
    text.lines().count() > 9 || text.len() > 900
}

/// Where a request is drawn: pinned above the composer, or in the flow of the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Dock,
    Flow,
}

impl Ui {
    /// The card of permission item `idx`. In the flow it is only the history (a line); a request waiting for its answer is drawn in the
    /// dock ([`Place::Dock`]) and draws nothing in the flow.
    pub fn permission_card<V: ShellActions + ShellReads>(&self, shell: &V, sid: u64, idx: usize, perm: &Permission, place: Place, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        if perm.answer.is_none() && place == Place::Flow {
            // A question waiting in the dock leaves a quiet line where it was asked (card #734); an approval leaves nothing.
            if self.chat_look && !perm.questions.is_empty() {
                let p = *p;
                return h_flex()
                    .debug_selector(|| "ask-waiting".into())
                    .gap(z(SP_2))
                    .items_center()
                    .text_size(z(TXT_BASE))
                    .line_height(z(crate::scale::LEAD_BASE))
                    .text_color(p.subtle)
                    .child(shell.i18n().t("ask-waiting"))
                    .child(icon(ph!("caret-right"), 14., p.subtle))
                    .into_any_element();
            }
            return div().into_any_element();
        }
        if !perm.questions.is_empty() {
            return self.questions(shell, sid, idx, perm, p, cx);
        }
        let i = shell.i18n();
        let (k, p) = (key(sid, idx), *p);
        let base = shell.sessions().get(sid).map_or_default(|s| format!("{}/", s.cwd().display()));
        let title = one_line(&moe_core::text::display_command(&perm.title).replace(&base, ""));
        // Once answered, a permission is history: one quiet line, not a card.
        if let Some(a) = &perm.answer {
            return h_flex()
                .debug_selector(|| "perm-done".into())
                .gap(z(SP_2))
                .text_size(z(TXT_MD))
                .text_color(p.subtle)
                .child(icon(ph!("shield"), 13., p.subtle))
                .child(div().min_w_0().truncate().child(format!("{a} · {title}")))
                .into_any_element();
        }
        let mono = cx.theme().mono_font_family.clone();
        let kind = tool_kind(perm);
        let (glyph, heading, subject) = match kind {
            ToolKind::Command => (ph!("terminal-window"), i.t("perm-run"), String::new()),
            ToolKind::Edit => (ph!("pencil-simple"), i.t("perm-edit"), perm.target.as_deref().map_or_else(|| title.clone(), |t| t.replace(&base, ""))),
            ToolKind::Mcp => {
                let (server, name) = mcp_parts(perm.tool.as_deref().unwrap_or_default());
                (ph!("wrench"), i.t("perm-mcp"), if server.is_empty() { name } else { format!("{server} · {name}") })
            }
            ToolKind::Other => (ph!("shield"), i.t("permission"), title.clone()),
        };
        // The body: the command (a command), the change (an edit), the arguments (an MCP call), or the command the old card showed.
        let body_text = match kind {
            ToolKind::Command => perm.command.as_deref().map_or_else(|| title.clone(), moe_core::text::display_command),
            _ => perm.command.clone().unwrap_or_default(),
        };
        let fade = tall(&body_text);
        let body = (!body_text.is_empty()).then(|| {
            let card_bg = p.card;
            div()
                .relative()
                .w_full()
                .child(
                    div()
                        .id(eid("permbody", k))
                        .debug_selector(|| "perm-body".into())
                        .max_h(z(BODY_MAX))
                        .overflow_y_scroll()
                        .px(z(SP_3))
                        .py(z(SP_2))
                        .rounded(z(RAD_MD))
                        .bg(p.code_bg)
                        .font_family(mono)
                        .text_size(z(TXT_MD))
                        .child(body_text),
                )
                .when(fade, |d| {
                    d.child(
                        div()
                            .debug_selector(|| "perm-fade".into())
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(z(FADE))
                            .rounded_b(z(RAD_MD))
                            .bg(linear_gradient(180., linear_color_stop(card_bg.opacity(0.), 0.), linear_color_stop(card_bg, 1.))),
                    )
                })
        });
        let actions = h_flex()
            .gap(z(SP_2))
            .children(perm.options.iter().enumerate().map(|(n, o)| {
                let b = Button::new(eid("perm", k * 10 + n as u64)).small().label(o.name.clone()).on_click(cx.listener(move |this, _, _, cx| this.ask_answer(sid, idx, n, cx)));
                div().debug_selector(move || format!("perm-opt-{n}")).child(if o.kind == "allow_once" { b.primary() } else { b.ghost() })
            }))
            // Persistent rules need the tool the request came from.
            .when(perm.tool.as_deref().is_some_and(|t| perm.target.is_some() || !moe_core::permrules::takes_argument(t)), |d| {
                d.child(div().debug_selector(|| "perm-always".into()).child(Button::new(eid("permalways", k)).small().ghost().label(i.t("perm-always-project")).on_click(cx.listener(move |this, _, _, cx| this.ask_answer_rule(sid, idx, Verdict::Allow, cx))))
                    )
                    .child(div().debug_selector(|| "perm-never".into()).child(Button::new(eid("permnever", k)).small().ghost().label(i.t("perm-never")).on_click(cx.listener(move |this, _, _, cx| this.ask_answer_rule(sid, idx, Verdict::Deny, cx)))))
            });
        let card = v_flex()
            .debug_selector(|| "perm-card".into())
            .w_full()
            .gap(z(SP_2))
            .p(z(SP_4))
            .rounded(z(RAD_LG))
            .border_1()
            .border_color(p.amber.opacity(0.6))
            .bg(p.card)
            .child(
                h_flex()
                    .gap(z(SP_2))
                    .items_center()
                    .text_size(z(TXT_BASE))
                    .child(icon(glyph, 16., p.amber))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(heading))
                    .child(div().min_w_0().truncate().text_color(p.muted).child(subject)),
            )
            .children(body)
            .child(actions);
        card.with_animation(eid("permpulse", k), Animation::new(Duration::from_millis(1500)).repeat_synced().with_easing(pulsating_between(0.35, 0.9)).with_steps(12), move |el, v| el.border_color(p.amber.opacity(v))).into_any_element()
    }

    /// Claude's `AskUserQuestion` card (Claude Desktop's `xR`): one question at a time, no header chip,
    /// options with a radio or checkbox and their key (1-9), "Other" with its own field, the picked
    /// option's markdown preview, Skip and Next / Submit; once answered, one line.
    fn questions<V: ShellActions + ShellReads>(&self, shell: &V, sid: u64, idx: usize, perm: &Permission, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let i = shell.i18n();
        let (k, p) = (key(sid, idx), *p);
        if let Some(a) = &perm.answer {
            let line = h_flex().gap(z(SP_2)).text_size(z(TXT_MD)).text_color(p.subtle).child(icon(ph!("chat-circle"), 13., p.subtle)).child(div().min_w_0().truncate().child(a.clone()));
            let Some(note) = &perm.council else { return line.into_any_element() };
            // The council's answer (ADR 0069): the record stays visible; while the turn has not moved past the form (it is the last item),
            // the user can answer differently, which goes out as a message. Later it is just a message the user types.
            let last = shell.sessions().get(sid).is_some_and(|s| shell.items_of(s).len() == idx + 1);
            let question = perm.questions.first().map_or_default(|q| q.question.clone());
            let others = perm.questions.first().map_or_default(|q| q.options.iter().enumerate().filter(|(o, _)| !perm.is_picked(0, *o)).map(|(_, (l, _))| l.clone()).collect::<Vec<_>>());
            return v_flex()
                .gap(z(SP_1))
                .child(line)
                .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(note.clone()))
                .when(last, |d| {
                    d.child(h_flex().gap(z(SP_2)).flex_wrap().child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t("council-form-overrule"))).children(others.into_iter().enumerate().map(|(n, label)| {
                        let (q, l) = (question.clone(), label.clone());
                        Button::new(eid("councilform", k * 10 + n as u64)).xsmall().ghost().label(label).on_click(cx.listener(move |this, _, _, cx| {
                            this.ask_overrule(sid, format!("[moe] I overrule the council's answer to \"{q}\": I choose \"{l}\". Use this instead."), cx);
                        }))
                    })))
                })
                .into_any_element();
        }
        let (total, page) = (perm.questions.len(), perm.page.min(perm.questions.len() - 1));
        let x = &perm.questions[page];
        let (last, multi, n, cursor) = (perm.is_last(), x.multi, x.options.len(), perm.cursor);
        let ready = if last { perm.unanswered().is_none() } else { perm.answered(page) };
        let reason = if perm.answered(page) { i.ta("ask-unanswered", &[("n", (perm.unanswered().unwrap_or(0) + 1).into())]) } else { i.t("ask-choose") };
        let dismiss = perm.options.iter().position(|o| o.kind.starts_with("reject"));
        let preview = perm.preview(page).map(str::to_string);
        // Radio (single) or checkbox (multi), 16px, as Claude's `yR`.
        let mark = move |on: bool| {
            let d = div().flex_none().mt(z(SP_1)).size(z(SP_4)).border_1().flex().items_center().justify_center();
            let d = if multi { d.rounded(z(RAD_SM)) } else { d.rounded_full() };
            match (on, multi) {
                (false, _) => d.border_color(p.subtle),
                (true, true) => d.border_color(p.acc).bg(p.acc).child(icon(ph!("check"), 12., gpui::white())),
                (true, false) => d.border_color(p.acc).child(div().size(z(SP_2)).rounded_full().bg(p.acc)),
            }
        };
        let rows = x.options.iter().map(|(l, d)| (l.clone(), d.clone())).chain([(i.t("ask-other"), String::new())]).enumerate().map(|(o, (label, desc))| {
            let on = perm.is_picked(page, o);
            let row = h_flex()
                .id(eid("askopt", k * 100 + o as u64))
                .debug_selector(move || format!("ask-opt-{o}"))
                .w_full()
                .items_start()
                .gap(z(SP_3))
                .px(z(SP_4))
                .py(z(SP_3))
                .cursor_pointer()
                .when(multi && cursor == o, |d| d.bg(p.hover))
                .hover(move |st| st.bg(p.hover))
                .child(mark(on))
                .child(v_flex().flex_1().min_w_0().gap(z(SP_1)).text_size(z(TXT_BASE)).child(div().text_color(p.text).child(label)).when(!desc.is_empty(), |d| d.child(div().text_color(p.muted).child(desc))))
                .when(o < 9, |d| d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child((o + 1).to_string())))
                .on_click(cx.listener(move |this, _, window, cx| this.ask_pick(sid, idx, o, window, cx)));
            v_flex()
                .child(row)
                .when(o == n && on, |d| d.child(div().pl(z(40.)).pr(z(SP_4)).pb(z(SP_3)).child(input::Input::new(shell.ask_other()).small())))
                .when_some(preview.clone().filter(|_| on && o < n), |d, md| {
                    d.child(div().id(eid("askpv", k)).px(z(SP_4)).pb(z(SP_3)).max_h(z(BODY_MAX)).overflow_y_scroll().text_size(z(TXT_BASE)).text_color(p.muted).child(TextView::markdown(eid("askprevmd", k), md).selectable(true)))
                })
        });
        let pager = (total > 1).then(|| {
            let caret = |id, path, to: usize, inert: bool, tip: String| {
                Button::new(eid(id, k)).ghost().xsmall().icon(Icon::empty().path(path)).tooltip(tip).disabled(inert).on_click(cx.listener(move |this, _, window, cx| {
                    this.ask_step(sid, idx, AskStep::Go(to), true, window, cx);
                }))
            };
            h_flex()
                .flex_none()
                .gap(z(SP_1))
                .text_size(z(TXT_SM))
                .text_color(p.muted)
                .child(caret("askprev", ph!("caret-left"), page.saturating_sub(1), page == 0, i.t("ask-prev-q")))
                .child(i.ta("ask-of", &[("position", (page + 1).into()), ("count", total.into())]))
                .child(caret("asknext", ph!("caret-right"), page + 1, last, i.t("ask-next-q")))
        });
        if self.chat_look {
            return self.questions_compact(shell, sid, idx, perm, pager.map(IntoElement::into_any_element), &p, cx);
        }
        v_flex()
            .id(eid("askcard", k))
            .debug_selector(|| "ask-card".into())
            .key_context("AskCard")
            .track_focus(shell.ask_focus())
            .w_full()
            .rounded(z(RAD_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.card)
            .overflow_hidden()
            .on_action(cx.listener(move |this, a: &AskPick, window, cx| this.ask_pick(sid, idx, a.0, window, cx)))
            .on_action(cx.listener(move |this, _: &AskUp, window, cx| this.ask_step(sid, idx, AskStep::Cursor { down: false }, false, window, cx)))
            .on_action(cx.listener(move |this, _: &AskDown, window, cx| this.ask_step(sid, idx, AskStep::Cursor { down: true }, false, window, cx)))
            // Enter: a multi-select toggles the highlighted option; a single-select goes on (⌘Enter always does).
            .on_action(cx.listener(move |this, _: &AskEnter, window, cx| {
                if multi {
                    this.ask_pick(sid, idx, cursor, window, cx);
                } else {
                    this.ask_step(sid, idx, AskStep::Next, false, window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &AskSubmit, window, cx| this.ask_step(sid, idx, AskStep::Next, false, window, cx)))
            .child(
                h_flex()
                    .items_start()
                    .gap(z(SP_3))
                    .px(z(SP_4))
                    .py(z(SP_3))
                    .bg(p.fill)
                    .child(div().flex_1().min_w_0().text_size(z(TXT_BASE)).text_color(p.text).child(x.question.clone()))
                    .children(pager)
                    .when_some(dismiss, |d, o| {
                        d.child(div().debug_selector(|| "ask-x".into()).child(Button::new(eid("askx", k)).ghost().xsmall().icon(Icon::empty().path(ph!("x"))).tooltip(i.t("ask-dismiss")).on_click(cx.listener(move |this, _, _, cx| this.ask_answer(sid, idx, o, cx)))))
                    }),
            )
            // The rows scroll inside the card when the form is long, with the same ceiling as a permission's body.
            .child(div().id(eid("askrows", k)).max_h(z(BODY_MAX + 120.)).overflow_y_scroll().children(rows))
            .child(
                h_flex()
                    .justify_end()
                    .gap(z(SP_2))
                    .px(z(SP_4))
                    .pt(z(SP_3))
                    .pb(z(SP_4))
                    .child(div().debug_selector(|| "ask-skip".into()).child(Button::new(eid("askskip", k)).small().outline().label(i.t("ask-skip")).on_click(cx.listener(move |this, _, window, cx| this.ask_step(sid, idx, AskStep::Skip, true, window, cx)))))
                    .child(
                        div().debug_selector(|| "ask-send".into()).child(
                            Button::new(eid("asksend", k))
                                .small()
                                .primary()
                                .label(i.t(if last { "ask-submit" } else { "ask-next" }))
                                .disabled(!ready)
                                .when(!ready, |b| b.tooltip(reason))
                                .on_click(cx.listener(move |this, _, window, cx| this.ask_step(sid, idx, AskStep::Next, true, window, cx))),
                        ),
                    ),
            )
            .into_any_element()
    }
}

impl Ui {
    /// The question form of card #734, compact: the position and the question on top, one row per option (its key in a small badge, the
    /// title on one line, the description beside it in smaller secondary text, a check when picked), "Other" as a field-like row, and a
    /// foot with the keys' hint at the left and Skip and Send, small, at the right. The rows scroll inside the form past
    /// [`crate::chat_look::ASK_ROWS_MAX`], so the form never grows past a fixed height.
    fn questions_compact<V: ShellActions + ShellReads>(&self, shell: &V, sid: u64, idx: usize, perm: &Permission, pager: Option<AnyElement>, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        use crate::chat_look::{ASK_ROWS_MAX, ASK_ROW_H};
        let i = shell.i18n();
        let (k, p, look) = (key(sid, idx), *p, self.look());
        let (total, page) = (perm.questions.len(), perm.page.min(perm.questions.len() - 1));
        let x = &perm.questions[page];
        let (last, multi, n, cursor) = (perm.is_last(), x.multi, x.options.len(), perm.cursor);
        let ready = if last { perm.unanswered().is_none() } else { perm.answered(page) };
        let reason = if perm.answered(page) { i.ta("ask-unanswered", &[("n", (perm.unanswered().unwrap_or(0) + 1).into())]) } else { i.t("ask-choose") };
        let dismiss = perm.options.iter().position(|o| o.kind.starts_with("reject"));
        let preview = perm.preview(page).map(str::to_string);
        let rows = x.options.iter().map(|(l, d)| (l.clone(), d.clone())).chain([(i.t("ask-other-row"), String::new())]).enumerate().map(|(o, (label, desc))| {
            let on = perm.is_picked(page, o);
            let (other, has_desc) = (o == n, !desc.is_empty());
            let badge = div()
                .debug_selector(move || format!("ask-key-{o}"))
                .flex_none()
                .size(z(SP_5 - SP_1))
                .rounded(z(look.ask_key_radius))
                .flex()
                .items_center()
                .justify_center()
                .text_size(z(TXT_SM))
                .when(on, |d| d.bg(p.text).text_color(p.content))
                .when(!on, |d| d.bg(p.fill).text_color(p.subtle))
                .when(o < 9, |d| d.child((o + 1).to_string()));
            let row = h_flex()
                .id(eid("askopt", k * 100 + o as u64))
                .debug_selector(move || format!("ask-opt-{o}"))
                .w_full()
                .min_w_0()
                .h(z(ASK_ROW_H))
                .flex_none()
                .items_center()
                .gap(z(SP_3))
                .px(z(SP_2))
                .rounded(z(look.ask_option_radius))
                .cursor_pointer()
                .text_size(z(TXT_BASE))
                .when(other, |d| d.border_1().border_color(p.line))
                .when(on || (multi && cursor == o), |d| d.bg(p.fill))
                .hover(move |st| st.bg(p.hover))
                .child(badge)
                .child(if other && on {
                    div().flex_1().min_w_0().child(input::Input::new(shell.ask_other()).small().appearance(false)).into_any_element()
                } else {
                    div().debug_selector(move || format!("ask-title-{o}")).flex_none().max_w(gpui::relative(0.6)).truncate().text_color(if other { p.subtle } else { p.text }).child(label).into_any_element()
                })
                .when(has_desc, |d| d.child(div().debug_selector(move || format!("ask-desc-{o}")).flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(p.subtle).child(desc)))
                .when(on && !other, |d| d.when(!has_desc, |d| d.child(div().flex_1())).child(div().debug_selector(move || format!("ask-check-{o}")).flex_none().child(icon(ph!("check"), 14., p.text))))
                .on_click(cx.listener(move |this, _, window, cx| this.ask_pick(sid, idx, o, window, cx)));
            v_flex().w_full().child(row).when_some(preview.clone().filter(|_| on && o < n), |d, md| {
                d.child(div().id(eid("askpv", k)).px(z(SP_3)).py(z(SP_2)).max_h(z(BODY_MAX)).overflow_y_scroll().text_size(z(TXT_MD)).text_color(p.muted).child(TextView::markdown(eid("askprevmd", k), md).selectable(true)))
            })
        });
        let x_btn = dismiss.map(|o| div().debug_selector(|| "ask-x".into()).child(Button::new(eid("askx", k)).ghost().xsmall().icon(Icon::empty().path(ph!("x"))).tooltip(i.t("ask-dismiss")).on_click(cx.listener(move |this, _, _, cx| this.ask_answer(sid, idx, o, cx)))));
        let question = div().debug_selector(|| "ask-question".into()).flex_1().min_w_0().text_size(z(TXT_BASE)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(x.question.clone());
        // Several questions: the position on its own small line, with the pager and the dismiss at the right. One question: the
        // dismiss sits beside the question itself.
        let head = if total > 1 {
            v_flex()
                .gap(z(SP_1))
                .child(
                    h_flex()
                        .items_center()
                        .gap(z(SP_1))
                        .child(div().debug_selector(|| "ask-position".into()).flex_1().min_w_0().text_size(z(TXT_MD)).text_color(p.subtle).child(i.ta("ask-position", &[("position", (page + 1).into()), ("count", total.into())])))
                        .children(pager)
                        .children(x_btn),
                )
                .child(question)
        } else {
            v_flex().child(h_flex().items_start().gap(z(SP_2)).child(question).children(x_btn))
        };
        v_flex()
            .id(eid("askcard", k))
            .debug_selector(|| "ask-card".into())
            .key_context("AskCard")
            .track_focus(shell.ask_focus())
            .w_full()
            .rounded(z(look.ask_radius))
            .border_1()
            .border_color(p.border)
            .bg(p.card)
            .overflow_hidden()
            .on_action(cx.listener(move |this, a: &AskPick, window, cx| this.ask_pick(sid, idx, a.0, window, cx)))
            .on_action(cx.listener(move |this, _: &AskUp, window, cx| this.ask_step(sid, idx, AskStep::Cursor { down: false }, false, window, cx)))
            .on_action(cx.listener(move |this, _: &AskDown, window, cx| this.ask_step(sid, idx, AskStep::Cursor { down: true }, false, window, cx)))
            .on_action(cx.listener(move |this, _: &AskEnter, window, cx| {
                if multi {
                    this.ask_pick(sid, idx, cursor, window, cx);
                } else {
                    this.ask_step(sid, idx, AskStep::Next, false, window, cx);
                }
            }))
            .on_action(cx.listener(move |this, _: &AskSubmit, window, cx| this.ask_step(sid, idx, AskStep::Next, false, window, cx)))
            .child(head.px(z(look.ask_pad)).pt(z(SP_3)).pb(z(SP_2)))
            // The rows sit half a padding in from the card, so an option's own padding lines its key up with the question.
            .child(div().id(eid("askrows", k)).debug_selector(|| "ask-rows".into()).px(z(look.ask_pad - SP_2)).max_h(z(ASK_ROW_H * ASK_ROWS_MAX)).overflow_y_scroll().child(v_flex().w_full().gap(z(look.ask_option_gap)).children(rows)))
            .child(
                h_flex()
                    .debug_selector(|| "ask-foot".into())
                    .items_center()
                    .gap(z(SP_2))
                    .px(z(look.ask_pad))
                    .pt(z(SP_2))
                    .pb(z(SP_3))
                    .child(div().debug_selector(|| "ask-hint".into()).flex_1().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.subtle).child(i.t(if multi { "ask-hint-multi" } else { "ask-hint" })))
                    .child(div().debug_selector(|| "ask-skip".into()).flex_none().child(Button::new(eid("askskip", k)).small().ghost().when(look.pill_buttons, gpui::Styled::rounded_full).label(i.t("ask-skip")).on_click(cx.listener(move |this, _, window, cx| this.ask_step(sid, idx, AskStep::Skip, true, window, cx)))))
                    .child(
                        div().debug_selector(|| "ask-send".into()).flex_none().child(
                            Button::new(eid("asksend", k))
                                .small()
                                .primary()
                                .when(look.pill_buttons, gpui::Styled::rounded_full)
                                .label(i.t(if last { "ask-submit" } else { "ask-next" }))
                                .disabled(!ready)
                                .when(!ready, |b| b.tooltip(reason))
                                .on_click(cx.listener(move |this, _, window, cx| this.ask_step(sid, idx, AskStep::Next, true, window, cx))),
                        ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perm(tool: Option<&str>, command: Option<&str>) -> Permission {
        serde_json::from_value(serde_json::json!({"rpc_id": 1, "title": "t", "command": command, "answer": null, "tool": tool, "options": []})).unwrap()
    }

    #[test]
    fn the_tool_picks_the_layout() {
        assert_eq!(tool_kind(&perm(Some("Bash"), Some("ls"))), ToolKind::Command);
        assert_eq!(tool_kind(&perm(Some("Edit"), None)), ToolKind::Edit);
        assert_eq!(tool_kind(&perm(Some("MultiEdit"), None)), ToolKind::Edit);
        assert_eq!(tool_kind(&perm(Some("mcp__github__create_issue"), Some("{}"))), ToolKind::Mcp);
        assert_eq!(tool_kind(&perm(None, Some("ls"))), ToolKind::Command, "an adapter that names no tool but sends a command");
        assert_eq!(tool_kind(&perm(Some("WebFetch"), None)), ToolKind::Other);
        assert_eq!(tool_kind(&perm(None, None)), ToolKind::Other);
    }

    #[test]
    fn an_mcp_tool_name_splits_into_server_and_tool() {
        assert_eq!(mcp_parts("mcp__github__create_issue"), ("github".into(), "create_issue".into()));
        assert_eq!(mcp_parts("mcp__moe__board__move"), ("moe".into(), "board__move".into()));
        assert_eq!(mcp_parts("mcp__lonely"), (String::new(), "lonely".into()));
    }

    #[test]
    fn the_fade_is_for_bodies_that_can_pass_the_ceiling() {
        assert!(!tall("ls -la"));
        assert!(tall(&"line\n".repeat(12)));
        assert!(tall(&"x".repeat(1000)));
    }
}
