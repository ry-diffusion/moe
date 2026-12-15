//! The sidebar's footer (card #623, which absorbs #617), like Claude's: an avatar, "<name> · <bot> ⌄" that opens a
//! menu (talk to a bot, Archived, Settings), and the devices icon. The old footer rows (Archived · N, Settings) stay
//! reachable from the menu, so nothing is lost; the classic layout still draws them (`MOE_SIDEBAR=classic`).

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui::component::{Icon, Sizable as _, h_flex};
use gpui::{AnyElement, Context, Entity, IntoElement, Window, div, prelude::*};

use crate::app::Moe;
use crate::ph;
use crate::theme::{Pal, z};
use crate::theme::{ROW_MAIN, SP_1, SP_2, SP_5, TXT_MD};
use super::{IC_MD, icon};

/// The name shown in the footer: the first name of the system's full user name, else the login with a capital, else `fallback`.
pub(super) fn account_name(full: Option<&str>, login: Option<&str>, fallback: &str) -> String {
    let first = full.and_then(|f| f.split_whitespace().next()).filter(|f| !f.is_empty());
    if let Some(f) = first {
        return f.to_string();
    }
    let login = login.map(str::trim).filter(|l| !l.is_empty() && *l != "root");
    let Some(l) = login else { return fallback.to_string() };
    let mut c = l.chars();
    c.next().map_or_else(|| fallback.to_string(), |f| f.to_uppercase().chain(c).collect())
}

/// The full name in a passwd line (`login:x:uid:gid:GECOS:home:shell`): the GECOS field up to its first comma.
pub(super) fn gecos_name(line: &str) -> Option<String> {
    let g = line.trim().split(':').nth(4)?.split(',').next()?.trim();
    (!g.is_empty()).then(|| g.to_string())
}

/// The system's full name for the current user, asked once: `id -F` on macOS (what `NSFullUserName` returns), the passwd GECOS on Linux.
fn system_full_name(login: Option<&str>) -> Option<String> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let run = |cmd: &str, args: &[&str]| std::process::Command::new(cmd).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        if cfg!(target_os = "macos") {
            run("id", &["-F"]).filter(|n| !n.is_empty())
        } else {
            run("getent", &["passwd", login?]).and_then(|l| gecos_name(&l))
        }
    })
    .clone()
}

/// What the footer's menu does when an item is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum FooterAction {
    /// A new chat with "@<bot> " in the composer.
    TalkTo(String),
    Archived,
    Settings,
}

impl FooterAction {
    pub(super) fn run(&self, m: &mut Moe, window: &mut Window, cx: &mut Context<Moe>) {
        tracing::debug!(action = ?self, "sidebar footer menu");
        match self {
            Self::TalkTo(bot) => m.new_chat_with_bot(bot, window, cx),
            Self::Archived => m.toggle_archived(cx),
            Self::Settings => m.open_settings(window, cx),
        }
    }
}

impl Moe {
    /// The name the user's messages carry in a group chat: the footer's.
    pub(crate) fn user_first_name(&self) -> String {
        let login = std::env::var("USER").ok();
        account_name(system_full_name(login.as_deref()).as_deref(), login.as_deref(), &self.i18n.t("sb-account-fallback"))
    }

    /// The footer's avatar (cards #626 and #643): the mascot of the first bot, in place of the letter. It thinks while any
    /// conversation is working and goes back to idle (and eventually to sleep) when none is.
    fn footer_avatar(&self, bot: &str, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.sessions().all().any(moe_proto::SessionRead::working);
        let v = self.ui.avatar_view(moe_ui::avatar_stage::Slot::Footer, moe_ui::avatar::Character::of_bot(bot), SP_5, cx);
        v.update(cx, |v, cx| {
            use moe_ui::avatar::Mood;
            if busy {
                v.set_mood(Mood::Thinking, cx);
            } else if v.mood() == Mood::Thinking {
                v.set_mood(Mood::Idle, cx);
            }
        });
        // A pointer over it makes it hop once (nothing under Reduce motion, which the view checks itself).
        let hopper = v.clone();
        div()
            .id("footer-avatar")
            .flex_none()
            .on_hover(move |over, _, cx| {
                if *over {
                    hopper.update(cx, moe_ui::avatar::AvatarView::poke);
                }
            })
            .child(v)
            .into_any_element()
    }

