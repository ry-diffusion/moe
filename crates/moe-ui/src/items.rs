//! The transcript's rows as `impl Ui` (card #660): one item of the chat (a message, a thought, a plan, an error, a divider), a step group, and
//! the user's bubble. What needs the shell (open rows, the view mode, the card of a permission, a message's actions) goes through
//! [`ShellReads`] and [`ShellActions`]; the shell passes itself as `shell` (the same borrow `tool` and `artifact_card` take).

use std::sync::Arc;
use std::time::Duration;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::text::TextView;
use gpui::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui::{div, prelude::*, relative, AnimationExt as _, AnyElement, Context, ElementId, FontWeight, IntoElement};
use moe_core::{ph, Decision, Img, Item, Next, Segment, Step, StepStatus, Tool};
use moe_i18n::I18n;
use moe_proto::SessionRead;

use crate::artifacts::{chart_view, mermaid_view, svg_view};
use crate::chat::legacy_error_text;
use crate::kit::{cds_icon_btn, eid, icon, key, reveal, secs_text, thinking_glyph, thinking_verb_label, tokens_text};
use crate::shell::{ShellActions, ShellReads};
use crate::shimmer::ShimmerText;
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_LG, LEAD_BASE, LEAD_MD, RAD_LG, RAD_MD, RAD_SM, SP_1, SP_2, SP_3, SP_4, SP_5, TXT_BASE, TXT_MD, TXT_SM};
use crate::tools::{steps_summary, tool_label};
use crate::ui::{TranscriptView, Ui};

const IC_SM: f32 = 14.;

