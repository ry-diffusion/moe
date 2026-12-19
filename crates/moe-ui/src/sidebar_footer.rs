//! The sidebar's footer (cards #623 and #732): a plain avatar with the user's initials, "<name> · <context> ⌄" that opens the
//! account menu (Settings, Language, Devices, Archived, talk to a bot), and the devices icon. No character is drawn here. Card #683
//! moved it here from the shell: the system's full name (`id -F`) stays in the shell behind `ShellReads::user_first_name`.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use gpui::component::{Icon, Sizable as _, h_flex};
use gpui::{AnyElement, Context, Entity, FontWeight, IntoElement, Window, div, prelude::*};
use moe_core::ph;

use crate::menu::{MoeDropdown as _};
use crate::kit::{IC_MD, icon};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, SP_1, SP_2, TXT_BASE, TXT_MD, z};

/// The footer's measures (card #732, reference measures), in design units: the account row is 44 points tall inside a 54-point
/// footer, the avatar a 22-point square with a 5.5-point radius and 10-point initials.
pub const FOOTER_ROW_H: f32 = 36.;
pub const AVATAR: f32 = 18.;
pub const AVATAR_RADIUS: f32 = 4.5;
pub const AVATAR_TEXT: f32 = 8.5;
/// The account menu is as wide as the sidebar less its insets (reference: 337.5 of 358 points).
pub const MENU_W: f32 = crate::sidebar::SIDEBAR_W - 2. * SP_2;

/// The letters of the plain avatar: the first letters of the first two words, or the first two letters of a single word, in capitals.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let letters: String = match words.as_slice() {
        [] => String::new(),
        [one] => one.chars().filter(|c| c.is_alphanumeric()).take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    letters.to_uppercase()
}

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
    Language,
}

impl FooterAction {
    pub fn run<S: ShellActions>(&self, m: &mut S, window: &mut Window, cx: &mut Context<S>) {
        tracing::debug!(action = ?self, "sidebar footer menu");
        match self {
            Self::TalkTo(bot) => m.new_chat_with_bot(bot, window, cx),
            Self::Archived => m.toggle_archived(cx),
            Self::Settings => m.open_settings(window, cx),
            Self::Language => m.toggle_lang(window, cx),
        }
    }

    /// The 16-point icon at the row's left.
    pub fn icon(&self) -> &'static str {
        match self {
            Self::Archived => ph!("archive"),
            Self::Settings => ph!("gear-six"),
            Self::Language => ph!("globe-simple"),
            Self::TalkTo(_) => ph!("paper-plane-tilt"),
        }
    }
}

/// One row of the account menu, as data (so the order and the sections are tested without a window).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuRow {
    /// A grey line that is not pressed: the identity at the top, a section's name.
    Header(String),
    Item { label: String, action: FooterAction },
    Separator,
}

/// The account menu (card #732): the identity in grey, then the app's own items (Settings with its shortcut, Language), a
/// section for the archive when there is one, and, outside the tabs window, a section to talk to a bot.
pub fn menu_rows(identity: &str, settings: &str, language: &str, archived: Option<String>, talk: Option<(String, Vec<String>)>) -> Vec<MenuRow> {
    let mut rows = vec![
        MenuRow::Header(identity.to_string()),
        MenuRow::Item { label: settings.to_string(), action: FooterAction::Settings },
        MenuRow::Item { label: language.to_string(), action: FooterAction::Language },
    ];
    if let Some(label) = archived {
        rows.push(MenuRow::Separator);
        rows.push(MenuRow::Item { label, action: FooterAction::Archived });
    }
    if let Some((title, bots)) = talk.filter(|(_, b)| !b.is_empty()) {
        rows.push(MenuRow::Separator);
        rows.push(MenuRow::Header(title));
        rows.extend(bots.into_iter().map(|b| MenuRow::Item { label: format!("@{b}"), action: FooterAction::TalkTo(b) }));
    }
    rows
}

/// "<name> · <context>", or the name alone.
pub fn identity(name: &str, context: Option<&str>) -> String {
    match context.map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => format!("{name} · {c}"),
        None => name.to_string(),
    }
}

