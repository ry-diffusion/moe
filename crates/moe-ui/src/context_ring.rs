//! The context ring and its hover popover (card #680, C-1): the composer's ring, the inspector's ring and the usage meters. Moved from the
//! shell's `view/popovers.rs` unchanged; the popover reads plain data the shell gathers (`ContextPopover`), never the shell.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AnyElement, Context, FontWeight, Hsla, IntoElement, Render, Window, div, img, relative, prelude::*};
use gpui::component::{h_flex, v_flex};
use moe_proto::SessionRead;

use crate::kit::{secs_text, tokens_text};
use crate::theme::{Pal, z};
use crate::scale::{GLYPH_LG, RAD_LG, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, TXT_MD, TXT_SM};

/// Authoritative context window usage: prefers `get_context_usage` (`s.t.context`) over raw
/// `usage_update` so the ring percentage and token breakdown never disagree.
pub fn session_context_usage(s: &dyn SessionRead) -> (u64, u64, f32) {
    if let Some(c) = &s.transcript().context
        && c.max > 0
    {
        return (c.total, c.max, (c.total as f32 / c.max as f32).clamp(0., 1.));
    }
    let u = &s.transcript().usage;
    let pct = if u.ctx_size > 0 { (u.ctx_used as f32 / u.ctx_size as f32).clamp(0., 1.) } else { 0. };
    (u.ctx_used, u.ctx_size, pct)
}

#[derive(Clone)]
pub struct LimitRow {
    pub label: String,
    pub pct: f32,
    pub reset: Option<String>,
}

/// Usage above this turns the bar/ring red (context bar, ring and limit rows alike).
const USAGE_RED: f32 = 0.8;
/// Usage above this turns it amber.
const USAGE_AMBER: f32 = 0.6;

/// The one warning colour scale for context and limit meters.
pub fn usage_color(pct: f32, p: &Pal) -> Hsla {
    if pct > USAGE_RED { p.red } else if pct > USAGE_AMBER { p.amber } else { p.acc }
}

pub fn render_limit_rows(rows: &[LimitRow], p: &Pal) -> impl IntoElement {
    v_flex().gap(z(SP_2)).children(rows.iter().map(|r| {
        let pct = r.pct.clamp(0., 1.);
        let bar_color = usage_color(pct, p);
        v_flex()
            .gap(z(SP_1))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(z(SP_2))
                    .text_size(z(TXT_SM))
                    .child(div().flex_none().max_w_full().text_color(p.muted).child(r.label.clone()))
                    .child(
                        h_flex()
                            .flex_none()
                            .max_w_full()
                            .flex_wrap()
                            .gap(z(SP_2))
                            .items_center()
                            .when_some(r.reset.clone(), |d, rs| d.child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(rs)))
                            .child(div().font_weight(FontWeight::MEDIUM).text_color(bar_color).child(format!("{:.0}%", pct * 100.))),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(z(SP_1))
                    .rounded_full()
                    .bg(p.fill)
                    .overflow_hidden()
                    .child(div().h_full().w(relative(pct)).rounded_full().bg(bar_color)),
            )
    }))
}

/// Rich hover popover for the composer's context ring (mirrors Claude Desktop's Context window + Usage limits popover).
#[derive(Clone)]
pub struct ContextPopover {
    pub pct: f32,
    pub ctx_used: u64,
    pub ctx_size: u64,
    pub categories: Vec<(String, u64, String, String)>,
    pub idle_compact: Option<(String, String, bool)>,
    pub limits: Vec<LimitRow>,
    pub limits_title: String,
    pub cost: Option<String>,
    pub tokens: u64,
    pub turns: u32,
    pub elapsed_secs: u64,
    pub title: String,
    pub send_hint: String,
    pub used_label: String,
    pub tokens_label: String,
    pub turns_label: String,
}

