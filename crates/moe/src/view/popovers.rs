use gpui::{Context, FontWeight, IntoElement, Render, Window, div, img};
use gpui::component::{h_flex, v_flex};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, RAD_SM, RAD_MD, TXT_SM, TXT_MD, TXT_BASE, LEAD_SM};
use super::*;

pub(super) use moe_ui::context_ring::{ContextPopover, LimitRow, session_context_usage};
#[cfg(test)]
use moe_ui::context_ring::usage_color;

/// Rich hover popover for `#<id>` task/card references in chat, sidebar, and title bar.
#[derive(Clone)]
pub(crate) struct CardPopover {
    pub(super) id: i64,
    pub(super) title: String,
    pub(super) lane: String,
    pub(super) lane_label: String,
    pub(super) urgent: bool,
    pub(super) urgent_label: String,
    pub(super) project: String,
    pub(super) note: Option<String>,
    pub(super) spec: Option<String>,
    pub(super) branch: Option<String>,
    pub(super) external_id: Option<String>,
    pub(super) worker: Option<(String, String, bool)>,
    /// The worker's persona line (name, character, lessons learned), already translated.
    pub(super) persona: Option<String>,
    pub(super) click_hint: String,
}

impl Render for CardPopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let mono = cx.theme().mono_font_family.clone();
        let lane_color = match self.lane.as_str() {
            "building" => p.acc,
            "validating" => p.acc.opacity(0.85),
            "needs_you" => p.amber,
            "ready" => p.green,
            "done" => p.green.opacity(0.8),
            _ => p.subtle,
        };
        let body_spec = if self.note.is_none() { self.spec.clone() } else { None };
        v_flex()
            .w(z(316.))
            .debug_selector(|| "card-popover".into())
            .p(z(SP_3))
            .gap(z(SP_2))
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(if self.urgent { p.red.opacity(0.45) } else { p.border })
            .shadow(p.card_shadow())
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(z(SP_2))
                    .child(
                        div()
                            .flex_none()
                            .font_family(mono.clone())
                            .text_size(z(TXT_SM))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.acc)
                            .child(format!("#{}", self.id)),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .px(z(SP_2))
                            .py(z(SP_1))
                            .gap(z(SP_1))
                            .items_center()
                            .rounded_full()
                            .bg(lane_color.opacity(if p.dark { 0.16 } else { 0.12 }))
                            .child(div().size(z(SP_2)).rounded_full().bg(lane_color))
                            .child(
                                div()
                                    .text_size(z(TXT_SM))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(lane_color)
                                    .child(self.lane_label.clone()),
                            ),
                    )
                    .when(self.urgent, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .px(z(SP_2))
                                .py(z(SP_1))
                                .rounded_full()
                                .bg(p.red.opacity(if p.dark { 0.16 } else { 0.12 }))
                                .text_size(z(TXT_SM))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.red)
                                .child(self.urgent_label.clone()),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .max_w(z(100.))
                            .truncate()
                            .text_size(z(TXT_SM))
                            .text_color(p.subtle)
                            .child(self.project.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(z(TXT_BASE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(z(LEAD_SM))
                    .text_color(p.text)
                    .line_clamp(2)
                    .child(self.title.clone()),
            )
            .when_some(self.note.as_deref().map(|n| truncate_popover_text(n, 160)), |d, note| {
                d.child(
                    div()
                        .pl(z(SP_2))
                        .border_l_2()
                        .border_color(lane_color.opacity(0.55))
                        .text_size(z(TXT_SM))
                        .line_height(z(LEAD_SM))
                        .text_color(p.muted)
                        .max_h(z(52.))
                        .overflow_hidden()
                        .child(note),
                )
            })
            .when_some(body_spec.as_deref().map(|s| truncate_popover_text(s, 160)), |d, spec| {
                d.child(
                    div()
                        .text_size(z(TXT_SM))
                        .line_height(z(LEAD_SM))
                        .text_color(p.subtle)
                        .max_h(z(52.))
                        .overflow_hidden()
                        .child(spec),
                )
            })
            .when_some(self.persona.clone(), |d, line| d.child(div().text_size(z(TXT_SM)).line_height(z(LEAD_SM)).text_color(p.muted).max_h(z(48.)).overflow_hidden().child(line)))
            .child(
                h_flex()
                    .w_full()
                    .pt(z(SP_2))
                    .border_t_1()
                    .border_color(p.line)
                    .items_center()
                    .gap(z(SP_2))
                    .when_some(self.branch.clone(), |d, br| {
                        d.child(
                            h_flex()
                                .min_w_0()
                                .px(z(SP_2))
                                .py(z(SP_1))
                                .gap(z(SP_1))
                                .items_center()
                                .rounded(z(RAD_SM))
                                .bg(p.fill)
                                .child(icon(ph!("git-branch"), 11., p.subtle))
                                .child(
                                    div()
                                        .max_w(z(110.))
                                        .truncate()
                                        .font_family(mono.clone())
                                        .text_size(z(TXT_SM))
                                        .text_color(p.muted)
                                        .child(br),
                                ),
                        )
                    })
                    .when_some(self.worker.clone(), |d, (code, st, active)| {
                        d.child(
                            h_flex()
                                .flex_none()
                                .gap(z(SP_1))
                                .items_center()
                                .child(img(format!("agents/{code}.svg")).size(z(SP_3)).flex_none())
                                .when(active, |d| d.child(div().size(z(SP_1)).rounded_full().bg(p.acc)))
                                .child(div().text_size(z(TXT_SM)).text_color(if active { p.text } else { p.subtle }).child(st)),
                        )
                    })
                    .when_some(self.external_id.clone(), |d, ext| {
                        d.child(
                            h_flex()
                                .flex_none()
                                .gap(z(SP_1))
                                .items_center()
                                .child(icon(ph!("bookmark-simple"), 11., p.subtle))
                                .child(div().font_family(mono.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(ext)),
                        )
                    })
                    .child(div().flex_1())
                    .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(self.click_hint.clone())),
            )
    }
}