/// The context beside the name: the project on screen (a board's, or the current session's), else the first bot outside the
/// tabs window.
fn context_of<S: ShellReads>(reads: &S) -> Option<String> {
    let project = reads.board_project().or_else(|| reads.current_id().and_then(|id| reads.sessions().get(id)).map(|s| s.cwd().to_path_buf()));
    project.map(|p| reads.project_name(&p)).filter(|n| !n.trim().is_empty()).or_else(|| (!reads.tabs_enabled()).then(|| reads.door_bot_names().into_iter().next()).flatten())
}

fn menu<S: ShellActions + ShellReads>(entity: Entity<S>, archived: usize) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
    move |mut menu, _, cx| {
        let rows = {
            let m = entity.read(cx);
            let i = m.i18n();
            let talk = (!m.tabs_enabled()).then(|| (i.t("sb-footer-talk"), m.door_bot_names()));
            menu_rows(
                &identity(&m.user_first_name(), context_of(m).as_deref()),
                &i.t("sb-footer-settings"),
                &i.t("sb-footer-language"),
                (archived > 0).then(|| i.ta("sb-footer-archived", &[("n", archived.into())])),
                talk,
            )
        };
        for row in rows {
            menu = match row {
                MenuRow::Header(text) => menu.item(PopupMenuItem::label(text)),
                MenuRow::Separator => menu.separator(),
                MenuRow::Item { label, action } => {
                    let e = entity.clone();
                    let item = PopupMenuItem::new(label).icon(Icon::empty().path(action.icon()));
                    // The shortcut at the row's right comes from the bound action (⌘, for Settings).
                    let item = match action {
                        FooterAction::Settings => item.action(Box::new(crate::actions::OpenSettings)),
                        FooterAction::Language => item.action(Box::new(crate::actions::ToggleLang)),
                        _ => item,
                    };
                    menu.item(item.on_click(move |_, window, cx| e.update(cx, |m, cx| action.run(m, window, cx))))
                }
            };
        }
        menu.min_w(z(MENU_W))
    }
}

/// The plain avatar (card #732): a small rounded square with the user's initials. No character, no animation.
pub fn account_avatar(name: &str, p: Pal) -> impl IntoElement {
    div()
        .debug_selector(|| "sb-account-avatar".into())
        .flex()
        .flex_none()
        .size(z(AVATAR))
        .items_center()
        .justify_center()
        .rounded(z(AVATAR_RADIUS))
        .bg(p.fill)
        .text_size(z(AVATAR_TEXT))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .child(initials(name))
}

