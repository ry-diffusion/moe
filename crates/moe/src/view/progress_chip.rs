//! Plugin progress in the title bar (card #485, ADR 0059): one compact item for one notice, a counter chip for
//! several, and a popover listing them. Reads the in-memory `Toasts` model only: no host calls, no database.

use gpui::{AnyElement, Context, Entity, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*, relative, svg};
use gpui::component::Sizable as _;
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{h_flex, v_flex};
use moe_core::notice::Progress;

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{SP_1, SP_2, SP_3, RAD_MD, TXT_SM, TXT_MD};
use crate::toast::Toast;
use crate::view::notice_color_of;

/// Below this window width the chip shows only the icon and the count.
pub(super) const NARROW_PX: f32 = 760.;

/// The popover: one row per progress item, live from the `Moe` entity (it re-renders when the model changes).
struct ProgressList {
    moe: Entity<Moe>,
}

impl Render for ProgressList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let moe = self.moe.clone();
        let rows: Vec<(String, String, String, Option<String>, Progress, gpui::Hsla)> = moe
            .read(cx)
            .toasts
            .bar_items()
            .into_iter()
            .map(|t| (t.plugin.clone(), t.id.clone(), t.n.title.clone(), t.n.body.clone(), t.n.progress, notice_color(&p, t.n.color)))
            .collect();
        let close = moe.read(cx).i18n.t("progress-close");
        v_flex()
            .w(z(300.))
            .p(z(SP_3))
            .gap(z(SP_2))
            .rounded(z(RAD_MD))
            .bg(p.chrome)
            .border_1()
            .border_color(p.line)
            .debug_selector(|| "tb-progress-list".into())
            .children(rows.into_iter().map(|(plugin, id, title, body, progress, color)| {
                let (pl, i2) = (plugin.clone(), id.clone());
                let m = moe.clone();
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
                                    .child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(plugin.clone()))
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
                                        m.update(cx, |this, cx| {
                                            this.toasts.dismiss(&pl, &i2);
                                            cx.notify();
                                        });
                                    })),
                            ),
                    )
                    .children(thin_bar(&p, progress, color))
            }))
    }
}

/// An accent notice is just "running": the shared quiet colour, in the chip and in its list alike.
/// Red, amber and green keep their meaning.
fn notice_color(p: &Pal, c: moe_core::notice::Color) -> gpui::Hsla {
    match c {
        moe_core::notice::Color::Accent => moe_ui::status::Status::Running.color(p),
        c => notice_color_of(p, c),
    }
}

/// The 2 px fill under a notice: only a known fraction draws one (an indeterminate notice has the spinner).
fn thin_bar(p: &Pal, progress: Progress, color: gpui::Hsla) -> Option<gpui::Div> {
    match progress {
        Progress::Fraction(f) => Some(
            div().w_full().h(z(2.)).rounded_full().bg(p.fill).overflow_hidden().child(div().h_full().w(relative(f.clamp(0., 1.) as f32)).rounded_full().bg(color)),
        ),
        _ => None,
    }
}

