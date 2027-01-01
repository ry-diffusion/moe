//! Who of the council comments on an issue, and how one is called (MOE-1590). Pure: who asks, starts and keeps is the Host's.
//!
//! The members who comment are not the voters of Full Self Developing ([`crate::council::ROLES`]): the three are among these four.

use crate::mention;

/// The members, by the code kept in the database and in the settings, with the name each is called by after "@Conselho/".
pub const MEMBERS: [(&str, &str); 4] = [("product", "Produto"), ("engineering", "Engenharia"), ("risk", "Risco"), ("ux", "UX")];

/// What calls the council: all of it alone, or one with "/Name" after it. The second is how it reads in English.
const COUNCIL: [&str; 2] = ["Conselho", "Council"];

/// How many times in a row one agent asks the same member in an issue; the doubt is the person's then.
pub const ASKS_IN_A_ROW: usize = 3;

/// The name a member is called by: "UX". `None`: there is no such member.
pub fn name_of(code: &str) -> Option<&'static str> {
    MEMBERS.iter().find(|m| m.0 == code).map(|m| m.1)
}

/// "@Conselho/UX".
pub fn handle(code: &str) -> String {
    format!("@{}/{}", COUNCIL[0], name_of(code).unwrap_or(code))
}

/// The skill a member has loaded when the person chose none.
pub fn default_skill(code: &str) -> Option<&'static str> {
    (code == "ux").then_some("gud-ux")
}

/// The members `text` calls, each once, in the order of [`MEMBERS`]. A line quoted from somebody else (`> `) calls nobody, and neither does a
/// name there is no member of ("@Conselho/Design").
pub fn called(text: &str) -> Vec<&'static str> {
    let names: Vec<String> = COUNCIL.iter().flat_map(|c| MEMBERS.iter().map(move |m| format!("{c}/{}", m.1)).chain([(*c).to_string()])).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut all = [false; MEMBERS.len()];
    for line in text.lines().filter(|l| !l.trim_start().starts_with('>')) {
        for (i, at) in mention::calls(line, &names) {
            match names[i].split_once('/') {
                Some((_, one)) => MEMBERS.iter().enumerate().filter(|(_, m)| m.1 == one).for_each(|(n, _)| all[n] = true),
                // "@Conselho/Design" is not the whole council.
                None if !line[at.end..].starts_with('/') => all = [true; MEMBERS.len()],
                None => {}
            }
        }
    }
    MEMBERS.iter().zip(all).filter(|(_, on)| *on).map(|(m, _)| m.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_member_or_the_four_are_called_and_nothing_else() {
        assert_eq!(called("@Conselho/UX, o botão cabe?"), ["ux"]);
        assert_eq!(called("ver com @conselho/risco e @Conselho/Produto."), ["product", "risk"]);
        assert_eq!(called("@Conselho o que acham?"), ["product", "engineering", "risk", "ux"]);
        assert_eq!(called("@Council/Engenharia @Conselho/Engenharia"), ["engineering"]);
        for none in ["@Conselho/Design", "@Conselho/", "o conselho/UX", "a@Conselho", "> @Conselho/UX disse ele", "@Conselheiro"] {
            assert!(called(none).is_empty(), "{none}");
        }
        assert_eq!(handle("ux"), "@Conselho/UX");
        assert!(crate::council::ROLES.iter().all(|r| name_of(r).is_some()), "the voters are among them");
        assert_eq!((default_skill("ux"), default_skill("risk")), (Some("gud-ux"), None));
    }
}
