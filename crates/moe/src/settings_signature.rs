//! Settings → Agents → "Signature in commits and PRs" (card #496): one choice for every engine Moe starts, global with an
//! optional override per project. Reading and writing go through the Host (`moe_host::attribution`, ADR 0053); this file is
//! the fields and the little logic behind them, so a headless test can drive both without a window.

use std::path::{Path, PathBuf};

use gpui::{ParentElement as _, SharedString, Styled as _};
use gpui::component::setting::{SettingField, SettingGroup, SettingItem};
use moe_acp::Attribution;
use moe_host::attribution as host;
use moe_i18n::I18n;

/// The project row's value when the project has no override of its own.
pub(crate) const FOLLOW: &str = "follow";

fn options(i: &I18n, with_follow: bool) -> Vec<(SharedString, SharedString)> {
    let mut v = Vec::new();
    if with_follow {
        v.push((FOLLOW.into(), i.t("set-sign-follow").into()));
    }
    v.extend([("none".into(), i.t("set-sign-none").into()), ("agent".into(), i.t("set-sign-agent").into()), ("custom".into(), i.t("set-sign-custom").into())]);
    v
}

/// The mode shown for a project (or the global one with `None`): a mode code, or `FOLLOW`.
pub(crate) fn mode_of(project: Option<&Path>) -> &'static str {
    match project {
        None => host::global().code(),
        Some(p) => host::project_override(p).map_or(FOLLOW, |a| a.code()),
    }
}

/// A pick in the dropdown: writes through the Host.
pub(crate) fn pick_mode(project: Option<&Path>, code: &str) {
    match project {
        None => {
            let (commit, pr) = host::global_texts();
            host::set_global(&Attribution::from_parts(Some(code), &commit, &pr));
        }
        // Custom on a project starts from the global texts (an empty pair means "the global ones").
        Some(p) => host::set_project(p, (code != FOLLOW).then(|| Attribution::from_parts(Some(code), "", "")).as_ref()),
    }
}

/// The group: the global dropdown and texts, what each engine does about it, and one override row per project.
pub(crate) fn group(i: &I18n, projects: &[PathBuf]) -> SettingGroup {
    let mut g = SettingGroup::new().title(i.t("set-sign-title")).description(i.t("set-sign-hint"));
    g = g.item(SettingItem::new(
        i.t("set-sign-mode"),
        SettingField::dropdown(options(i, false), |_| SharedString::from(mode_of(None)), |v, _| pick_mode(None, &v)),
    ));
    g = g.item(
        SettingItem::new(
            i.t("set-sign-commit"),
            SettingField::input(|_| SharedString::from(host::global_texts().0), |v, _| {
                let (_, pr) = host::global_texts();
                host::set_global_texts(&v, &pr);
            }),
        )
        .description(i.t("set-sign-commit-hint")),
    );
    g = g.item(
        SettingItem::new(
            i.t("set-sign-pr"),
            SettingField::input(|_| SharedString::from(host::global_texts().1), |v, _| {
                let (commit, _) = host::global_texts();
                host::set_global_texts(&commit, &v);
            }),
        )
        .description(i.t("set-sign-pr-hint")),
    );
    // Said in the UI because it is true: only some engines have a control (host::engine_honours).
    let limited: Vec<_> = moe_acp::AgentKind::ALL.into_iter().filter(|a| !host::engine_honours(*a)).collect();
    if !limited.is_empty() {
        g = g.item(SettingItem::render({
            let text = SharedString::from(i.t("set-sign-limit"));
            move |_, _, _| gpui::div().text_sm().child(text.clone())
        }));
    }
    for proj in projects {
        let name = proj.file_name().map_or_else(|| proj.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (get_p, set_p) = (proj.clone(), proj.clone());
        g = g.item(SettingItem::new(
            i.ta("set-sign-project", &[("project", name.into())]),
            SettingField::dropdown(options(i, true), move |_| SharedString::from(mode_of(Some(&get_p))), move |v, _| pick_mode(Some(&set_p), &v)),
        ));
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_i18n::Lang;

    #[test]
    fn the_dropdown_writes_through_the_host_for_the_global_and_a_project() {
        let p = Path::new("/nonexistent/496-ui-project");
        // Starts on the default: none, and the project follows it.
        assert_eq!(mode_of(None), "none");
        assert_eq!(mode_of(Some(p)), FOLLOW);
        pick_mode(None, "custom");
        host::set_global_texts("Co-Authored-By: Me <me@x>", "feito com Moe");
        assert_eq!(host::effective(Some(p)), Attribution::Custom { commit: "Co-Authored-By: Me <me@x>".into(), pr: "feito com Moe".into() });
        // A project picks its own mode; custom without texts of its own uses the global ones.
        pick_mode(Some(p), "agent");
        assert_eq!((mode_of(None), mode_of(Some(p))), ("custom", "agent"));
        assert_eq!(host::effective(Some(p)), Attribution::Agent);
        pick_mode(Some(p), "custom");
        assert_eq!(host::effective(Some(p)).commit_text(), "Co-Authored-By: Me <me@x>");
        // Following again; switching the global to none keeps the typed texts for later.
        pick_mode(Some(p), FOLLOW);
        pick_mode(None, "none");
        assert_eq!((mode_of(Some(p)), host::effective(Some(p))), (FOLLOW, Attribution::None));
        assert_eq!(host::global_texts().0, "Co-Authored-By: Me <me@x>");
    }

    #[test]
    fn the_group_is_built_in_both_languages_with_every_label() {
        for lang in [Lang::En, Lang::PtBr] {
            let i = I18n::new(lang);
            for id in ["set-sign-title", "set-sign-hint", "set-sign-mode", "set-sign-none", "set-sign-agent", "set-sign-custom", "set-sign-commit", "set-sign-pr", "set-sign-limit", "set-sign-follow"] {
                assert_ne!(i.t(id), id, "{id} missing in {}", lang.code());
            }
            let _ = group(&i, &[PathBuf::from("/nonexistent/496-ui-project")]);
        }
        assert_eq!(I18n::new(Lang::PtBr).t("set-sign-none"), "Nenhuma");
    }

    /// A page with just this group, drawn in a headless window (what ⌘, shows under Agents).
    struct PageHarness(I18n);

    impl gpui::Render for PageHarness {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::component::setting::{SettingPage, Settings};
            let page = SettingPage::new("Agents").groups([group(&self.0, &[PathBuf::from("/nonexistent/496-ui-project")])]);
            Settings::new("signature-test").pages([page])
        }
    }

    #[gpui::test]
    fn the_group_renders_headless_in_both_languages(cx: &mut gpui::TestAppContext) {
        cx.update(gpui::component::init);
        for lang in [Lang::En, Lang::PtBr] {
            let (_, vcx) = cx.add_window_view(move |_, _| PageHarness(I18n::new(lang)));
            vcx.run_until_parked();
            // A frame draws without panicking; the page is the only content of the window.
            assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0);
        }
    }
}