/// The chip for `items` (never empty). `narrow`: icon and count only. `labels`: (many "N in progress", one "title: in progress").
pub(super) fn progress_chip(items: &[&Toast], narrow: bool, many_label: String, one_label: String, moe: Entity<Moe>, pop: Option<(bool, bool)>, p: Pal) -> AnyElement {
    let n = items.len();
    let first = items[0];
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
                .child(moe_ui::spinner::ispinner("tb-progress-sp", crate::view::IC_SM, color))
                .children(text.map(|t| div().min_w_0().max_w(z(180.)).truncate().text_size(z(TXT_SM)).text_color(p.muted).child(t))),
        );
    // `pop`: (open, leaving) when the shell owns the popover so its close can leave with an exit (card #633); `None` leaves it to the library.
    let (controlled, leaving) = (pop.is_some(), pop.is_some_and(|(_, l)| l));
    let owner = moe.clone();
    let chip = v_flex()
        .flex_none()
        .items_center()
        .debug_selector(|| "tb-progress".into())
        .child(
            gpui::component::popover::Popover::new("tb-progress-popover")
                .when(controlled, |pp| {
                    pp.open(pop.is_some_and(|(o, _)| o)).on_open_change(move |open, _, cx| {
                        let open = *open;
                        owner.update(cx, |this, cx| this.pop_set(crate::app::exits::Pop::Progress, open, cx));
                    })
                })
                .anchor(gpui::Anchor::TopRight)
                .appearance(false)
                .trigger(trigger)
                .content(move |_, _, cx| {
                    let moe = moe.clone();
                    let list = cx.new(|cx| {
                        cx.observe(&moe, |_, _, cx| cx.notify()).detach();
                        ProgressList { moe }
                    });
                    moe_ui::motion::leaving(gpui::div().child(list), "tb-progress-in", moe_ui::motion::Kind::Slide, !leaving, cx)
                }),
        )
        .children(fill.map(|f| div().w_full().h(z(2.)).rounded_full().bg(p.fill).overflow_hidden().child(div().h_full().w(relative(f.clamp(0., 1.) as f32)).bg(color))));
    chip.into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext, px, size};
    use moe_core::notice::{Color, Notification};

    use super::*;
    use crate::app::characterization::moe;

    fn busy(title: &str) -> Notification {
        Notification { title: title.into(), body: Some("body".into()), color: Color::Accent, progress: Progress::Indeterminate, sticky: true, buttons: vec![] }
    }

    fn set(m: &Entity<Moe>, vcx: &mut VisualTestContext, ids: &[&str]) {
        m.update(vcx, |m, cx| {
            m.toasts = crate::toast::Toasts::default();
            for id in ids {
                m.toasts.set("scm", id, busy(&format!("CI running on {id}")), 0);
            }
            cx.notify();
        });
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn the_bar_shows_nothing_for_zero_one_item_for_one_and_a_counter_for_three(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        set(&m, vcx, &[]);
        assert!(vcx.debug_bounds("tb-progress").is_none(), "no chip with nothing in progress");
        set(&m, vcx, &["a"]);
        let one = vcx.debug_bounds("tb-progress").expect("one item draws a chip");
        set(&m, vcx, &["a", "b", "c"]);
        let three = vcx.debug_bounds("tb-progress").expect("three items draw one chip");
        assert!(three.size.height <= one.size.height + px(1.), "still one compact row: {one:?} {three:?}");
        // The toast stack has nothing for them.
        assert!(m.read_with(vcx, |m, _| m.toasts.visible().0.is_empty()));
    }

    #[gpui::test]
    fn a_narrow_window_keeps_only_the_icon_and_the_count_in_both_themes(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        for dark in [false, true] {
            vcx.update(|_, cx| {
                let mode = if dark { gpui::component::ThemeMode::Dark } else { gpui::component::ThemeMode::Light };
                gpui::component::Theme::change(mode, None, cx);
            });
            set(&m, vcx, &["a"]);
            vcx.simulate_resize(size(px(1200.), px(700.)));
            vcx.run_until_parked();
            let wide = vcx.debug_bounds("tb-progress").expect("wide chip");
            vcx.simulate_resize(size(px(500.), px(700.)));
            vcx.run_until_parked();
            let narrow = vcx.debug_bounds("tb-progress").expect("narrow chip");
            assert!(narrow.size.width < wide.size.width, "dark={dark}: the title text is gone when narrow: {wide:?} {narrow:?}");
            set(&m, vcx, &["a", "b", "c"]);
            let counted = vcx.debug_bounds("tb-progress").expect("narrow counter");
            assert!(counted.size.width < px(120.), "dark={dark}: icon and count only: {counted:?}");
        }
    }

    /// Just the chip in a window of its own, so the only tab stop is the chip's button.
    struct Harness(Entity<Moe>);

    impl Render for Harness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let m = self.0.clone();
            let items: Vec<Toast> = m.read(cx).toasts.bar_items().into_iter().map(|t| Toast { plugin: t.plugin.clone(), id: t.id.clone(), n: t.n.clone(), at: 0 }).collect();
            let refs: Vec<&Toast> = items.iter().collect();
            div().child(progress_chip(&refs, false, "2 in progress".into(), "one".into(), m, None, Pal::of(cx)))
        }
    }

    #[gpui::test]
    fn the_popover_lists_every_item_and_opens_from_the_keyboard(cx: &mut TestAppContext) {
        let m = {
            let (m, vcx) = moe(cx);
            set(&m, vcx, &["a", "b"]);
            m
        };
        let (_, vcx) = cx.add_window_view(|_, _| Harness(m.clone()));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tb-progress-list").is_none(), "closed at first");
        // Tab onto the chip's button and press Enter: no pointer involved.
        vcx.update(gpui::Window::focus_next);
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tb-progress-list").is_some(), "Enter on the focused chip opens the list");
    }

    /// The list on its own, so its close buttons are the only tab stops: Tab onto one, Enter dismisses that row.
    #[gpui::test]
    fn a_rows_close_button_dismisses_it_from_the_keyboard(cx: &mut TestAppContext) {
        let m = {
            let (m, vcx) = moe(cx);
            set(&m, vcx, &["a", "b"]);
            m
        };
        let (_, vcx) = cx.add_window_view(|_, _| ProgressList { moe: m.clone() });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("tb-progress-list").is_some());
        let enter = |vcx: &mut VisualTestContext| {
            let keystroke = gpui::Keystroke::parse("enter").unwrap();
            vcx.simulate_event(gpui::KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
            vcx.simulate_event(gpui::KeyUpEvent { keystroke });
            vcx.run_until_parked();
        };
        vcx.update(gpui::Window::focus_next);
        vcx.run_until_parked();
        enter(vcx);
        assert_eq!(m.read_with(vcx, |m, _| m.toasts.bar_items().len()), 1, "Enter on a close button dismisses its row");
        vcx.update(gpui::Window::focus_next);
        vcx.run_until_parked();
        enter(vcx);
        assert_eq!(m.read_with(vcx, |m, _| m.toasts.bar_items().len()), 0, "and the next one too");
    }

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
