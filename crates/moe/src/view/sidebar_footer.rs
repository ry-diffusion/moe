//! The sidebar's footer: the views live in `moe_ui::sidebar_footer`; what stays here is the system's name, the shell
//! half of its actions and the tests that need the whole `Moe`.

use gpui::{Context, Window};
use moe_ui::sidebar_footer::{account_name, gecos_name};

use crate::app::Moe;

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

impl Moe {
    /// The name the user's messages carry in a group chat: the footer's.
    pub(crate) fn user_first_name(&self) -> String {
        let login = std::env::var("USER").ok();
        account_name(system_full_name(login.as_deref()).as_deref(), login.as_deref(), &self.i18n.t("sb-account-fallback"))
    }

    /// A new chat whose composer starts with "@bot ".
    pub(crate) fn new_chat_with_bot(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.new_session(window, cx);
        let text = format!("@{bot} ");
        self.composer.update(cx, |s, cx| crate::app::fill_composer(s, text, window, cx));
    }

    pub(crate) fn toggle_archived(&mut self, cx: &mut Context<Self>) {
        self.show_archived = !self.show_archived;
        self.archived_pages = 1;
        self.archived_load_guard = 0.;
        self.projects_scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use moe_ui::sidebar_footer::FooterAction;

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
            for k in ["sb-new", "sb-today", "sb-yesterday", "sb-week", "sb-older", "grp-pinned", "grp-none", "sb-account-fallback", "sb-footer-talk", "sb-footer-settings", "sb-footer-language", "sb-devices"] {
                assert_ne!(i.t(k), k, "{} has {k}", lang.code());
            }
            for (k, n) in [("sb-folders-tip", 14), ("sb-footer-archived", 960), ("sb-running", 2)] {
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
}
