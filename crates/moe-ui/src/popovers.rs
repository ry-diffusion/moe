//! The hover popover of a card (`#123` in chat, the sidebar and the title bar) and the title bar's "Slow I/O" list (cards #302, #708). Both are
//! plain data the shell gathers (`CardPopover` from the Host's card, `SlowIoPopover` from the I/O stats); drawing reads nothing else.

use gpui::{Context, FontWeight, IntoElement, Render, Window, div, img, prelude::*};
use gpui::component::{ActiveTheme as _, h_flex, v_flex};
use moe_core::ph;

use crate::scale::{LEAD_SM, RAD_MD, RAD_SM, SP_1, SP_2, SP_3, TXT_BASE, TXT_MD, TXT_SM};
use crate::theme::{Pal, z};

/// Rich hover popover for `#<id>` task/card references in chat, sidebar, and title bar.
#[derive(Clone)]
pub struct CardPopover {
    pub id: i64,
    pub code: String,
    pub title: String,
    pub lane: String,
    pub lane_label: String,
    pub urgent: bool,
    pub urgent_label: String,
    pub project: String,
    pub note: Option<String>,
    pub spec: Option<String>,
    pub branch: Option<String>,
    /// The external link as a chip: the owner's icon and the number (card #732).
    pub link: Option<crate::link_chip::LinkChip>,
    pub worker: Option<(String, String, bool)>,
    /// The worker's persona line (name, character, lessons learned), already translated.
    pub persona: Option<String>,
    pub click_hint: String,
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
                            .child(self.code.clone()),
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
                                .child(crate::kit::icon(ph!("git-branch"), 11., p.subtle))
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
                    .when_some(self.link.clone(), |d, link| d.child(link.element(p)))
                    .child(div().flex_1())
                    .child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(self.click_hint.clone())),
            )
    }
}

/// Truncates a popover note/spec cleanly to at most `max_chars` (and collapses newlines to spaces)
/// so GPUI never clips a line in half.
pub fn truncate_popover_text(text: &str, max_chars: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    moe_core::text::cut_chars(&flat, max_chars)
}

/// The "Slow I/O" popover: the slowest database ops of the rolling window, from memory only (card #302).
#[derive(Clone)]
pub struct SlowIoPopover {
    pub title: String,
    pub body: String,
    pub slowest_title: String,
    /// Label and its already-formatted "ms · n times" text.
    pub rows: Vec<(String, String)>,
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
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .shadow(p.card_shadow())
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

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    fn card() -> CardPopover {
        CardPopover {
            id: 7,
            code: "ZED-7".into(),
            title: "A card".into(),
            lane: "building".into(),
            lane_label: "Building".into(),
            urgent: true,
            urgent_label: "Urgent".into(),
            project: "moe".into(),
            note: Some("a note".into()),
            spec: None,
            branch: Some("moe/card-7".into()),
            link: crate::link_chip::chip_of("backboard:665", crate::link_chip::OwnerFacts { manifest_icon: Some("columns".into()), ..Default::default() }, Some("Backboard".into())),
            worker: None,
            persona: Some("Juno".into()),
            click_hint: "Click to open".into(),
        }
    }

    fn slow() -> SlowIoPopover {
        SlowIoPopover { title: "Slow".into(), body: "body".into(), slowest_title: "Slowest".into(), rows: vec![("read".into(), "12 ms · 3 times".into())] }
    }

    fn theme(vcx: &mut VisualTestContext, dark: bool) {
        vcx.update(|_, cx| {
            let mode = if dark { gpui::component::ThemeMode::Dark } else { gpui::component::ThemeMode::Light };
            gpui::component::Theme::change(mode, None, cx);
        });
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn the_card_popover_keeps_its_width_and_the_slow_io_list_draws_in_both_themes(cx: &mut TestAppContext) {
        cx.update(gpui::component::init);
        let (_, vcx) = cx.add_window_view(|_, _| card());
        for dark in [false, true] {
            theme(vcx, dark);
            let b = vcx.debug_bounds("card-popover").expect("the card popover draws");
            assert!((f32::from(b.size.width) - f32::from(z(316.))).abs() < 1., "dark={dark}: its width {b:?}");
            // The external link is a chip with the owner's icon and the number (card #732).
            let (chip, icon) = (vcx.debug_bounds("link-chip-665").expect("the link chip"), vcx.debug_bounds("link-chip-icon-665").expect("its icon"));
            assert!(chip.left() >= b.left() && chip.right() <= b.right() && icon.left() >= chip.left(), "dark={dark}: inside the popover: {chip:?}");
        }
        let (_, vcx) = cx.add_window_view(|_, _| slow());
        for dark in [false, true] {
            theme(vcx, dark);
            assert!(vcx.debug_bounds("tb-slow-io-list").is_some(), "dark={dark}: the slow I/O list draws");
        }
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
