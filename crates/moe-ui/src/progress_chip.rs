//! Plugin progress in the title bar (card #485, ADR 0059; `impl Ui` since card #708): one compact item for one notice, a counter chip for
//! several, and a popover listing them. Reads the in-memory `Toasts` model only (`ShellReads::toasts`): no host calls, no database.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{Sizable as _, h_flex, v_flex};
use gpui::{AnyElement, Context, Entity, FontWeight, Hsla, IntoElement, Render, SharedString, Window, div, prelude::*, relative, svg};
use moe_core::notice::{Color, Progress};
use moe_core::ph;

use crate::kit::IC_SM;
use crate::scale::{RAD_MD, SP_1, SP_2, SP_3, TXT_MD, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::ui::Ui;

/// Below this window width the chip shows only the icon and the count.
pub const NARROW_PX: f32 = 760.;

/// [`notice_color`] before the accent is toned down: the colour of a neutral notification (toasts and the chip).
pub fn notice_color_of(p: &Pal, c: Color) -> Hsla {
    match c {
        Color::Accent => p.acc,
        Color::Red => p.red,
        Color::Amber => p.amber,
        Color::Green => p.green,
        Color::Muted => p.subtle,
    }
}

/// An accent notice is just "running": the shared quiet colour, in the chip and in its list alike.
/// Red, amber and green keep their meaning.
fn notice_color(p: &Pal, c: Color) -> Hsla {
    match c {
        Color::Accent => crate::status::Status::Running.color(p),
        c => notice_color_of(p, c),
    }
}

/// The 2 px fill under a notice: only a known fraction draws one (an indeterminate notice has the spinner).
fn thin_bar(p: &Pal, progress: Progress, color: Hsla) -> Option<gpui::Div> {
    match progress {
        Progress::Fraction(f) => Some(
            div().w_full().h(z(2.)).rounded_full().bg(p.fill).overflow_hidden().child(div().h_full().w(relative(f.clamp(0., 1.) as f32)).rounded_full().bg(color)),
        ),
        _ => None,
    }
}

/// The popover: one row per progress item, live from the shell entity (it re-renders when the model changes).
pub struct ProgressList<V: 'static> {
    pub shell: Entity<V>,
}

impl<V: ShellActions + ShellReads> Render for ProgressList<V> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let shell = self.shell.clone();
        let rows: Vec<(String, String, String, Option<String>, Progress, Hsla)> = shell
            .read(cx)
            .toasts()
            .bar_items()
            .into_iter()
            .map(|t| (t.plugin.clone(), t.id.clone(), t.n.title.clone(), t.n.body.clone(), t.n.progress, notice_color(&p, t.n.color)))
            .collect();
        let close = shell.read(cx).i18n().t("progress-close");
        // Who each item is from, in words: never the plugin's id (card #732).
        let owners: std::collections::HashMap<String, String> = rows.iter().filter_map(|r| crate::owner::owner_of(&r.0, shell.read(cx).i18n()).map(|o| (r.0.clone(), o.name))).collect();
        v_flex()
            .w(z(300.))
            .p(z(SP_3))
            .gap(z(SP_2))
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .shadow(p.card_shadow())
            .debug_selector(|| "tb-progress-list".into())
            .children(rows.into_iter().map(|(plugin, id, title, body, progress, color)| {
                let (pl, i2) = (plugin.clone(), id.clone());
                let s = shell.clone();
                let close_tip = close.clone();
                v_flex()
                    .gap(z(SP_1))
                    .child(
                        h_flex()
                            .gap(z(SP_2))
                            .items_start()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .children(owners.get(&plugin).cloned().map(|o| div().text_size(z(TXT_SM)).text_color(p.subtle).child(o)))
                                    .child(div().text_size(z(TXT_MD)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
                                    .children(body.map(|b| div().text_size(z(TXT_SM)).text_color(p.muted).child(b))),
                            )
                            .child(
                                // A real button: focusable, Enter/Space work, and the tooltip is its label.
                                div().debug_selector({ let sel = format!("tb-progress-x-{plugin}-{id}"); move || sel.clone() }).child(Button::new(SharedString::from(format!("tb-progress-x-{plugin}-{id}")))
                                    .ghost()
                                    .xsmall()
                                    .tooltip(close_tip)
                                    .child(svg().path(ph!("x")).size(z(SP_3)).text_color(p.subtle))
                                    .on_click(move |_, _, cx| {
                                        s.update(cx, |this, cx| this.dismiss_progress(&pl, &i2, cx));
                                    })),
                            ),
                    )
                    .children(thin_bar(&p, progress, color))
            }))
    }
}