impl Render for ContextPopover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let pct = self.pct.clamp(0., 1.);
        let bar_color = usage_color(pct, &p);
        let cat_color = |name: &str| match name {
            "Messages" => p.acc,
            "MCP tools" => gpui::hsla(0.06, 0.75, 0.55, 1.),
            "System tools" => p.green,
            "Skills" => p.amber,
            _ => p.subtle,
        };
        let has_data = self.ctx_size > 0 || !self.categories.is_empty();
        let max = self.ctx_size.max(1) as f64;
        let summary = if self.ctx_size > 0 {
            format!("{} / {}", tokens_text(self.ctx_used), tokens_text(self.ctx_size))
        } else {
            String::new()
        };
        let stats = [
            self.cost.clone(),
            (self.tokens > 0).then(|| format!("{} {}", tokens_text(self.tokens), self.tokens_label)),
            (self.turns > 0).then(|| self.turns_label.clone()),
            (self.elapsed_secs > 0).then(|| secs_text(self.elapsed_secs)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

        let mut bar = h_flex().w_full().h(z(SP_1)).rounded_full().bg(p.fill).overflow_hidden();
        if !self.categories.is_empty() {
            for (name, tok, kind, _) in &self.categories {
                if kind == "used" && *tok > 0 {
                    bar = bar.child(div().h_full().w(relative((*tok as f64 / max) as f32)).bg(cat_color(name)));
                }
            }
        } else if pct > 0. {
            bar = bar.child(div().h_full().w(relative(pct)).bg(bar_color));
        }

        v_flex()
            .w(z(268.))
            .p(z(SP_3))
            .gap(z(SP_2))
            .rounded(z(RAD_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.card)
            .shadow(p.card_shadow())
            .text_color(p.text)
            .child(
                h_flex()
                    .w_full()
                    .items_baseline()
                    .justify_between()
                    .flex_wrap()
                    .gap(z(SP_2))
                    .child(div().flex_none().max_w_full().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(self.title.clone()))
                    .when(has_data, |d| {
                        d.child(
                            h_flex()
                                .flex_none()
                                .max_w_full()
                                .flex_wrap()
                                .items_baseline()
                                .gap(z(SP_2))
                                .text_size(z(TXT_SM))
                                .child(div().font_weight(FontWeight::MEDIUM).text_color(bar_color).child(self.used_label.clone()))
                                .when(!summary.is_empty(), |d| d.child(div().text_color(p.subtle).child(summary))),
                        )
                    }),
            )
            .when(has_data, |d| d.child(bar))
            .when(!has_data, |d| {
                d.child(div().text_size(z(TXT_MD)).text_color(p.muted).child(self.send_hint.clone()))
            })
            .when(!self.categories.is_empty(), |d| {
                d.child(v_flex().gap(z(SP_1)).pt(z(SP_1)).children(self.categories.iter().map(|(name, tok, kind, label)| {
                    let pct_s = if kind == "deferred" { "—".to_string() } else { format!("{:.1}%", *tok as f64 / max * 100.) };
                    h_flex()
                        .gap(z(SP_2))
                        .text_size(z(TXT_SM))
                        .child(div().size(z(SP_2)).rounded(z(2.)).flex_none().bg(if kind == "free" { p.fill } else { cat_color(name) }))
                        .child(div().flex_1().min_w_0().truncate().text_color(p.muted).child(label.clone()))
                        .child(div().text_color(p.subtle).child(tokens_text(*tok)))
                        .child(div().w(z(ROW_MAIN)).text_right().text_color(p.subtle).child(pct_s))
                })))
            })
            .when_some(self.idle_compact.clone(), |d, (lbl, val, accent)| {
                d.child(
                    h_flex()
                        .pt(z(SP_1))
                        .gap(z(SP_2))
                        .text_size(z(TXT_SM))
                        .child(div().flex_1().min_w_0().truncate().text_color(p.subtle).child(lbl))
                        .child(div().text_color(if accent { p.acc } else { p.muted }).child(val)),
                )
            })
            .when(!self.limits.is_empty(), |d| {
                d.child(div().h(z(1.)).bg(p.line))
                    .child(div().text_size(z(TXT_SM)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(self.limits_title.clone()))
                    .child(render_limit_rows(&self.limits, &p))
            })
            .when(!stats.is_empty(), |d| {
                d.child(div().h(z(1.)).bg(p.line))
                    .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(stats))
            })
    }
}

/// Cached SVG progress ring for context use (zero per-frame string formatting or resvg re-rasterization).
pub fn context_ring_img(pct: f32, p: &Pal) -> Arc<gpui::Image> {
    let pct_u8 = (pct.clamp(0., 1.) * 100.).round() as u8;
    let key = (pct_u8, p.dark);
    thread_local! {
        static RING_CACHE: RefCell<HashMap<(u8, bool), Arc<gpui::Image>>> = RefCell::new(HashMap::new());
    }
    RING_CACHE.with(|cache| {
        if let Some(img) = cache.borrow().get(&key) {
            return img.clone();
        }
        let f = f32::from(pct_u8) / 100.;
        let color = usage_color(f, p);
        let len = 2. * std::f32::consts::PI * 7.;
        let hex = |h: Hsla| {
            let c = gpui::Rgba::from(h);
            format!("#{:02x}{:02x}{:02x}", (c.r * 255.) as u8, (c.g * 255.) as u8, (c.b * 255.) as u8)
        };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" viewBox="0 0 20 20"><circle cx="10" cy="10" r="7" fill="none" stroke="{}" stroke-opacity="0.22" stroke-width="2.4"/><circle cx="10" cy="10" r="7" fill="none" stroke="{}" stroke-width="2.4" stroke-linecap="round" stroke-dasharray="{:.2} {:.2}" transform="rotate(-90 10 10)"/></svg>"#,
            hex(p.text),
            hex(color),
            len * f,
            len
        );
        let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
        cache.borrow_mut().insert(key, image.clone());
        image
    })
}

/// A small progress ring for context use (inspector & composer).
pub fn context_ring(pct: f32, p: &Pal) -> AnyElement {
    div().size(z(GLYPH_LG)).flex().items_center().justify_center().child(img(context_ring_img(pct, p)).size(z(SP_4))).into_any_element()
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
}