impl Moe {
    /// The popover of a card as the `Ui`'s markdown asks for it: built later, in the app context.
    pub(crate) fn card_tooltip_for(&self, id: i64) -> Option<Box<dyn FnOnce(&mut gpui::App) -> gpui::AnyView>> {
        use gpui::AppContext as _;
        let pop = self.card_popover_for(id)?;
        Some(Box::new(move |cx| cx.new(|_| pop).into()))
    }

    pub(crate) fn card_popover_for(&self, id: i64) -> Option<CardPopover> {
        let card = &self.door_card(id)?;
        let i = &self.i18n;
        let lane_label = i.t(&format!("lane-{}", card.lane));
        let project = std::path::Path::new(&card.project)
            .file_name()
            .map_or_else(|| card.project.clone(), |n| n.to_string_lossy().into_owned());
        let worker = card
            .session_key
            .as_ref()
            .and_then(|k| self.sessions().by_key(k))
            .or_else(|| self.sessions().all().find(|s| s.card_id() == Some(id) && !s.archived()))
            .map(|w| {
                let st = if w.connecting() {
                    i.t("worker-starting")
                } else if w.running() {
                    i.t("worker-working")
                } else {
                    i.t("worker-idle")
                };
                (w.agent_code().to_string(), st, w.working())
            });
        Some(CardPopover {
            id: card.id,
            title: card.title.clone(),
            lane: card.lane.clone(),
            lane_label,
            urgent: card.urgent,
            urgent_label: i.t("card-urgent"),
            project,
            note: card.note.clone().filter(|n| !n.trim().is_empty()),
            spec: (!card.spec.trim().is_empty()).then(|| card.spec.trim().to_string()),
            branch: card.branch.clone().filter(|b| !b.is_empty()),
            external_id: card.external_id.clone().filter(|e| !e.is_empty()),
            worker,
            persona: self.door_persona(id).map(|pv| i.ta("persona-tip", &[("name", pv.name.clone().into()), ("character", pv.character.clone().into()), ("n", pv.lessons.into())])),
            click_hint: i.t("card-click-open"),
        })
    }
}

/// Truncates a popover note/spec cleanly to at most `max_chars` (and collapses newlines to spaces)
/// so GPUI never clips a line in half.
fn truncate_popover_text(text: &str, max_chars: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::text::cut_chars(&flat, max_chars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_scale_is_the_context_bar_one() {
        let p = Pal::new(true);
        assert_eq!(usage_color(0.6, &p), p.acc);
        assert_eq!(usage_color(0.61, &p), p.amber);
        assert_eq!(usage_color(0.8, &p), p.amber);
        assert_eq!(usage_color(0.81, &p), p.red);
    }

    #[test]
    fn popover_text_truncates_cleanly() {
        assert_eq!(truncate_popover_text("short note", 20), "short note");
        assert_eq!(truncate_popover_text("line1\n\nline2   line3", 40), "line1 line2 line3");
        let long = "a".repeat(200);
        let out = truncate_popover_text(&long, 160);
        assert!(out.ends_with('…'));
        assert_eq!(out.chars().count(), 161);
    }
}

/// The "Slow I/O" popover: the slowest database ops of the rolling window, from memory only (card #302).
#[derive(Clone)]
pub(super) struct SlowIoPopover {
    pub(super) title: String,
    pub(super) body: String,
    pub(super) slowest_title: String,
    /// Label and its already-formatted "ms · n times" text.
    pub(super) rows: Vec<(String, String)>,
}

impl Render for SlowIoPopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        v_flex()
            .w(z(268.))
            .debug_selector(|| "tb-slow-io-list".into())
            .p(z(SP_3))
            .gap(z(SP_2))
            .rounded(z(RAD_MD))
            .bg(p.chrome)
            .border_1()
            .border_color(p.line)
            .child(div().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(self.title.clone()))
            .child(div().text_size(z(TXT_SM)).text_color(p.muted).child(self.body.clone()))
            .child(div().text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).text_color(p.subtle).child(self.slowest_title.clone()))
            .children(self.rows.iter().map(|(what, stat)| {
                h_flex()
                    .justify_between()
                    .gap(z(SP_2))
                    .text_size(z(TXT_SM))
                    .child(div().min_w_0().truncate().text_color(p.text).child(what.clone()))
                    .child(div().flex_none().text_color(p.muted).child(stat.clone()))
            }))
    }
}