impl Ui {
    pub fn item<V: ShellActions + ShellReads>(&self, i: &I18n, shell: &V, s: &dyn SessionRead, idx: usize, it: &Item, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let k = key(s.id(), idx);
        let sid = s.id();
        let p = *p;
        match it {
            Item::User { text, system: Some(kind), .. } => {
                // Moe's own messages to the agent: one compact, expandable row.
                let open = shell.is_open(sid, idx);
                let label = match kind.as_str() {
                    "orchestrator" => i.t("sys-orchestrator"),
                    "worker" => i.t("sys-worker"),
                    k if k.starts_with("plugin:") => format!("{} · {}", &k[7..], text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim_start_matches(['>', ' '])),
                    _ => text.lines().next().unwrap_or_default().trim_start_matches("[moe] ").to_string(),
                };
                // "[moe] task … finished": one short line per run, which leads to the run's card (card #856, ADR 0121). The card says
                // the rest; the paths and the error lines stay in the message the agent got.
                if kind == "note"
                    && let Some(notes) = moe_core::tasks::record::notes(text)
                {
                    let items = shell.items_of(s);
                    let lines = notes.iter().enumerate().map(|(n, note)| {
                        let go = crate::task_card::call_of(items, idx, &note.id).map(|at| {
                            let me = cx.entity();
                            std::rc::Rc::new(move |_: &mut gpui::Window, cx: &mut gpui::App| me.update(cx, |this, cx| this.reveal_item(sid, at, cx))) as std::rc::Rc<dyn Fn(&mut gpui::Window, &mut gpui::App)>
                        });
                        crate::task_card::note_row(i, note, k.wrapping_add(n as u64 * 1_000_003), &p, go)
                    });
                    return v_flex().w_full().gap(z(SP_1)).children(lines.collect::<Vec<_>>()).into_any_element();
                }
                let more = kind != "note" || text.lines().count() > 1;
                // "[moe] card #N … moved A → B: note" reads as a card; queued notes (joined with
                // "\n[moe] ") get one card each. Any other line keeps the compact row.
                let moves: Vec<Option<moe_core::moe_cards::Moved>> = if kind == "note" {
                    text.split("\n[moe] ").enumerate().map(|(n, seg)| moe_core::moe_cards::moved(&if n == 0 { seg.to_string() } else { format!("[moe] {seg}") })).collect()
                } else {
                    vec![]
                };
                let mcards: Vec<moe_core::moe_cards::MoeCard> = if !moves.is_empty() && moves.iter().all(Option::is_some) {
                    moves
                        .into_iter()
                        .flatten()
                        .map(|m| moe_core::moe_cards::MoeCard {
                            icon: ph!("columns"),
                            key: "mc-moved".into(),
                            args: vec![("n", shell.card_code(m.id))],
                            title: Some(m.title),
                            lane: Some((m.from, m.to)),
                            detail: m.note,
                            failed: false,
                            live: false,
                            target: Some(moe_core::moe_cards::Target::Card(m.id)),
                        })
                        .collect()
                } else {
                    vec![]
                };
                if !mcards.is_empty() {
                    let cards: Vec<AnyElement> = mcards.iter().enumerate().map(|(n, c)| self.moe_card_header(i, c, k.wrapping_add(n as u64 * 1_000_003), open, sid, idx, &p, cx)).collect();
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
                let ago_text = (*at > 0).then(|| if self.chat_look { Self::message_date(i, shell, *at) } else { i.ta("ago", &[("t", shell.ago(std::time::UNIX_EPOCH + Duration::from_secs(*at)).into())]) });
                let copy_text = text.clone();
                let act = |id: &'static str, ic: &'static str, tip: String| {
                    div()
                        .id(eid(id, k))
                        .debug_selector(move || id.to_string())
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
                // The footer under your message: the date, fork, rewind, retry, edit, copy.
                let actions = |cx: &mut Context<V>| {
                    h_flex()
                        .gap(z(SP_1))
                        .text_size(z(TXT_MD))
                        .text_color(p.subtle)
                        .when_some(ago_text.clone(), |d, a| d.child(div().debug_selector(|| "u-date".into()).pr(z(SP_2)).child(a)))
                        .child(act("u-fork", ph!("git-fork"), i.t("u-fork")).on_click(cx.listener(move |this, _, _, cx| this.fork_at(sid, idx, cx))))
                        .child(act("u-rewind", ph!("clock"), i.t("u-rewind")).on_click(cx.listener(move |this, _, window, cx| crate::dialogs::open_rewind_dialog(this, sid, idx, window, cx))))
                        .child(act("u-retry", ph!("arrow-clockwise"), i.t("u-retry")).on_click(cx.listener(move |this, _, _, cx| this.retry(sid, idx, cx))))
                        .child(act("u-edit", ph!("pencil-simple"), i.t("u-edit")).on_click(cx.listener(move |this, _, window, cx| this.edit_message(sid, idx, window, cx))))
                        .child(act("u-copy", ph!("copy-simple"), i.t("u-copy")).on_click(cx.listener({
                            let copy_text = copy_text.clone();
                            move |_, _, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_text.clone()))
                        })))
                };
                if self.chat_look {
                    // The actions exist only while the pointer is over the message (card #734). Their row keeps its height either way, so
                    // nothing moves when they come and go.
                    let hovered = self.hover_msg.get() == Some(k);
                    let cut = Some((sid, idx, shell.is_open(sid, idx)));
                    return v_flex()
                        .id(eid("umsg", k))
                        .debug_selector(|| "u-msg".into())
                        .w_full()
                        .items_end()
                        .gap(z(SP_1))
                        .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                            let ui = this.ui_mut();
                            let now = if *over { Some(k) } else { ui.hover_msg.get().filter(|h| *h != k) };
                            if ui.hover_msg.replace(now) != now {
                                cx.notify();
                            }
                        }))
                        .child(self.user_bubble(i, eid("umd", k), text, images, files, cut, &p, cx))
                        .child(h_flex().debug_selector(|| "u-actions".into()).h(z(SP_5)).justify_end().when(hovered, |d| d.child(actions(cx))))
                        .into_any_element();
                }
                v_flex()
                    .group("umsg")
                    .w_full()
                    .items_end()
                    .gap(z(SP_1))
                    .child(self.user_bubble(i, eid("umd", k), text, images, files, None, &p, cx))
                    .child(actions(cx).invisible().group_hover("umsg", gpui::Styled::visible))
                    .into_any_element()
            }
            Item::Agent { text, images } => {
                // Legacy sessions saved duplicate rate-limit / API error text inside Item::Agent: render them with the nice error card too.
                if images.is_empty()
                    && let Some(err_msg) = legacy_error_text(text)
                {
                    return self.error_card(i, shell, s, idx, err_msg, &p, cx);
                }
                let copy_code = i.t("act-copy-content");
                // Only a cache entry for this exact text: one warmed at an earlier chunk would draw the answer cut (card #645).
                // Card #621: while the answer is being revealed only its first `shown` bytes are drawn (the whole text otherwise).
                let text = &text[..self.revealed_len(sid, idx, text)];
                let segs = self.get_cached_segments(sid, idx).filter(|_| self.has_cached_segments(sid, idx, text.len())).unwrap_or_else(|| Arc::new(moe_core::segments(text)));
                let body = v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_2))
                    .text_size(z(self.look().txt))
                    .line_height(z(self.look().lead))
                    // Keep rich items in the transcript while Markdown arrives in engine chunks.
                    .children(segs.iter().enumerate().map(|(n, seg)| match seg {
                        // The id is stable: the row is redrawn (list splice) when the text grows, so the view keeps its state and the tip's fade plays.
                        Segment::Text(t) => self.md_view(gpui::ElementId::Name(format!("md-{}", k * 64 + n as u64).into()), t, cx)
                            // The tip's fade: only with the reveal on, which keeps asking for frames until it has played out (card #621).
                            .stream_fade(self.reveal_on)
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
                    .when(!images.is_empty(), |d| d.child(self.image_strip(i, images, crate::chat::COLUMN, None, &p)));
                // No face beside an answer (ADR 0108): it starts at the column's left edge, like the tool lines and the thoughts.
                if self.chat_look {
                    return body.debug_selector(|| "answer".into()).w_full().into_any_element();
                }
                // The look of before: the chibi beside the answer (card #626), centred on the answer's first line.
                let live = self.voice_is_live(shell, s, idx);
                let face = self.voice_avatar(sid, live, crate::avatar::Character::Moe, 26., cx);
                h_flex().w_full().min_w_0().items_start().gap(z(SP_3)).child(div().debug_selector(|| "answer-face".into()).flex_none().h(z(LEAD_BASE)).flex().items_center().child(face)).child(body).into_any_element()
            }
            Item::BotReply { name, avatar, text, .. } => {
                // A bot's answer (card #616): its avatar and name above the text, the conversation's own agent is not the author.
                let badge = avatar.clone().filter(|a| !a.trim().is_empty()).unwrap_or_else(|| name.chars().next().map_or_default(|c| c.to_uppercase().to_string()));
                // Moe and Fujoshi are drawn (card #626); other bots keep their letter or emoji.
                if self.chat_look {
                    // A bot's answer without a badge or a face (ADR 0108): its name as a quiet label over the text.
                    return v_flex()
                        .debug_selector(|| "bot-reply".into())
                        .w_full()
                        .min_w_0()
                        .gap(z(SP_1))
                        .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(name.clone()))
                        .child(div().text_size(z(TXT_BASE)).line_height(z(LEAD_BASE)).child(self.md_view(eid("botmd", k), text, cx)))
                        .into_any_element();
                }
                let chibi = crate::avatar_stage::is_chibi(name).then(|| {
                    let live = self.voice_is_live(shell, s, idx);
                    self.voice_avatar(sid, live, crate::avatar::Character::of_bot(name), 26., cx)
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
                                None => div().debug_selector(|| "bot-face".into()).size(z(SP_5)).rounded_full().bg(p.card).border_1().border_color(p.border).flex().items_center().justify_center().text_size(z(TXT_MD)).child(badge).into_any_element(),
                            })
                            .child(div().text_size(z(TXT_BASE)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.muted).child(format!("@{name}"))),
                    )
                    .child(div().text_size(z(TXT_BASE)).line_height(z(LEAD_BASE)).child(self.md_view(eid("botmd", k), text, cx)))
                    .into_any_element()
            }
            Item::Thought { text, ms, .. } => self.thought(i, shell, s, idx, text, *ms, &p, cx),
            Item::Tool(t) => self.tool(i, shell, s, idx, t, &p, cx),
            Item::Plan(steps) => self.plan(i, shell, s, idx, steps, &p, cx),
            Item::Permission(perm) => self.permission_card(shell, sid, idx, perm, crate::ask::Place::Flow, &p, cx),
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
                    .child(div().flex_1().min_w_0().child(shell.decision_text(i, decision)))
                    .when(matches!(decision, Decision::Continue(_)) && !*sent, |d| {
                        d.child(Button::new(eid("orch-send", k)).primary().xsmall().label(i.t("orch-send")).on_click(cx.listener(move |this, _, _, cx| this.send_suggestion(sid, idx, cx))))
                    })
                    .into_any_element()
            }
            Item::Artifact { id, version } => self.artifact_card(i, shell, s, id, *version, &p, cx),
            Item::Files { caption, files } => {
                let on: crate::present::OnPresent = std::rc::Rc::new(cx.listener(move |this: &mut V, act: &crate::present::PresentAct, _, cx| match act {
                    crate::present::PresentAct::Open(path) => this.present_open(sid, path.clone(), cx),
                    crate::present::PresentAct::Download(paths) => this.present_download(sid, paths.clone(), cx),
                }));
                self.presented_files(i, k, caption, files, crate::chat::COLUMN, shell.files_local(), shell.files_by_blob(), on, &p)
            }
            // An item of a kind a newer build wrote: nothing to draw.
            Item::Unknown => div().into_any_element(),
            Item::Compact { done: false, idle, .. } => h_flex()
                .gap(z(SP_2))
                .text_size(z(TXT_BASE))
                .text_color(p.subtle)
                .child(thinking_glyph(eid("cglyph", k), p.acc))
                .child(ShimmerText::new(i.t(if *idle { "compacting-idle" } else { "compacting" })).id(eid("compact-sh", k)).highlight_color(p.text).duration(Duration::from_millis(3000)))
                .into_any_element(),
            Item::Compact { from, to, idle, .. } => {
                let saved = to.and_then(|t| (*from > t).then_some(*from - t));
                let label = match (*idle, saved, *from) {
                    (true, Some(s), _) => i.ta("compacted-idle-saved", &[("tokens", tokens_text(s).into())]),
                    (true, None, f) if f > 0 => i.ta("compacted-idle-from", &[("tokens", tokens_text(f).into())]),
                    (true, None, _) => i.t("compacted-idle"),
                    (false, Some(s), _) => i.ta("compacted-saved", &[("tokens", tokens_text(s).into())]),
                    (false, None, f) if f > 0 => i.ta("compacted-from", &[("tokens", tokens_text(f).into())]),
                    (false, None, _) => i.t("compacted"),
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
                        .child(i.ta("migrated-divider", &[("from", from.clone().into()), ("to", to.clone().into())])),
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
            Item::Error { text } => self.error_card(i, shell, s, idx, text, &p, cx),
            Item::TurnEnd { secs, stop } => {
                let plan = shell.items_of(s).range(0..idx).rev().take_while(|x| !matches!(x, Item::User { .. })).find_map(|x| if let Item::Plan(p) = x { Some(p) } else { None });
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
    fn error_card<V: ShellActions + ShellReads>(&self, i: &I18n, shell: &V, s: &dyn SessionRead, idx: usize, text: &str, p: &Pal, cx: &mut Context<V>) -> AnyElement {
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
            shell.items_of(s).rposition_in(0..idx, |it| matches!(it, Item::User { system: None, .. }))
        }).flatten();
        let copy_str = text.trim().to_string();
        // Inline in the new look (card #734): the icon and the words in the flow, in the error's tone, with no box around them.
        let look = self.chat_look;
        // The row's buttons: small squares, or round and outlined when the style's buttons are pills (card #756).
        let (round_btn, pill_btns) = (self.look().icon_button, self.look().pill_buttons && look);
        h_flex()
            .debug_selector(|| "error-row".into())
            .w_full()
            .items_start()
            .gap(z(if look { SP_2 } else { SP_3 }))
            .when(!look, |d| d.px(z(SP_4)).py(z(SP_3)).rounded(z(RAD_LG)).border_1().border_color(tone.opacity(0.32)).bg(tone.opacity(if p.dark { 0.09 } else { 0.06 })))
            .child(
                div()
                    .flex_none()
                    .when(look, |d| d.h(z(LEAD_BASE)))
                    .when(!look, |d| d.size(z(GLYPH_LG)).rounded(z(RAD_MD)).bg(tone.opacity(0.16)).justify_center())
                    .flex()
                    .items_center()
                    .child(icon(ic, IC_SM, tone)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_1))
                    .child(div().text_size(z(TXT_BASE)).line_height(z(LEAD_BASE)).font_weight(if look { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD }).text_color(tone).child(headline))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(z(TXT_BASE))
                            .line_height(z(LEAD_MD))
                            .text_color(if look { p.muted } else { p.text })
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
                                        .when(!look, |d| d.px(z(SP_2)).py(z(SP_1)).rounded(z(RAD_SM)).bg(tone.opacity(0.13)))
                                        .text_size(z(TXT_SM))
                                        .text_color(if look { p.subtle } else { p.muted })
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
                                .size(z(round_btn))
                                .when(pill_btns, |b| b.rounded_full().border_1().border_color(p.line))
                                .on_click(cx.listener(move |this, _, _, cx| this.retry(sid, uidx, cx))),
                        )
                    })
                    .child(
                        cds_icon_btn(eid("err-copy", k), ph!("copy-simple"), IC_SM, false, true, i.t("u-copy"), p)
                            .debug_selector(|| "err-copy".into())
                            .size(z(round_btn))
                                .when(pill_btns, |b| b.rounded_full().border_1().border_color(p.line))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_str.clone()));
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Thought disclosure: hidden when empty & settled (cleans up legacy empty thoughts),
    /// shimmering live while streaming, and always expandable with selectable Markdown body.
    fn thought<V: ShellActions + ShellReads>(&self, i: &I18n, shell: &V, s: &dyn SessionRead, idx: usize, text: &str, ms: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let (sid, k, p) = (s.id(), key(s.id(), idx), *p);
        let trimmed = text.trim();
        let streaming = s.running() && idx + 1 == shell.items_of(s).len();
        if trimmed.is_empty() && !streaming {
            return div().into_any_element();
        }
        let expanded = shell.thinking_expanded() || shell.view_mode() != TranscriptView::Normal;
        let open = !trimmed.is_empty() && ((streaming || expanded) ^ shell.is_open(sid, idx));
        let preview = |t: &str, last: bool| {
            let mut parts = t.split('\n').map(str::trim).filter(|x| !x.is_empty());
            let x = if last { parts.next_back() } else { parts.next() };
            x.map_or_else(|| i.t("thought"), str::to_string)
        };
        let label: AnyElement = if streaming && trimmed.is_empty() {
            div().min_w_0().truncate().child(thinking_verb_label(eid("think-verbs", k), i.lang, crate::chat::thinking_seed(shell.items_of(s), s.id()), p.text)).into_any_element()
        } else if streaming {
            div()
                .min_w_0()
                .truncate()
                .child(ShimmerText::new(preview(trimmed, true)).id(eid("think-sh", k)).highlight_color(p.text).duration(Duration::from_millis(3000)))
                .into_any_element()
        } else {
            settled_thought_label(i, ms, open, &preview(trimmed, false), &p)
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
                    // A pill that hugs its words when the style has one (card #756), like a tool line.
                    .when_some(self.look().tool_pill.filter(|_| self.chat_look), |d, pill| {
                        d.debug_selector(|| "thought-pill".into())
                            .self_start()
                            .max_w_full()
                            .h(z(pill.h))
                            .px(z(pill.px))
                            .items_center()
                            .rounded_full()
                            .bg(p.text.opacity(if p.dark { pill.fill.0 } else { pill.fill.1 }))
                            .text_size(z(pill.txt))
                    })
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
    pub fn steps<V: ShellActions + ShellReads>(&self, i: &I18n, shell: &V, s: &dyn SessionRead, from: usize, to: usize, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let (sid, k, p) = (s.id(), key(s.id(), from), *p);
        let win = shell.items_of(s);
                let tools: Vec<&Tool> = win.range(from..to).filter_map(|x| if let Item::Tool(t) = x { Some(t) } else { None }).collect();
        // The turn this group belongs to ended if a TurnEnd follows before the next user message.
        let ended = win.skip_to(to).take_while(|x| !matches!(x, Item::User { .. })).find_map(|x| if let Item::TurnEnd { secs, .. } = x { Some(*secs) } else { None });
        // Only the newest group is live; earlier ones in a running turn are settled.
        let live = ended.is_none() && s.running() && to == win.len();
        // Groups share the first row's transcript index, but disclosure states are independent.
        let group = crate::chat::group_key(from);
        // Scrolled far away in a long transcript, a group the person left open is drawn folded; their own flag stays, so it is open again on return.
        let folded = shell.view_mode() == TranscriptView::Normal && self.folded.contains(&(sid, group));
        let open = (shell.is_open(sid, group) ^ (shell.view_mode() == TranscriptView::Verbose)) && !folded;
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
        let header = if self.chat_look {
            // The quiet line of card #734: secondary text, a file's name in the text colour, the arrow right after the words and the
            // group's pictures small at the right edge of the column.
            let label: AnyElement = if live {
                label
            } else {
                let parts = crate::tools::steps_summary_parts(i, &tools);
                let last = parts.len().saturating_sub(1);
                let time = ended.filter(|s| *s >= 60).map(|secs| format!(" · {}", secs_text(secs)));
                h_flex()
                    .debug_selector(|| "steps-label".into())
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .children(parts.into_iter().enumerate().map(|(n, part)| {
                        let sep = if n < last { ", " } else { "" };
                        match part.name {
                            Some(name) => h_flex()
                                .flex_none()
                                .child(format!("{} ", part.text))
                                .child(div().debug_selector(|| "steps-name".into()).text_color(p.text).child(name))
                                .child(sep)
                                .into_any_element(),
                            None => div().flex_none().child(format!("{}{sep}", part.text)).into_any_element(),
                        }
                    }))
                    .children(time)
                    .into_any_element()
            };
            let thumbs = self.line_thumbs(i, &crate::tools::group_images(&tools), &p).filter(|_| !open);
            let arrow = div().debug_selector(|| "steps-arrow".into()).flex_none().child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 14., p.subtle));
            let line = h_flex()
                .id(eid("steps", k))
                .debug_selector(|| "steps-line".into())
                .w_full()
                .min_w_0()
                .gap(z(SP_2))
                .items_center()
                .min_h(z(LEAD_BASE))
                .cursor_pointer()
                .text_size(z(TXT_BASE))
                .line_height(z(LEAD_BASE))
                .text_color(p.subtle)
                .hover(move |st| st.text_color(p.muted));
            // The words and the arrow: plain on the line, or inside a pill when the style has one (card #756).
            let line = match self.look().tool_pill {
                None => line.child(label).child(arrow),
                Some(pill) => line.child(
                    h_flex()
                        .debug_selector(|| "steps-pill".into())
                        .flex_shrink(1.)
                        .min_w_0()
                        .h(z(pill.h))
                        .px(z(pill.px))
                        .gap(z(SP_2))
                        .items_center()
                        .rounded_full()
                        .bg(p.text.opacity(if p.dark { pill.fill.0 } else { pill.fill.1 }))
                        .text_size(z(pill.txt))
                        .child(label)
                        .child(arrow),
                ),
            };
            line.child(div().flex_1())
                .children(thumbs)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, group, cx)))
        } else {
            h_flex()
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
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, group, cx)))
        };
        let mut list = match self.look().steps_card.filter(|_| self.chat_look) {
            None => v_flex().pt(z(SP_1)).pl(z(SP_3)).gap(z(SP_1)).border_l_1().border_color(p.line),
            Some(card) => v_flex().mt(z(SP_2)).px(z(card.pad)).py(z(SP_2)).gap(z(SP_1)).rounded(z(card.radius)).border_1().border_color(p.line),
        };
        if open {
            for (n, it) in win.range(from..to).enumerate() {
                if let Item::Tool(t) = it {
                    list = list.child(self.tool(i, shell, s, from + n, t, &p, cx));
                }
            }
        }
        v_flex().w_full().child(header).child(reveal(eid("stepsc", key(sid, from)), open, div().debug_selector(|| "steps-list".into()).child(list))).into_any_element()
    }

    /// The agent's plan as a quiet strip (card #679, research doc #672 sections 2.1.8 and 3): the step it is on in the text colour, the
    /// done/total count and a thin bar that, while the agent works, carries a soft moving band (still under Reduce motion). A click opens
    /// the whole list under it. The warm palette stays.
    pub fn plan<V: ShellActions + ShellReads>(&self, i: &I18n, shell: &V, s: &dyn SessionRead, idx: usize, steps: &[Step], p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let (sid, p) = (s.id(), *p);
        let k = key(sid, idx);
        let open = shell.is_open(sid, idx);
        let reduce = crate::motion::Motion::reduce(cx);
        let win = shell.items_of(s);
        // Only the newest plan of a running turn is being worked on.
        let working = s.running() && !win.skip_to(idx + 1).any(|x| matches!(x, Item::Plan(_)));
        let (done, total) = (steps.iter().filter(|s| s.status == StepStatus::Done).count(), steps.len());
        let working = working && done < total;
        let current = plan_current(steps).and_then(|n| steps.get(n)).map_or_default(|st| st.content.clone());
        let frac = if total == 0 { 0. } else { done as f32 / total as f32 };
        let from = if total == 0 { 0. } else { done.saturating_sub(1) as f32 / total as f32 };
        let fill = div().debug_selector(|| "plan-fill".into()).h_full().rounded_full().bg(p.green);
        let fill: AnyElement = if reduce {
            fill.w(relative(frac)).into_any_element()
        } else {
            fill.with_animation(eid("planbar", k * 100 + done as u64), crate::motion::timed(crate::motion::FILL), move |el, v| el.w(relative(from + (frac - from) * v))).into_any_element()
        };
        let band = (working && !reduce).then(|| {
            div().debug_selector(|| "plan-band".into()).absolute().top_0().h_full().w(relative(0.3)).rounded_full().bg(p.acc.opacity(0.75)).with_animation(
                eid("planband", k),
                gpui::Animation::new(std::time::Duration::from_millis(1600)).repeat().with_easing(gpui::ease_in_out),
                |el, v| el.left(relative(-0.3 + 1.3 * v)),
            )
        });
        let track = div().debug_selector(|| "plan-track".into()).relative().overflow_hidden().w(z(56.)).h(z(SP_1)).flex_none().rounded_full().bg(p.fill).child(fill).children(band);
        let header = h_flex()
            .id(eid("plan", k))
            .debug_selector(|| "plan-strip".into())
            .gap(z(SP_2))
            .items_center()
            .rounded(z(RAD_SM))
            .py(z(SP_1))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .line_height(z(LEAD_MD))
            .text_color(p.muted)
            .hover(move |st| st.bg(p.hover))
            .child(icon(ph!("list-checks"), 14., p.subtle))
            .child(div().flex_1().min_w_0().truncate().text_color(p.text).font_weight(FontWeight::MEDIUM).child(if current.is_empty() { i.t("plan") } else { current }))
            .child(div().debug_selector(|| "plan-count".into()).flex_none().text_color(p.subtle).child(i.ta("steps", &[("done", done.into()), ("total", total.into())])))
            .child(track)
            .child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 14., p.subtle))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, idx, cx)));
        let mut list = match self.look().plan_card.filter(|_| self.chat_look) {
            None => v_flex().pt(z(SP_1)).pl(z(SP_3)).gap(z(SP_1)).border_l_1().border_color(p.line),
            Some(card) => v_flex().mt(z(SP_2)).px(z(card.pad)).py(z(SP_2)).gap(z(SP_1)).rounded(z(card.radius)).border_1().border_color(p.line),
        };
        if open {
            list = list.children(steps.iter().enumerate().map(|(n, st)| {
                let marker: AnyElement = match st.status {
                    StepStatus::Done => crate::status::status_icon("", 15., crate::status::Status::Ok, &p),
                    StepStatus::Running => crate::status::status_icon(eid("stepsp", k * 100 + n as u64), 15., crate::status::Status::Running, &p),
                    StepStatus::Pending => div().size(z(SP_3)).m(z(SP_1)).rounded_full().border_1().border_color(p.subtle).into_any_element(),
                };
                h_flex()
                    .gap(z(SP_2))
                    .h(z(GLYPH_LG))
                    .text_size(z(TXT_BASE))
                    .child(div().w(z(SP_4)).flex().justify_center().child(marker))
                    .child(div().when(st.status == StepStatus::Done, |d| d.line_through().text_color(p.subtle)).when(st.status == StepStatus::Running, |d| d.font_weight(FontWeight::MEDIUM)).child(st.content.clone()))
            }));
        }
        v_flex().w_full().child(header).child(reveal(eid("planc", k), open, list)).into_any_element()
    }

    /// The date under a message of yours: the hour today, else the day and the month ("5 dez").
    fn message_date(i: &I18n, shell: &impl ShellReads, at: u64) -> String {
        let now = shell.now_zoned();
        let Ok(ts) = jiff::Timestamp::from_second(i64::try_from(at).unwrap_or(i64::MAX)) else { return String::new() };
        let t = ts.to_zoned_datetime(now.time_zone().clone());
        let months = i.t("months-short");
        let months: Vec<&str> = months.split_whitespace().collect();
        crate::chat_look::message_date((t.year(), t.month(), t.day(), t.hour(), t.minute()), (now.year(), now.month(), now.day()), &months)
    }

    /// A message of yours: its pictures and files, then the text in a bubble at the right. `cut` is `(session, item, open)` for a message
    /// of the transcript: a long one shows its first lines under a fade and "Show more" (card #734); `None` (a queued message, the look of
    /// before) draws it whole.
    pub fn user_bubble<V: ShellActions>(&self, i: &I18n, id: ElementId, text: &str, images: &[Img], files: &[moe_core::FileRef], cut: Option<(u64, usize, bool)>, p: &Pal, cx: &mut Context<V>) -> impl IntoElement {
        let (look, style) = (self.chat_look, self.look());
        let p = *p;
        let width = if look { crate::chat_look::USER_MAX_W } else { crate::chat::COLUMN * 0.85 };
        v_flex()
            .debug_selector(|| "ub".into())
            .when(look, |d| d.max_w(z(crate::chat_look::USER_MAX_W)))
            .when(!look, |d| d.max_w(relative(0.85)))
            .min_w_0()
            .gap(z(SP_2))
            .items_end()
            .when(!images.is_empty(), |d| {
                let (chips, pics): (Vec<&Img>, Vec<&Img>) = images.iter().partition(|im| im.design.is_some());
                let pics: Vec<Img> = pics.into_iter().cloned().collect();
                d.when(!chips.is_empty(), |d| d.child(h_flex().gap(z(SP_2)).flex_wrap().justify_end().children(chips.iter().filter_map(|im| im.design.as_ref().map(|m| self.design_chip(i, m, Some(im), false, None, &p, cx))))))
                    .when(!pics.is_empty(), |d| d.child(self.image_strip(i, &pics, width, None, &p)))
            })
            .when(!files.is_empty(), |d| {
                d.child(h_flex().gap(z(SP_2)).flex_wrap().justify_end().children(files.iter().enumerate().map(|(n, f)| crate::file_chip::file_chip(ElementId::Name(format!("{id:?}-file-{n}").into()), f, i, &p, None))))
            })
            .when(!text.is_empty() && !look, |d| {
                d.child(div().max_w_full().min_w_0().px(z(SP_4)).py(z(SP_3)).rounded(z(RAD_MD))
                    .border_1().border_color(p.acc.opacity(0.20)).bg(p.sel).text_size(z(TXT_BASE)).line_height(z(LEAD_BASE))
                    .child(self.md_view(id.clone(), text, cx)))
            })
            .when(!text.is_empty() && look, |d| {
                let long = cut.is_some() && crate::chat_look::is_long(text);
                let open = cut.is_some_and(|c| c.2);
                let cutting = long && !open;
                let more = cut.filter(|_| long).map(|(sid, idx, _)| {
                    div()
                        .id(ElementId::Name(format!("{id:?}-more").into()))
                        .debug_selector(|| "ub-more".into())
                        .pt(z(SP_3))
                        .text_color(p.text)
                        .cursor_pointer()
                        .hover(move |st| st.text_color(p.muted))
                        .child(i.t(if open { "show-less" } else { "show-more" }))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_open(sid, idx, cx)))
                });
                d.child(
                    v_flex()
                        .debug_selector(|| "ub-box".into())
                        .max_w_full()
                        .min_w_0()
                        .px(z(style.bubble_px))
                        .py(z(style.bubble_py))
                        .rounded(z(style.bubble_radius))
                        .bg(p.bubble())
                        .text_size(z(style.txt))
                        .line_height(z(style.lead))
                        .child(
                            div()
                                .debug_selector(|| "ub-text".into())
                                .relative()
                                .w_full()
                                .min_w_0()
                                .when(cutting, |d| d.max_h(z(style.cut_h())).overflow_hidden())
                                .child(self.md_view(id.clone(), text, cx))
                                // The last visible lines sink into the bubble's own colour.
                                .when(cutting, |d| {
                                    d.child(div().debug_selector(|| "ub-fade".into()).absolute().left_0().right_0().bottom_0().h(z(style.cut_fade())).bg(gpui::linear_gradient(
                                        180.,
                                        gpui::linear_color_stop(p.bubble().opacity(0.), 0.),
                                        gpui::linear_color_stop(p.bubble(), 1.),
                                    )))
                                }),
                        )
                        .children(more),
                )
            })
    }
}

