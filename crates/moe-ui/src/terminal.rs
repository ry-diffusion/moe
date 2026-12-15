//! The Terminal pane (card #703): the grid of a shell, drawn in runs of cells with one look, and the strip of tabs above it. `terminal_panel`
//! is `impl Ui`; what a shell *is* stays behind the shell traits. The local PTY (`moe_term`, native only) and a remote shell (a `term` stream,
//! ADR 0081) both answer [`ShellReads::term_view`] with the same plain data, and keys, resizes and tab clicks go out through
//! [`ShellActions::term_prepare`], [`ShellActions::term_select`] and [`ShellActions::term_key`]. A shell with no terminal at all (wasm32, no
//! stream yet) answers "no view": the pane says so, it never panics. The pane is a remote-exec surface: every byte typed goes through
//! `term_key`, which the shell owns, so what a key may run is decided there and nowhere in this crate.

use gpui::component::{h_flex, v_flex, ActiveTheme as _};
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Hsla, KeyDownEvent, SharedString, Window};

use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{RAD_SM, SP_1, SP_2, SP_3, SP_4, SP_5, TXT_SM};
use crate::ui::Ui;

/// A colour of a cell (8 bits a channel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermRgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// One cell of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermCell {
    pub ch: char,
    pub fg: TermRgb,
    /// `None` is the default background.
    pub bg: Option<TermRgb>,
    pub bold: bool,
    /// The renderer swaps foreground and background.
    pub inverse: bool,
}

/// The screen of a shell.
#[derive(Clone, Debug, Default)]
pub struct TermGrid {
    pub rows: Vec<Vec<TermCell>>,
    /// (row, column)
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
}

/// A tab of the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermTabView {
    pub id: u32,
    pub title: String,
    /// The shell ended.
    pub dead: bool,
}

/// What the pane draws for a session: its tabs and the screen of the one on show.
#[derive(Clone, Debug, Default)]
pub struct TermView {
    pub tabs: Vec<TermTabView>,
    /// The tab on screen (an id of `tabs`).
    pub active: u32,
    pub grid: TermGrid,
    pub exited: bool,
}

fn rgb(c: TermRgb) -> Hsla {
    gpui::Rgba { r: f32::from(c.r) / 255., g: f32::from(c.g) / 255., b: f32::from(c.b) / 255., a: 1. }.into()
}

impl Ui {
    pub fn terminal_panel<V: ShellActions + ShellReads>(shell: &mut V, sid: u64, p: &Pal, window: &mut Window, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let mono = cx.theme().mono_font_family.clone();
        // Grid size from the space the panel has (cell ≈ 0.6em wide, 1.35em tall).
        let font = z(SP_3);
        let (cw, lh) = (f32::from(font) * 0.6, f32::from(font) * 1.35);
        // Grid from the tile's last painted size.
        let cell = shell.term_bounds();
        let b = cell.get();
        let (bw, bh) = if b.size.width > px(0.) { (f32::from(b.size.width), f32::from(b.size.height)) } else { (f32::from(z(480.)), f32::from(window.viewport_size().height) * 0.6) };
        let cols = ((bw - f32::from(z(SP_5))) / cw).max(20.) as u16;
        let rows = ((bh - f32::from(z(SP_5))) / lh).max(5.) as u16;
        // Opens the user's shell when the session has none, and sizes the one on screen.
        if let Err(e) = shell.term_prepare(sid, rows, cols, cx) {
            return div().p(z(SP_4)).text_color(p.red).child(e).into_any_element();
        }
        let Some(view) = shell.term_view(sid) else {
            return div().p(z(SP_4)).text_color(p.subtle).child(shell.i18n().t("term-unavailable")).into_any_element();
        };
        let TermView { tabs: strip, active: active_id, grid, exited } = view;
        let mut lines = v_flex().font_family(mono).text_size(font).line_height(px(lh));
        for (r, row) in grid.rows.iter().enumerate() {
            // Runs of cells with the same look become one span.
            let mut line = h_flex().h(px(lh));
            let mut run = String::new();
            let mut style: Option<(Hsla, Option<Hsla>, bool)> = None;
            let flush = |line: gpui::Div, run: &mut String, style: &Option<(Hsla, Option<Hsla>, bool)>| {
                if run.is_empty() {
                    return line;
                }
                let (fg, bg, bold) = style.unwrap_or((p.text, None, false));
                let t = std::mem::take(run);
                line.child(div().text_color(fg).when_some(bg, gpui::Styled::bg).when(bold, |d| d.font_weight(FontWeight::BOLD)).child(t))
            };
            for (c, cell) in row.iter().enumerate() {
                let cursor = grid.cursor_visible && grid.cursor == (r as u16, c as u16);
                let (mut fg, mut bg) = (rgb(cell.fg), cell.bg.map(rgb));
                if cell.inverse {
                    let old = fg;
                    fg = bg.unwrap_or(p.content);
                    bg = Some(old);
                }
                if cursor {
                    bg = Some(p.text.opacity(0.75));
                    fg = p.content;
                }
                let st = Some((fg, bg, cell.bold));
                if st != style {
                    line = flush(line, &mut run, &style);
                    style = st;
                }
                run.push(if cell.ch == '\0' { ' ' } else { cell.ch });
            }
            line = flush(line, &mut run, &style);
            lines = lines.child(line);
        }
        if exited {
            lines = lines.child(div().pt(z(SP_2)).text_color(p.subtle).child(shell.i18n().t("term-exited")));
        }
        // Tabs show once there is more than one (the agent's own runs, dev servers, …).
        let tab_strip = (strip.len() > 1).then(|| {
            h_flex().flex_none().gap(z(SP_1)).px(z(SP_2)).py(z(SP_1)).bg(gpui::rgb(0x161616)).children(strip.into_iter().map(|t| {
                let (id, dead) = (t.id, t.dead);
                let on = id == active_id;
                h_flex()
                    .id(SharedString::from(format!("term-tab-{id}")))
                    .debug_selector(move || format!("term-tab-{id}"))
                    .px(z(SP_2))
                    .h(z(SP_5))
                    .rounded(z(RAD_SM))
                    .text_size(z(TXT_SM))
                    .max_w(z(180.))
                    .text_color(if on { p.text } else { p.muted })
                    .when(on, |d| d.bg(p.fill))
                    .hover(|d| d.bg(p.hover))
                    .child(div().truncate().when(dead, gpui::Styled::line_through).child(t.title))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.term_select(sid, id, window, cx);
                        cx.notify();
                    }))
            }))
        });
        v_flex().size_full().children(tab_strip).child(div()
            .id("terminal")
            .debug_selector(|| "term-area".into())
            .relative()
            .size_full()
            .overflow_hidden()
            .child(gpui::canvas(move |b, _, _| cell.set(b), |_, (), _, _| {}).absolute().size_full())
            .p(z(SP_3))
            .bg(gpui::rgb(0x111111))
            .track_focus(shell.term_focus())
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(this.term_focus(), cx)))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| this.term_key(sid, ev, cx)))
            .child(lines))
            .into_any_element()
    }
}