    /// A new chat whose composer starts with "@bot ".
    pub(super) fn new_chat_with_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.new_session(window, cx);
        let text = format!("@{bot} ");
        self.composer.update(cx, |s, cx| crate::app::fill_composer(s, text, window, cx));
    }

    pub(super) fn toggle_archived(&mut self, cx: &mut Context<Self>) {
        self.show_archived = !self.show_archived;
        self.archived_pages = 1;
        self.archived_load_guard = 0.;
        self.projects_scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        cx.notify();
    }
}

/// The menu body: the bots, a separator, Archived (only when there are some) and Settings.
fn menu(entity: Entity<Moe>, archived: usize) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        let (bots, talk, arch, set) = {
            let m = entity.read(cx);
            let i = &m.i18n;
            (m.door_bots().iter().map(|b| b.name.clone()).collect::<Vec<_>>(), i.t("sb-footer-talk"), i.ta("sb-footer-archived", &[("n", archived.into())]), i.t("sb-footer-settings"))
        };
        let item = |label: String, a: FooterAction, menu: PopupMenu| {
            let e = entity.clone();
            let ic = match a {
                FooterAction::Archived => ph!("archive"),
                FooterAction::Settings => ph!("gear-six"),
                FooterAction::TalkTo(_) => ph!("paper-plane-tilt"),
            };
            menu.item(PopupMenuItem::new(label).icon(Icon::empty().path(ic)).on_click(move |_, window, cx| e.update(cx, |m, cx| a.run(m, window, cx))))
        };
        // In the tabs window the Fujoshi is already in every chat (card #647): "Talk to a bot" is only for the rollback screen.
        if !crate::app::tabs_enabled() {
            menu = menu.item(PopupMenuItem::label(talk));
            for b in bots {
                menu = item(format!("@{b}"), FooterAction::TalkTo(b), menu);
            }
            menu = menu.separator();
        }
        if archived > 0 {
            menu = item(arch, FooterAction::Archived, menu);
        }
        item(set, FooterAction::Settings, menu).min_w(z(220.))
    }
}