/// The step a plan strip names: the one running, else the first still pending, else (all done) the last one.
pub fn plan_current(steps: &[Step]) -> Option<usize> {
    steps.iter().position(|s| s.status == StepStatus::Running).or_else(|| steps.iter().position(|s| s.status == StepStatus::Pending)).or_else(|| steps.len().checked_sub(1))
}

/// A settled thought's row label: the caption alone when open, else the caption and a one-line preview of what it thought.
pub fn settled_thought_label(i: &I18n, ms: u64, open: bool, preview: &str, p: &Pal) -> AnyElement {
    let caption = thought_caption(i, ms);
    if open {
        return div().debug_selector(|| "thought-label".into()).min_w_0().truncate().child(caption).into_any_element();
    }
    h_flex()
        .debug_selector(|| "thought-label".into())
        .min_w_0()
        .gap(z(SP_2))
        .child(div().flex_none().text_color(p.muted).child(caption))
        .child(div().min_w_0().truncate().text_color(p.subtle).child(preview.to_string()))
        .into_any_element()
}

/// The label of a settled thought: "Thought for 5s" once it streamed at least a second, plain "Thought" when it has no time
/// (a transcript from before thoughts were timed, or a replay that came all at once). While it streams the row shimmers instead.
pub fn thought_caption(i: &I18n, ms: u64) -> String {
    let secs = ms / 1000;
    if secs == 0 {
        return i.t("thought");
    }
    let time = if secs >= 60 { i.ta("thought-time-ms", &[("m", (secs / 60).into()), ("s", (secs % 60).into())]) } else { i.ta("thought-time-s", &[("s", secs.into())]) };
    i.ta("thought-for", &[("time", time.into())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_error_text_deduplicates_and_preserves_normal_text() {
        let dup = "You've hit your 5-hour limit · resets 9pm\n\n**Error:** You've hit your 5-hour limit · resets 9pm";
        assert_eq!(super::legacy_error_text(dup), Some("You've hit your 5-hour limit · resets 9pm"));
        assert_eq!(super::legacy_error_text("**Error:** Connection lost"), Some("Connection lost"));
        assert_eq!(super::legacy_error_text("Normal answer\n\n**Error:** Different"), None);
        assert_eq!(super::legacy_error_text("Just normal markdown"), None);
    }

    #[test]
    fn a_settled_thought_shows_its_time_and_a_missing_time_shows_none() {
        use moe_i18n::{I18n, Lang};
        let (en, pt) = (I18n::new(Lang::En), I18n::new(Lang::PtBr));
        assert_eq!(super::thought_caption(&en, 5_400), "Thought for 5s");
        assert_eq!(super::thought_caption(&en, 83_000), "Thought for 1m 23s");
        assert_eq!(super::thought_caption(&pt, 5_400), "Pensou por 5s");
        assert_eq!(super::thought_caption(&pt, 125_000), "Pensou por 2min 5s");
        // No timestamp (old transcript, or a replay in a blink): no time, no panic.
        assert_eq!(super::thought_caption(&en, 0), "Thought");
        assert_eq!(super::thought_caption(&en, 999), "Thought");
        assert_eq!(super::thought_caption(&pt, 0), "Pensou");
        assert!(super::thought_caption(&en, u64::MAX).starts_with("Thought for "));
    }

    #[test]
    fn an_old_thought_without_timing_loads_and_is_saved_without_it() {
        let old: moe_core::Item = serde_json::from_str(r#"{"Thought":{"text":"hm"}}"#).or_else(|_| serde_json::from_str(r#"{"type":"Thought","text":"hm"}"#)).expect("old shape loads");
        assert!(matches!(&old, moe_core::Item::Thought { at: 0, ms: 0, .. }));
        let saved = serde_json::to_string(&old).unwrap();
        assert!(!saved.contains("\"ms\"") && !saved.contains("\"at\""), "{saved}");
    }

    /// The settled row, drawn with a time and without one.
    struct Row(u64, bool);
    impl gpui::Render for Row {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let p = Pal::new(false);
            super::settled_thought_label(&I18n::new(moe_i18n::Lang::En), self.0, self.1, "checking the files", &p)
        }
    }

    #[gpui::test]
    fn the_settled_thought_row_draws_with_and_without_a_time(cx: &mut gpui::TestAppContext) {
        cx.update(gpui::component::init);
        for (ms, open) in [(0, false), (7_000, false), (7_000, true)] {
            let (_, vcx) = cx.add_window_view(|_, _| Row(ms, open));
            vcx.run_until_parked();
            let b = vcx.debug_bounds("thought-label").unwrap_or_else(|| panic!("ms={ms} open={open} draws"));
            assert!(f32::from(b.size.width) > 0., "{b:?}");
        }
    }
}
