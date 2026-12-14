use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, div,
    relative};
use gpui::component::button::Button;
use crate::shimmer::ShimmerText;
use gpui::component::text::TextView;
use gpui::component::{Icon, h_flex, v_flex};
use moe_core::{Decision, Item, Next, Segment, Step, StepStatus, Tool};

use crate::app::{Moe, TranscriptView};
use moe_host::plugin_glue::decision_text;
use crate::ph;
use moe_host::session::ago;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, SP_4, SP_5, RAD_SM, RAD_MD, RAD_LG, TXT_SM, TXT_MD, TXT_BASE, LEAD_MD, LEAD_BASE, GLYPH_LG};
use super::*;

/// Detects legacy saved duplicate error strings (`"{msg}\n\n**Error:** {msg}"` or `"**Error:** {msg}"`).
pub(super) fn legacy_error_text(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("**Error:** ") {
        let rest = rest.trim();
        return (!rest.is_empty()).then_some(rest);
    }
    let (before, after) = trimmed.split_once("\n\n**Error:** ")?;
    let (before, after) = (before.trim(), after.trim());
    (before == after && !after.is_empty()).then_some(after)
}

impl Moe {
    pub(super) fn item(&self, s: &dyn SessionRead, idx: usize, it: &Item, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let k = key(s.id(), idx);
        let sid = s.id();
        let p = *p;
        match it {
            Item::User { text, system: Some(kind), .. } => {
                // Moe's own messages to the agent: one compact, expandable row.
                let open = self.open.contains(&(sid, idx));
                let label = match kind.as_str() {
                    "orchestrator" => i.t("sys-orchestrator"),
                    "worker" => i.t("sys-worker"),
                    k if k.starts_with("plugin:") => format!("{} · {}", &k[7..], text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim_start_matches(['>', ' '])),
                    _ => text.lines().next().unwrap_or_default().trim_start_matches("[moe] ").to_string(),
                };
                let more = kind != "note" || text.lines().count() > 1;
                // "[moe] card #N … moved A → B: note" reads as a card; queued notes (joined with
                // "\n[moe] ") get one card each. Any other line keeps the compact row.
                let moves: Vec<Option<moe_host::moe_cards::Moved>> = if kind == "note" {
                    text.split("\n[moe] ").enumerate().map(|(n, seg)| moe_host::moe_cards::moved(&if n == 0 { seg.to_string() } else { format!("[moe] {seg}") })).collect()
                } else {
                    vec![]
                };
                let mcards: Vec<moe_host::moe_cards::MoeCard> = if !moves.is_empty() && moves.iter().all(Option::is_some) {
                    moves
                        .into_iter()
                        .flatten()
                        .map(|m| moe_host::moe_cards::MoeCard {
                            icon: ph!("columns"),
                            key: "mc-moved".into(),
                            args: vec![("n", format!("#{}", m.id))],
                            title: Some(m.title),
                            lane: Some((m.from, m.to)),
                            detail: m.note,
                            failed: false,
                            live: false,
                            target: Some(moe_host::moe_cards::Target::Card(m.id)),
                        })
                        .collect()
                } else {
                    vec![]
                };
                if !mcards.is_empty() {
                    let cards: Vec<AnyElement> = mcards.iter().enumerate().map(|(n, c)| self.moe_card_header(c, k.wrapping_add(n as u64 * 1_000_003), open, sid, idx, &p, cx)).collect();
                    return v_flex().w_full().gap(z(SP_2)).children(cards).into_any_element();
                }
                v_flex()
                    .w_full()
                    .gap(z(SP_2))
                    .child(
                        h_flex()
                            .id(eid("sys", k))
                            .gap(z(SP_2))
                            .min_w_0()
                            .text_size(z(TXT_BASE))
                            .text_color(p.subtle)
                            .when(more, |d| d.cursor_pointer().hover(move |st| st.text_color(p.muted)).on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, idx, cx))))
                            .child(icon(if kind == "note" { ph!("lightning") } else if kind.starts_with("plugin:") { ph!("chat-circle") } else { ph!("tree-structure") }, 14., p.subtle))
                            .child(div().min_w_0().truncate().child(label))
                            .when(more, |d| d.child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 13., p.subtle))),
                    )
                    .child(reveal(
                        eid("sysc", k),
                        open && more,
                        div().ml(z(SP_5)).pl(z(SP_3)).border_l_2().border_color(p.line).text_size(z(TXT_MD)).line_height(z(LEAD_MD)).text_color(p.muted).child(self.md_view(eid("sysmd", k), text, cx)),
                    ))
                    .into_any_element()
            }
            Item::User { text, images, files, at, .. } => {
                let ago_text = (*at > 0).then(|| ago(std::time::UNIX_EPOCH + Duration::from_secs(*at)));
                let copy_text = text.clone();
                let act = |id: &'static str, ic: &'static str, tip: String| {
                    div()
                        .id(eid(id, k))
                        .size(z(SP_5))
                        .rounded(z(RAD_SM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |st| st.bg(p.hover))
                        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
                        .child(icon(ic, 16., p.subtle))
                };
                v_flex()
                    .group("umsg")
                    .w_full()
                    .items_end()
                    .gap(z(SP_1))
                    .child(self.user_bubble(eid("umd", k), text, images, files, &p, cx))
                    // Claude's footer under your message, on hover: time, fork, retry, edit, copy.
                    .child(
                        h_flex()
                            .invisible()
                            .group_hover("umsg", gpui::Styled::visible)
                            .gap(z(SP_1))
                            .text_size(z(TXT_MD))
                            .text_color(p.subtle)
                            .when_some(ago_text, |d, a| d.child(div().pr(z(SP_2)).child(i.ta("ago", &[("t", a.into())]))))
                            .child(act("u-fork", ph!("git-fork"), i.t("u-fork")).on_click(cx.listener(move |this, _, _, cx| this.fork_at(sid, idx, cx))))
                            .child(act("u-rewind", ph!("clock"), i.t("u-rewind")).on_click(cx.listener(move |this, _, window, cx| this.open_rewind_dialog(sid, idx, window, cx))))
                            .child(act("u-retry", ph!("arrow-clockwise"), i.t("u-retry")).on_click(cx.listener(move |this, _, _, cx| this.retry(sid, idx, cx))))
                            .child(act("u-edit", ph!("pencil-simple"), i.t("u-edit")).on_click(cx.listener(move |this, _, window, cx| this.edit_message(sid, idx, window, cx))))
                            .child(act("u-copy", ph!("copy-simple"), i.t("u-copy")).on_click(cx.listener(move |_, _, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_text.clone()))))),
                    )
                    .into_any_element()
            }
            Item::Agent { text, images } => {
                // Legacy sessions saved duplicate rate-limit / API error text inside Item::Agent: render them with the nice error card too.
                if images.is_empty()
                    && let Some(err_msg) = legacy_error_text(text)
                {
                    return self.error_card(s, idx, err_msg, &p, cx);
                }
                let copy_code = i.t("act-copy-content");
                // Only a cache entry for this exact text: one warmed at an earlier chunk would draw the answer cut (card #645).
                // Card #621: while the answer is being revealed only its first `shown` bytes are drawn (the whole text otherwise).
                let text = &text[..self.revealed_len(sid, idx, text)];
                let segs = self.get_cached_segments(sid, idx).filter(|_| self.has_cached_segments(sid, idx, text.len())).unwrap_or_else(|| Arc::new(moe_core::segments(text)));
                let live = self.voice_is_live(s, idx);
                let face = self.voice_avatar(sid, live, moe_ui::avatar::Character::Moe, 26., cx);
                let body = v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_2))
                    .text_size(z(TXT_BASE))
                    .line_height(z(LEAD_BASE))
                    // Keep rich items in the transcript while Markdown arrives in engine chunks.
                    .children(segs.iter().enumerate().map(|(n, seg)| match seg {
                        // The id is stable: the row is redrawn (list splice) when the text grows, so the view keeps its state and the tip's fade plays.
                        Segment::Text(t) => self.md_view(gpui::ElementId::Name(format!("md-{}", k * 64 + n as u64).into()), t, cx)
                            // The tip's fade: only with the reveal on, which keeps asking for frames until it has played out (card #621).
                            .stream_fade(self.ui.reveal_on)
                            .code_block_actions({
                                let copy_code = copy_code.clone();
                                move |block, _, _| {
                                    let code = block.code().to_string();
                                    Button::new("copy-code").ghost().xsmall().icon(Icon::empty().path(ph!("copy-simple")))
                                        .tooltip(copy_code.clone())
                                        .on_click(move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.clone())))
                                }
                            })
                            .into_any_element(),
                        Segment::Chart(c) => chart_view(c, k * 64 + n as u64, &p),
                        Segment::Svg(svg) => svg_view(svg, 420.),
                        Segment::Mermaid(src) => mermaid_view(src, &p, cx.theme().mono_font_family.clone()),
                    }))
                    .when(!images.is_empty(), |d| d.child(h_flex().gap(z(SP_2)).flex_wrap().children(images.iter().map(|im| self.thumb(im, 360., &p)))));
                // The chibi beside the answer (card #626): alive for the newest one, a still frame for the rest.
                h_flex().w_full().min_w_0().items_start().gap(z(SP_3)).child(div().flex_none().pt(z(SP_1)).child(face)).child(body).into_any_element()
            }
            Item::BotReply { name, avatar, text, .. } => {
                // A bot's answer (card #616): its avatar and name above the text, the conversation's own agent is not the author.
                let badge = avatar.clone().filter(|a| !a.trim().is_empty()).unwrap_or_else(|| name.chars().next().map_or_default(|c| c.to_uppercase().to_string()));
                // Moe and Fujoshi are drawn (card #626); other bots keep their letter or emoji.
                let chibi = super::avatars::is_chibi(name).then(|| {
                    let live = self.voice_is_live(s, idx);
                    self.voice_avatar(sid, live, moe_ui::avatar::Character::of_bot(name), 26., cx)
                });
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap(z(SP_2))
                    .child(
                        h_flex()
                            .gap(z(SP_2))
                            .items_center()
                            .child(match chibi {
                                Some(c) => c,
                                None => div().size(z(SP_5)).rounded_full().bg(p.card).border_1().border_color(p.border).flex().items_center().justify_center().text_size(z(TXT_MD)).child(badge).into_any_element(),
                            })
                            .child(div().text_size(z(TXT_BASE)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.muted).child(format!("@{name}"))),
                    )
                    .child(div().text_size(z(TXT_BASE)).line_height(z(LEAD_BASE)).child(self.md_view(eid("botmd", k), text, cx)))
                    .into_any_element()
            }
            Item::Thought { text } => self.thought(s, idx, text, &p, cx),
            Item::Tool(t) => self.tool(s, idx, t, &p, cx),
            Item::Plan(steps) => self.plan(k, steps, &p),
            Item::Permission(perm) => self.permission(sid, idx, perm, &p, cx),
            Item::Orchestrator { decision: Decision::Done, .. } => div().into_any_element(),
            Item::Orchestrator { decision, sent } => {
                let color = match decision {
                    Decision::Done => p.green,
                    Decision::Continue(Next::FixNow { .. }) => p.red,
                    Decision::Continue(Next::Verify) => p.amber,
                    Decision::Continue(_) => p.acc,
                    Decision::Stop { .. } => p.subtle,
                };
                h_flex()
                    .gap(z(SP_2))
                    .text_size(z(TXT_MD))
                    .text_color(color)
                    .child(icon(ph!("tree-structure"), 14., color))
                    .child(div().flex_1().min_w_0().child(decision_text(i, decision)))
                    .when(matches!(decision, Decision::Continue(_)) && !*sent, |d| {
                        d.child(Button::new(eid("orch-send", k)).primary().xsmall().label(i.t("orch-send")).on_click(cx.listener(move |this, _, _, cx| this.send_suggestion(sid, idx, cx))))
                    })
                    .into_any_element()
            }
            Item::Artifact { id, version } => self.artifact_card(s, id, *version, &p, cx),
            Item::Compact { done: false, idle, .. } => h_flex()
                .gap(z(SP_2))
                .text_size(z(TXT_BASE))
                .text_color(p.subtle)
                .child(thinking_glyph(eid("cglyph", k), p.acc))
                .child(ShimmerText::new(self.i18n.t(if *idle { "compacting-idle" } else { "compacting" })).id(eid("compact-sh", k)).highlight_color(p.text).duration(Duration::from_millis(3000)))
                .into_any_element(),
            Item::Compact { from, to, idle, .. } => {
                let saved = to.and_then(|t| (*from > t).then_some(*from - t));
                let label = match (*idle, saved, *from) {
                    (true, Some(s), _) => self.i18n.ta("compacted-idle-saved", &[("tokens", tokens_text(s).into())]),
                    (true, None, f) if f > 0 => self.i18n.ta("compacted-idle-from", &[("tokens", tokens_text(f).into())]),
                    (true, None, _) => self.i18n.t("compacted-idle"),
                    (false, Some(s), _) => self.i18n.ta("compacted-saved", &[("tokens", tokens_text(s).into())]),
                    (false, None, f) if f > 0 => self.i18n.ta("compacted-from", &[("tokens", tokens_text(f).into())]),
                    (false, None, _) => self.i18n.t("compacted"),
                };
                h_flex()
                    .gap(z(SP_2))
                    .py(z(SP_1))
                    .child(div().flex_1().h(z(1.)).bg(p.line))
                    .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(label))
                    .child(div().flex_1().h(z(1.)).bg(p.line))
                    .into_any_element()
            }
            Item::Migrated { from, to } => h_flex()
                .gap(z(SP_2))
                .py(z(SP_1))
                .child(div().flex_1().h(z(1.)).bg(p.line))
                .child(
                    h_flex()
                        .gap(z(SP_2))
                        .items_center()
                        .text_size(z(TXT_MD))
                        .text_color(p.subtle)
                        .child(icon(ph!("arrows-left-right"), 12., p.subtle))
                        .child(self.i18n.ta("migrated-divider", &[("from", from.clone().into()), ("to", to.clone().into())])),
                )
                .child(div().flex_1().h(z(1.)).bg(p.line))
                .into_any_element(),
            Item::Chapter { title } => h_flex()
                .w_full()
                .gap(z(SP_2))
                .py(z(SP_1))
                .child(div().flex_1().h(z(1.)).bg(p.line))
                .child(
                    div()
                        .min_w_0()
                        .whitespace_normal()
                        .text_center()
                        .text_size(z(TXT_SM))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.subtle)
                        .child(title.clone()),
                )
                .child(div().flex_1().h(z(1.)).bg(p.line))
                .into_any_element(),
            Item::Error { text } => self.error_card(s, idx, text, &p, cx),
            Item::TurnEnd { secs, stop } => {
                let plan = self.items_of(s).range(0..idx).rev().take_while(|x| !matches!(x, Item::User { .. })).find_map(|x| if let Item::Plan(p) = x { Some(p) } else { None });
                h_flex()
                    .gap(z(SP_2))
                    .text_size(z(TXT_MD))
                    .text_color(p.subtle)
                    .child(i.ta("worked-for", &[("secs", secs_text(*secs).into())]))
                    .when_some(plan, |d, plan| {
                        let done = plan.iter().filter(|x| x.status == StepStatus::Done).count();
                        d.child("›").child(i.ta("steps", &[("done", done.into()), ("total", plan.len().into())]))
                    })
                    .when(stop != "end_turn", |d| d.child("·").child(stop.clone()))
                    .into_any_element()
            }
        }
    }

    /// Styled, deduplicated error callout (rate limits, connection failures, turn errors).
    fn error_card(&self, s: &dyn SessionRead, idx: usize, text: &str, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let (sid, k, p) = (s.id(), key(s.id(), idx), *p);
        let lower = text.to_lowercase();
        let is_limit = lower.contains("limit") || lower.contains("credits") || lower.contains("quota") || lower.contains("rate");
        let is_conn = lower.contains("exited") || lower.contains("connect") || lower.contains("timed out") || lower.contains("network");
        let (headline, tone, ic) = if moe_core::sleep::is_context_limit(text) {
            (i.t("err-context"), p.amber, ph!("warning-circle"))
        } else if is_limit {
            (i.t("err-rate-limit"), p.amber, ph!("clock"))
        } else if is_conn {
            (i.t("err-connection"), p.red, ph!("warning-circle"))
        } else {
            (i.t("err-generic"), p.red, ph!("warning-circle"))
        };
        let parts: Vec<&str> = text.split(" · ").map(str::trim).filter(|s| !s.is_empty()).collect();
        let (main_msg, meta) = match parts.split_first() {
            Some((first, rest)) if !rest.is_empty() => ((*first).to_string(), rest.iter().map(|x| (*x).to_string()).collect::<Vec<_>>()),
            _ => (text.trim().to_string(), vec![]),
        };
        let retry_idx = (!s.running()).then(|| {
            self.items_of(s).rposition_in(0..idx, |it| matches!(it, Item::User { system: None, .. }))
        }).flatten();
        let copy_str = text.trim().to_string();
        h_flex()
            .w_full()
            .items_start()
            .gap(z(SP_3))
            .px(z(SP_4))
            .py(z(SP_3))
            .rounded(z(RAD_LG))
            .border_1()
            .border_color(tone.opacity(0.32))
            .bg(tone.opacity(if p.dark { 0.09 } else { 0.06 }))
            .child(
                div()
                    .size(z(GLYPH_LG))
                    .flex_none()
                    .rounded(z(RAD_MD))
                    .bg(tone.opacity(0.16))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(ic, IC_SM, tone)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_1))
                    .child(div().text_size(z(TXT_BASE)).font_weight(FontWeight::SEMIBOLD).text_color(tone).child(headline))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(z(TXT_BASE))
                            .line_height(z(LEAD_MD))
                            .text_color(p.text)
                            .child(TextView::markdown(eid("errmsg", k), main_msg).selectable(true)),
                    )
                    .when(!meta.is_empty(), |d| {
                        d.child(
                            h_flex()
                                .pt(z(SP_1))
                                .gap(z(SP_2))
                                .flex_wrap()
                                .children(meta.into_iter().map(|tag| {
                                    div()
                                        .px(z(SP_2))
                                        .py(z(SP_1))
                                        .rounded(z(RAD_SM))
                                        .bg(tone.opacity(0.13))
                                        .text_size(z(TXT_SM))
                                        .text_color(p.muted)
                                        .child(tag)
                                })),
                        )
                    }),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap(z(SP_1))
                    .when_some(retry_idx, |d, uidx| {
                        d.child(
                            cds_icon_btn(eid("err-retry", k), ph!("arrow-clockwise"), IC_SM, false, true, i.t("u-retry"), p)
                                .size(z(SP_5))
                                .on_click(cx.listener(move |this, _, _, cx| this.retry(sid, uidx, cx))),
                        )
                    })
                    .child(
                        cds_icon_btn(eid("err-copy", k), ph!("copy-simple"), IC_SM, false, true, i.t("u-copy"), p)
                            .size(z(SP_5))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_str.clone()));
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Thought disclosure: hidden when empty & settled (cleans up legacy empty thoughts),
    /// shimmering live while streaming, and always expandable with selectable Markdown body.
    fn thought(&self, s: &dyn SessionRead, idx: usize, text: &str, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let (sid, k, p) = (s.id(), key(s.id(), idx), *p);
        let trimmed = text.trim();
        let streaming = s.running() && idx + 1 == self.items_of(s).len();
        if trimmed.is_empty() && !streaming {
            return div().into_any_element();
        }
        let expanded = self.thinking_expanded || self.view_mode != TranscriptView::Normal;
        let open = !trimmed.is_empty() && ((streaming || expanded) ^ self.open.contains(&(sid, idx)));
        let preview = |t: &str, last: bool| {
            let mut parts = t.split('\n').map(str::trim).filter(|x| !x.is_empty());
            let x = if last { parts.next_back() } else { parts.next() };
            x.map_or_else(|| i.t("thought"), str::to_string)
        };
        let label: AnyElement = if streaming && trimmed.is_empty() {
            div().min_w_0().truncate().child(thinking_verb_label(eid("think-verbs", k), i.lang, self.thinking_seed(s), p.text)).into_any_element()
        } else if streaming {
            div()
                .min_w_0()
                .truncate()
                .child(ShimmerText::new(preview(trimmed, true)).id(eid("think-sh", k)).highlight_color(p.text).duration(Duration::from_millis(3000)))
                .into_any_element()
        } else if open {
            div().min_w_0().truncate().child(i.t("thought")).into_any_element()
        } else {
            h_flex()
                .min_w_0()
                .gap(z(SP_2))
                .child(div().flex_none().text_color(p.muted).child(i.t("thought")))
                .child(div().min_w_0().truncate().text_color(p.subtle).child(preview(trimmed, false)))
                .into_any_element()
        };
        v_flex()
            .w_full()
            .child(
                h_flex()
                    .id(eid("th", k))
                    .gap(z(SP_2))
                    .py(z(SP_1))
                    .min_w_0()
                    .text_size(z(TXT_BASE))
                    .line_height(z(LEAD_MD))
                    .text_color(p.subtle)
                    .child(label)
                    .when(!trimmed.is_empty(), |d| {
                        d.cursor_pointer()
                            .hover(move |st| st.text_color(p.text))
                            .child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, IC_SM, p.subtle))
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, idx, cx)))
                    }),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .id(eid("thb", k))
                        .mt(z(SP_1))
                        .ml(z(SP_1))
                        .pl(z(SP_3))
                        .max_h(z(260.))
                        .overflow_y_scroll()
                        .border_l_2()
                        .border_color(p.line)
                        .text_size(z(TXT_BASE))
                        .line_height(z(LEAD_MD))
                        .text_color(p.muted)
                        .child(self.md_view(eid("thmd", k), trimmed, cx)),
                )
            })
            .into_any_element()
    }

    /// A disclosure for consecutive tool calls. The live group shows its current step.
    pub(super) fn steps(&self, s: &dyn SessionRead, from: usize, to: usize, p: &Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let (sid, k, p) = (s.id(), key(s.id(), from), *p);
        let win = self.items_of(s);
                let tools: Vec<&Tool> = win.range(from..to).filter_map(|x| if let Item::Tool(t) = x { Some(t) } else { None }).collect();
        // The turn this group belongs to ended if a TurnEnd follows before the next user message.
        let ended = win.skip_to(to).take_while(|x| !matches!(x, Item::User { .. })).find_map(|x| if let Item::TurnEnd { secs, .. } = x { Some(*secs) } else { None });
        // Only the newest group is live; earlier ones in a running turn are settled.
        let live = ended.is_none() && s.running() && to == win.len();
        // Groups share the first row's transcript index, but disclosure states are independent.
        let group = usize::MAX - 4 - from;
        let open = self.open.contains(&(sid, group)) ^ (self.view_mode == TranscriptView::Verbose);
        let base = format!("{}/", s.cwd().display());
        // Claude: live → the current step, shimmering; settled → a summary of what was done
        // ("Ran 4 commands, read 2 files, used backboard"). Time only past a minute.
        let label: AnyElement = if live {
            let current = tools.last().map(|t| tool_label(i, t, &base, &p, &eid("steps-sh", k)));
            let secs = s.turn_started().map_or(0, |t| t.elapsed().as_secs());
            h_flex()
                .gap(z(SP_2))
                .min_w_0()
                .children(current)
                .when(secs >= 60, |d| d.child(div().text_color(p.subtle).child(secs_text(secs))))
                .into_any_element()
        } else {
            let mut text = steps_summary(i, &tools);
            if let Some(secs) = ended.filter(|s| *s >= 60) {
                text = format!("{text} · {}", secs_text(secs));
            }
            div().min_w_0().truncate().child(text).into_any_element()
        };
        let header = h_flex()
            .id(eid("steps", k))
            .gap(z(SP_2))
            .rounded(z(RAD_SM))
            .py(z(SP_1))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .line_height(z(LEAD_MD))
            .text_color(if open { p.text } else { p.muted })
            .hover(move |st| st.bg(p.hover).text_color(p.text))
            .child(label)
            .child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 14., p.subtle))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, group, cx)));
        let mut list = v_flex().pt(z(SP_1)).pl(z(SP_3)).gap(z(SP_1)).border_l_1().border_color(p.line);
        if open {
            for (n, it) in win.range(from..to).enumerate() {
                if let Item::Tool(t) = it {
                    list = list.child(self.tool(s, from + n, t, &p, cx));
                }
            }
        }
        v_flex().w_full().child(header).child(reveal(eid("stepsc", key(sid, from)), open, list)).into_any_element()
    }

    /// The plan card with a progress ring like Antigravity's, steps like Claude's task list.
    pub(super) fn plan(&self, k: u64, steps: &[Step], p: &Pal) -> AnyElement {
        let i = &self.i18n;
        let p = *p;
        let done = steps.iter().filter(|s| s.status == StepStatus::Done).count();
        let total = steps.len().max(1);
        let (from, to) = (done.saturating_sub(1) as f32 / total as f32, done as f32 / total as f32);
        v_flex()
            .gap(z(SP_1))
            .p(z(SP_4))
            .rounded(z(RAD_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.card)
            .child(
                h_flex()
                    .gap(z(SP_2))
                    .text_size(z(TXT_BASE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(ph!("list-checks"), 15., p.muted))
                    .child(i.t("plan"))
                    .child(div().flex_1())
                    .child(div().text_color(p.subtle).font_weight(FontWeight::NORMAL).child(i.ta("steps", &[("done", done.into()), ("total", steps.len().into())]))),
            )
            .child(
                div().h(z(SP_1)).my(z(SP_1)).w_full().rounded_full().bg(p.fill).child(div().h_full().rounded_full().bg(p.green).with_animation(
                    eid("planbar", k * 100 + done as u64),
                    moe_ui::motion::timed(moe_ui::motion::FILL),
                    move |el, v| el.w(relative(from + (to - from) * v)),
                )),
            )
            .children(steps.iter().enumerate().map(|(n, st)| {
                let marker: AnyElement = match st.status {
                    StepStatus::Done => crate::view::status_icon("", 15., moe_ui::status::Status::Ok, &p),
                    StepStatus::Running => crate::view::status_icon(eid("stepsp", k * 100 + n as u64), 15., moe_ui::status::Status::Running, &p),
                    StepStatus::Pending => div().size(z(SP_3)).m(z(SP_1)).rounded_full().border_1().border_color(p.subtle).into_any_element(),
                };
                h_flex()
                    .gap(z(SP_2))
                    .h(z(GLYPH_LG))
                    .text_size(z(TXT_BASE))
                    .child(div().w(z(SP_4)).flex().justify_center().child(marker))
                    .child(div().when(st.status == StepStatus::Done, |d| d.line_through().text_color(p.subtle)).when(st.status == StepStatus::Running, |d| d.font_weight(FontWeight::MEDIUM)).child(st.content.clone()))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn legacy_error_text_deduplicates_and_preserves_normal_text() {
        let dup = "You've hit your 5-hour limit · resets 9pm\n\n**Error:** You've hit your 5-hour limit · resets 9pm";
        assert_eq!(super::legacy_error_text(dup), Some("You've hit your 5-hour limit · resets 9pm"));
        assert_eq!(super::legacy_error_text("**Error:** Connection lost"), Some("Connection lost"));
        assert_eq!(super::legacy_error_text("Normal answer\n\n**Error:** Different"), None);
        assert_eq!(super::legacy_error_text("Just normal markdown"), None);
    }
}
