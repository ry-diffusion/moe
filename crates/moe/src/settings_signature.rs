//! Settings → Agents → "Signature in commits and PRs" (card #496): one choice for every engine Moe starts, global with an
//! optional override per project. Reading and writing go through the Host (`moe_host::attribution`, ADR 0053); this file is the
//! shell's half (the page is `moe_ui::settings::engines`), so a headless test can drive it without a window.

use moe_host::attribution::FOLLOW;
use moe_i18n::I18n;

pub(crate) fn options(i: &I18n, with_follow: bool) -> Vec<(String, String)> {
    let mut v = Vec::new();
    if with_follow {
        v.push((FOLLOW.into(), i.t("set-sign-follow")));
    }
    v.extend([("none".into(), i.t("set-sign-none")), ("agent".into(), i.t("set-sign-agent")), ("custom".into(), i.t("set-sign-custom"))]);
    v
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use moe_acp::Attribution;
    use moe_host::attribution::{self as host, mode_of, pick_mode};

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
    fn the_options_are_built_in_both_languages_with_every_label() {
        for lang in [Lang::En, Lang::PtBr] {
            let i = I18n::new(lang);
            for id in ["set-sign-title", "set-sign-hint", "set-sign-mode", "set-sign-none", "set-sign-agent", "set-sign-custom", "set-sign-commit", "set-sign-pr", "set-sign-limit", "set-sign-follow"] {
                assert_ne!(i.t(id), id, "{id} missing in {}", lang.code());
            }
            assert_eq!(options(&i, false).len(), 3);
            assert_eq!(options(&i, true)[0].0, FOLLOW);
        }
        assert_eq!(I18n::new(Lang::PtBr).t("set-sign-none"), "Nenhuma");
    }
}
