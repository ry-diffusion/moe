//! The sidebar's footer (card #623, which absorbs #617), like Claude's: an avatar, "<name> · <bot> ⌄" that opens a
//! menu (talk to a bot, Archived, Settings), and the devices icon. Card #683 moved it here from the shell: the system's
//! full name (`id -F`) stays in the shell behind `ShellReads::user_first_name`.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use gpui::component::{Icon, Sizable as _, h_flex};
use gpui::{AnyElement, Context, Entity, IntoElement, Window, div, prelude::*};
use moe_core::ph;

use crate::menu::{MoeDropdown as _};
use crate::kit::{IC_MD, icon};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, ROW_MAIN, SP_1, SP_2, SP_5, TXT_MD, z};

/// The name shown in the footer: the first name of the system's full user name, else the login with a capital, else `fallback`.
pub fn account_name(full: Option<&str>, login: Option<&str>, fallback: &str) -> String {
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
pub fn gecos_name(line: &str) -> Option<String> {
    let g = line.trim().split(':').nth(4)?.split(',').next()?.trim();
    (!g.is_empty()).then(|| g.to_string())
}

/// What the footer's menu does when an item is chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FooterAction {
    /// A new chat with "@<bot> " in the composer.
    TalkTo(String),
    Archived,
    Settings,
}

impl FooterAction {
    pub fn run<S: ShellActions>(&self, m: &mut S, window: &mut Window, cx: &mut Context<S>) {
        tracing::debug!(action = ?self, "sidebar footer menu");
        match self {
            Self::TalkTo(bot) => m.new_chat_with_bot(bot, window, cx),
            Self::Archived => m.toggle_archived(cx),
            Self::Settings => m.open_settings(window, cx),
        }
    }
}

/// The menu body: the bots, a separator, Archived (only when there are some) and Settings.
fn menu<S: ShellActions + ShellReads>(entity: Entity<S>, archived: usize) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        let (bots, talk, arch, set, tabs) = {
            let m = entity.read(cx);
            let i = m.i18n();
            (m.door_bot_names(), i.t("sb-footer-talk"), i.ta("sb-footer-archived", &[("n", archived.into())]), i.t("sb-footer-settings"), m.tabs_enabled())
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
        if !tabs {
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

    /// The footer's avatar (cards #626 and #643): the mascot of the first bot, in place of the letter. It thinks while any
    /// conversation is working and goes back to idle (and eventually to sleep) when none is.
fn footer_avatar<S: ShellActions + ShellReads>(reads: &S, bot: &str, cx: &mut Context<S>) -> AnyElement {
    let busy = reads.sessions().all().any(moe_proto::SessionRead::working);
    let v = reads.ui().avatar_view(crate::avatar_stage::Slot::Footer, crate::avatar::Character::of_bot(bot), SP_5, cx);
    v.update(cx, |v, cx| {
        use crate::avatar::Mood;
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
                hopper.update(cx, crate::avatar::AvatarView::poke);
            }
        })
        .child(v)
        .into_any_element()
}


/// The footer row: the account button with its menu, and the devices icon. `name` is the account name (`ShellReads::user_first_name`).
pub fn sidebar_footer<S: ShellActions + ShellReads>(reads: &S, p: Pal, cx: &mut Context<S>) -> AnyElement {
let i = reads.i18n();
let name = reads.user_first_name();
let bot = reads.door_bot_names().into_iter().next().unwrap_or_else(|| "Moe".to_string());
let tabs = reads.tabs_enabled();
let archived = reads.sessions().all().filter(|s| s.archived()).count();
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
                .child(footer_avatar(reads, &bot, cx))
                .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_MD)).text_color(p.text).child(if tabs { name.clone() } else { format!("{name} · {bot}") }))
                .child(icon(ph!("caret-down"), 11., p.muted)),
        )
        .moe_dropdown_with_anchor(gpui::Anchor::BottomLeft, menu(cx.entity(), archived));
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