impl Ui {
    /// The chip for what is in progress: `None` when nothing is. `narrow`: icon and count only. `pop`: (open, leaving) when the shell owns
    /// the popover so its close can leave with an exit (card #633); `None` leaves it to the library.
    ///
    /// `shell` is the shell being drawn (it is mid-render, so it cannot be read through `entity`); `entity` is the handle the popover keeps.
    pub fn progress_chip<V: ShellActions + ShellReads>(&self, shell: &V, entity: &Entity<V>, narrow: bool, pop: Option<(bool, bool)>, p: &Pal) -> Option<AnyElement> {
        let p = *p;
        let i = shell.i18n();
        let items = shell.toasts().bar_items();
        let first = *items.first()?;
        let n = items.len();
        let one_label = i.ta("progress-one", &[("title", first.n.title.as_str().into())]);
        let many_label = i.ta("progress-many", &[("n", (n as i64).into())]);
        let color = notice_color(&p, first.n.color);
        let text: Option<String> = match (n, narrow) {
            (1, false) => Some(first.n.title.clone()),
            (1, true) => None,
            (_, false) => Some(many_label.clone()),
            (_, true) => Some(n.to_string()),
        };
        let tip = if n == 1 { one_label } else { many_label };
        let fill = match (n, first.n.progress) {
            (1, Progress::Fraction(f)) => Some(f),
            _ => None,
        };
        let trigger = Button::new("tb-progress")
            .ghost()
            .xsmall()
            .tooltip(tip)
            .child(
                h_flex()
                    .gap(z(SP_2))
                    .items_center()
                    .child(crate::spinner::ispinner("tb-progress-sp", IC_SM, color))
                    .children(text.map(|t| div().min_w_0().max_w(z(180.)).truncate().text_size(z(TXT_SM)).text_color(p.muted).child(t))),
            );
        let (controlled, leaving) = (pop.is_some(), pop.is_some_and(|(_, l)| l));
        let (owner, list) = (entity.clone(), entity.clone());
        let chip = v_flex()
            .flex_none()
            .items_center()
            .debug_selector(|| "tb-progress".into())
            .child(
                gpui::component::popover::Popover::new("tb-progress-popover")
                    .when(controlled, |pp| {
                        pp.open(pop.is_some_and(|(o, _)| o)).on_open_change(move |open, _, cx| {
                            let open = *open;
                            owner.update(cx, |this, cx| this.progress_pop_set(open, cx));
                        })
                    })
                    .anchor(gpui::Anchor::TopRight)
                    .appearance(false)
                    .trigger(trigger)
                    .content(move |_, _, cx| {
                        let shell = list.clone();
                        let list = cx.new(|cx| {
                            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
                            ProgressList { shell }
                        });
                        crate::motion::leaving(gpui::div().child(list), "tb-progress-in", crate::motion::Kind::Slide, !leaving, cx)
                    }),
            )
            .children(fill.map(|f| div().w_full().h(z(2.)).rounded_full().bg(p.fill).overflow_hidden().child(div().h_full().w(relative(f.clamp(0., 1.) as f32)).bg(color))));
        Some(chip.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_have_the_labels() {
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = moe_i18n::I18n::new(lang);
            for k in ["progress-one", "progress-many", "progress-close", "set-progress-in-header", "set-progress-in-header-hint"] {
                assert_ne!(i.t(k), k, "{} has {k}", lang.code());
            }
            assert!(i.ta("progress-many", &[("n", 2_i64.into())]).contains('2'));
        }
    }
}