impl Moe {
    /// The footer row: the account button with its menu, and the devices icon.
    pub(super) fn sidebar_footer(&self, p: Pal, cx: &mut Context<Self>) -> AnyElement {
        let i = &self.i18n;
        let login = std::env::var("USER").ok();
        let name = account_name(system_full_name(login.as_deref()).as_deref(), login.as_deref(), &i.t("sb-account-fallback"));
        let bot = self.door_bots().first().map_or_else(|| "Moe".to_string(), |b| b.name.clone());
        let tabs = crate::app::tabs_enabled();
        let archived = self.sessions().all().filter(|s| s.archived()).count();
        let who = Button::new("sb-account")
            .ghost()
            .small()
            .w_full()
            .h(z(ROW_MAIN))
            .tooltip(if tabs { name.clone() } else { format!("{name} · {bot}") })
            .child(
                h_flex()
                    .w_full()
                    .gap(z(SP_2))
                    .items_center()
                    .child(self.footer_avatar(&bot, cx))
                    .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(p.text).child(if tabs { name.clone() } else { format!("{name} · {bot}") }))
                    .child(icon(ph!("caret-down"), 11., p.muted)),
            )
            .dropdown_menu_with_anchor(gpui::Anchor::BottomLeft, menu(cx.entity(), archived));
        let devices = Button::new("sb-devices")
            .ghost()
            .small()
            .h(z(ROW_MAIN))
            .tooltip(i.t("sb-devices"))
            .child(icon(ph!("laptop"), IC_MD, p.muted))
            .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)));
        h_flex()
            .id("sb-footer")
            .debug_selector(|| "sb-footer".into())
            .w_full()
            .gap(z(SP_1))
            .items_center()
            .child(div().flex_1().min_w_0().child(who))
            .child(div().flex_none().child(devices))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_first_name_then_the_login_then_the_fallback() {
        assert_eq!(account_name(Some("Ada Lovelace"), Some("ada99"), "You"), "Ada");
        assert_eq!(account_name(None, Some("ada"), "You"), "Ada");
        assert_eq!(account_name(Some("  "), Some("  "), "You"), "You");
        assert_eq!(account_name(None, None, "Você"), "Você");
        assert_eq!(account_name(None, Some("root"), "You"), "You");
    }

    #[test]
    fn gecos_gives_the_full_name_before_the_first_comma() {
        assert_eq!(gecos_name("ada:x:1000:1000:Ada Lovelace,,,:/home/ada:/bin/sh").as_deref(), Some("Ada Lovelace"));
        assert_eq!(gecos_name("ada:x:1000:1000::/home/ada:/bin/sh"), None);
        assert_eq!(gecos_name("garbage"), None);
    }

    /// The redesigned sidebar draws the "New chat" row and the footer, and every new string exists in both languages.
    #[gpui::test]
    fn sidebar_draws_the_new_chat_row_and_the_footer(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update(vcx, |m, cx| {
            m.sidebar_open = true;
            cx.notify();
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("sb-footer").is_some(), "footer drawn");
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = moe_i18n::I18n::new(lang);
            for k in ["sb-new", "sb-today", "sb-yesterday", "sb-week", "sb-older", "sb-more-folders-open", "sb-account-fallback", "sb-footer-talk", "sb-footer-settings", "sb-devices"] {
                assert_ne!(i.t(k), k, "{} has {k}", lang.code());
            }
            for (k, n) in [("sb-more-folders", 14), ("sb-footer-archived", 960), ("sb-running", 2)] {
                assert!(!i.ta(k, &[("n", n.into())]).starts_with("sb-"), "{} has {k}", lang.code());
            }
            assert!(i.ta("sb-footer-aria", &[("name", "Z".into()), ("bot", "Moe".into())]).contains("Moe"));
        }
    }

    /// "Archived" lives in the footer menu now: choosing it opens the archive, and again closes it.
    #[gpui::test]
    fn the_archived_menu_item_toggles_the_archive(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = crate::app::characterization::moe(cx);
        assert!(!m.read_with(vcx, |m, _| m.show_archived));
        m.update_in(vcx, |m, window, cx| FooterAction::Archived.run(m, window, cx));
        assert!(m.read_with(vcx, |m, _| m.show_archived));
        m.update_in(vcx, |m, window, cx| FooterAction::Archived.run(m, window, cx));
        assert!(!m.read_with(vcx, |m, _| m.show_archived));
    }

    /// "Talk to a bot" opens a new chat with "@Bot " already typed.
    #[gpui::test]
    fn talking_to_a_bot_opens_a_new_chat_with_the_mention(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = crate::app::characterization::moe(cx);
        m.update_in(vcx, |m, window, cx| FooterAction::TalkTo("Fujoshi".into()).run(m, window, cx));
        assert!(m.read_with(vcx, |m, _| matches!(m.current_screen(), moe_ui::nav::Screen::NewChat)));
        let text = m.read_with(vcx, |m, cx| m.composer.read(cx).value().to_string());
        assert_eq!(text, "@Fujoshi ");
    }

    fn lum(c: gpui::Hsla) -> f32 {
        let c = c.to_rgb();
        let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn contrast(a: gpui::Hsla, b: gpui::Hsla) -> f32 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// WCAG AA (4.5:1) for every text colour the redesigned sidebar uses, on the sidebar surface and on the
    /// selected-row surface (the accent tint over it), in light and dark.
    #[test]
    fn sidebar_text_meets_aa_in_both_themes() {
        for dark in [false, true] {
            let p = Pal::new(dark);
            let sel_over = |bg: gpui::Hsla| {
                // the 12–15 % accent tint composited over the chrome
                let (b, a, t) = (bg.to_rgb(), p.acc.to_rgb(), p.sel.a);
                gpui::Rgba { r: b.r + (a.r - b.r) * t, g: b.g + (a.g - b.g) * t, b: b.b + (a.b - b.b) * t, a: 1. }.into()
            };
            for (name, fg) in [("text", p.text), ("muted", p.muted), ("subtle", p.subtle), ("acc", p.acc)] {
                for (surface, bg) in [("chrome", p.chrome), ("selected", sel_over(p.chrome))] {
                    // the accent is a label on the chrome only (the running chip), never on the selection
                    // and the quiet `subtle` is the section headers and idle times, never on a selected row (those use `muted`)
                    if surface == "selected" && (name == "acc" || name == "subtle") {
                        continue;
                    }
                    let r = contrast(fg, bg);
                    assert!(r >= 4.5, "{name} on {surface} (dark={dark}) is {r:.2}:1");
                }
            }
        }
    }
}