/// The footer row: the account button with its menu, and the devices icon. `name` is the account name (`ShellReads::user_first_name`).
pub fn sidebar_footer<S: ShellActions + ShellReads>(reads: &S, p: Pal, cx: &mut Context<S>) -> AnyElement {
    let i = reads.i18n();
    let name = reads.user_first_name();
    let context = context_of(reads);
    let archived = reads.sessions().all().filter(|s| s.archived()).count();
    let who = Button::new("sb-account")
        .ghost()
        .small()
        .w_full()
        .h(z(FOOTER_ROW_H))
        .tooltip(identity(&name, context.as_deref()))
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(z(SP_2))
                .items_center()
                .child(account_avatar(&name, p))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(z(SP_1))
                        .items_center()
                        .child(div().debug_selector(|| "sb-account-name".into()).flex_none().text_size(z(TXT_BASE)).text_color(p.text).child(name.clone()))
                        .when_some(context, |d, c| d.child(div().flex_none().text_size(z(TXT_BASE)).text_color(p.muted).child("·")).child(div().debug_selector(|| "sb-account-context".into()).min_w_0().truncate().text_size(z(TXT_MD)).text_color(p.muted).child(c))),
                )
                .child(icon(ph!("caret-down"), 10., p.muted)),
        )
        .moe_dropdown_with_anchor(gpui::Anchor::BottomLeft, menu(cx.entity(), archived));
    let devices = Button::new("sb-devices")
        .ghost()
        .small()
        .h(z(FOOTER_ROW_H))
        .tooltip(i.t("sb-devices"))
        .child(icon(ph!("laptop"), IC_MD, p.muted))
        .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx)));
    h_flex()
        .id("sb-footer")
        .debug_selector(|| "sb-footer".into())
        .w_full()
        .px(z(SP_1))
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
    fn the_avatar_is_two_capital_letters() {
        assert_eq!(initials("Eu"), "EU");
        assert_eq!(initials("eu mesma"), "EM");
        assert_eq!(initials("  "), "");
        assert_eq!(initials("x"), "X");
        assert_eq!(initials("Você"), "VO");
    }

    /// Card #732: the identity in grey first, the app's items, then a section per kind, each after a divider.
    #[test]
    fn the_account_menu_has_a_grey_identity_and_sections_with_dividers() {
        use MenuRow::{Header, Item, Separator};
        let rows = menu_rows(&identity("Eu", Some("Empresa")), "Ajustes", "Idioma", Some("Arquivadas (3)".into()), Some(("Falar com um bot".into(), vec!["Moe".into()])));
        assert_eq!(
            rows,
            vec![
                Header("Eu · Empresa".into()),
                Item { label: "Ajustes".into(), action: FooterAction::Settings },
                Item { label: "Idioma".into(), action: FooterAction::Language },
                Separator,
                Item { label: "Arquivadas (3)".into(), action: FooterAction::Archived },
                Separator,
                Header("Falar com um bot".into()),
                Item { label: "@Moe".into(), action: FooterAction::TalkTo("Moe".into()) },
            ]
        );
        // Nothing archived and the tabs window: only the identity and the app's own items, no dangling divider.
        let rows = menu_rows(&identity("Eu", None), "Settings", "Language", None, None);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], Header("Eu".into()));
        assert!(!rows.contains(&Separator));
        assert!(menu_rows("Eu", "S", "L", None, Some(("Talk".into(), vec![]))).iter().all(|r| *r != Separator), "no bots, no section");
        // Every item has an icon of its own.
        for a in [FooterAction::Settings, FooterAction::Language, FooterAction::Archived, FooterAction::TalkTo("Moe".into())] {
            assert!(a.icon().starts_with("phosphor/") && a.icon().ends_with(".svg"));
        }
        assert!((crate::sidebar_measures::points(MENU_W) - 278.4).abs() < 0.1, "the menu is the sidebar less its insets");
        assert!((crate::sidebar_measures::points(AVATAR) - 22.).abs() <= 0.5, "the avatar is 22 points");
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

    /// WCAG AA (4.5:1) for every text colour the sidebar uses, on the sidebar surface and on the selected-row surface (the
    /// text colour laid over it, card #732), in light and dark.
    #[test]
    fn sidebar_text_meets_aa_in_both_themes() {
        for dark in [false, true] {
            let p = Pal::new(dark);
            let over = |fg: gpui::Hsla, bg: gpui::Hsla| -> gpui::Hsla {
                let (b, a, t) = (bg.to_rgb(), fg.to_rgb(), fg.a);
                gpui::Rgba { r: b.r + (a.r - b.r) * t, g: b.g + (a.g - b.g) * t, b: b.b + (a.b - b.b) * t, a: 1. }.into()
            };
            let selected = over(p.sel, p.chrome);
            for (name, fg) in [("text", p.text), ("muted", p.muted), ("subtle", p.subtle), ("acc", p.acc)] {
                let r = contrast(fg, p.chrome);
                assert!(r >= 4.5, "{name} on chrome (dark={dark}) is {r:.2}:1");
            }
            // A selected row draws its name in `text` and what is secondary in `on_sel`; `muted`, `subtle` and the accent are never on it.
            for (name, fg) in [("text", p.text), ("on_sel", over(p.on_sel(), selected))] {
                let r = contrast(fg, selected);
                assert!(r >= 4.5, "{name} on selected (dark={dark}) is {r:.2}:1");
            }
        }
    }
}
