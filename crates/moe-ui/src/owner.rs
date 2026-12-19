//! Who a notice is from, in the user's words (card #732). A plugin's id ("scm") is an internal name: on screen it is a human
//! name with an icon ("Repository"), and the app's own notices carry no owner at all.

use moe_core::ph;
use moe_i18n::I18n;

/// A notice's owner as it is shown: a name and the icon beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub name: String,
    pub icon: &'static str,
}

/// The owner of a notice from `plugin`, or `None` for the app's own (they need no label). Known plugins have a translated name;
/// any other gets its id made readable ("stats-band" → "Stats band"), never the raw id.
pub fn owner_of(plugin: &str, i: &I18n) -> Option<Owner> {
    if plugin == crate::toast::APP || plugin.trim().is_empty() {
        return None;
    }
    Some(match plugin {
        "scm" => Owner { name: i.t("owner-scm"), icon: ph!("git-branch") },
        "backboard" => Owner { name: "Backboard".into(), icon: ph!("list-checks") },
        other => Owner { name: readable(other), icon: ph!("package") },
    })
}

/// A plugin id as words: separators become spaces, a scope or version suffix ("name@builtin") is dropped, the first letter is a capital.
pub fn readable(id: &str) -> String {
    let base = id.split('@').next().unwrap_or(id);
    let words = base.split(['-', '_', '.']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut c = words.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugin_id_never_reaches_the_screen_raw() {
        for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
            let i = I18n::new(lang);
            let scm = owner_of("scm", &i).expect("a plugin has an owner");
            assert!(!scm.name.to_lowercase().contains("scm") && !scm.name.starts_with("owner-"), "{}: {:?}", lang.code(), scm);
            assert_eq!(owner_of("backboard", &i).unwrap().name, "Backboard");
            assert_eq!(owner_of("stats-band", &i).unwrap().name, "Stats band");
            assert_eq!(owner_of("cc-plugin_x@builtin", &i).unwrap().name, "Cc plugin x");
            assert_eq!(owner_of(crate::toast::APP, &i), None, "the app's own notices carry no owner");
            assert_eq!(owner_of(" ", &i), None);
        }
    }
}
