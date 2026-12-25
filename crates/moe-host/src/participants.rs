//! Who a message in a group chat is for (card #647). A chat of the Chat tab has the user, the **Fujoshi** (who answers when no one else
//! was called) and the **projects mentioned**. "@Projeto A do this" brings that project into the same chat; a message with no "@" goes
//! to the Fujoshi. This module is the pure half: which participant(s) a text calls, by the names of the projects as the system knows
//! them. The sessions behind the participants are `bot_reply.rs`.

use std::path::PathBuf;

use moe_core::Cmd;

/// A project that can be mentioned: where it is and the name the sidebar shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mentionable {
    pub path: PathBuf,
    pub name: String,
}

/// What one project is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectAsk {
    pub path: PathBuf,
    pub name: String,
    /// What follows the mention (up to the next mention); when empty, the text before the first mention. May be empty still.
    pub ask: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// No project was called: the Fujoshi answers, and `ask` is the text (without a leading "@Fujoshi").
    Fujoshi(String),
    /// One or more projects were called (in the order written, each once); the Fujoshi does not answer over them.
    Projects(Vec<ProjectAsk>),
    /// The message starts with "@Name" and no project or participant is called that.
    Unknown(String),
}

pub use moe_core::group_chat::{FUJOSHI_NAME, participant_id, project_of};

/// A mention of a project at `at` (an "@" at the start or after whitespace): the project's index and where the mention ends. The longest
/// name wins ("Projeto A2" over "Projeto A"), and the name must be followed by whitespace, punctuation or the end.
fn mention_at(text: &str, at: usize, projects: &[Mentionable]) -> Option<(usize, usize)> {
    let rest = text[at..].strip_prefix('@')?;
    let lower = rest.to_lowercase();
    let mut best: Option<(usize, usize)> = None;
    for (i, p) in projects.iter().enumerate() {
        let name = p.name.trim().to_lowercase();
        if name.is_empty() || !lower.starts_with(&name) {
            continue;
        }
        // `to_lowercase` can change byte lengths for a few letters: only a name whose lowercase prefix has the same length counts.
        if rest.len() != lower.len() && rest.get(..name.len()).is_none_or(|h| h.to_lowercase() != name) {
            continue;
        }
        let after = &rest[name.len()..];
        if after.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-') {
            continue;
        }
        if best.is_none_or(|(_, len)| name.len() > len) {
            best = Some((i, name.len()));
        }
    }
    best.map(|(i, len)| (i, at + 1 + len))
}

/// Who "@" may call when `q` was typed after it: the projects first, the Fujoshi last, each with what it is.
pub fn matching(projects: &[Mentionable], q: &str, project: &str, fujoshi: &str) -> Vec<Cmd> {
    let q = q.to_lowercase();
    let all = projects.iter().map(|p| (p.name.as_str(), project)).chain([(FUJOSHI_NAME, fujoshi)]);
    all.filter(|(name, _)| name.to_lowercase().starts_with(&q)).map(|(name, what)| Cmd { name: name.into(), description: what.into(), hint: String::new() }).collect()
}

/// The participants a message calls.
pub fn route(text: &str, projects: &[Mentionable]) -> Route {
    let text = text.trim();
    let mut found: Vec<(usize, usize, usize)> = vec![]; // (project, start, end)
    let mut from = 0;
    for (at, c) in text.char_indices() {
        if c != '@' || at < from || !(at == 0 || text[..at].chars().next_back().is_some_and(char::is_whitespace)) {
            continue;
        }
        if let Some((p, end)) = mention_at(text, at, projects) {
            found.push((p, at, end));
            from = end;
        }
    }
    if found.is_empty() {
        let first = text.strip_prefix('@').map(|r| r.split_whitespace().next().unwrap_or("").trim_end_matches([',', ':', '.', '!', '?']));
        return match first {
            Some(name) if name.eq_ignore_ascii_case(FUJOSHI_NAME) => {
                let ask = text[1 + name.len()..].trim().trim_start_matches([',', ':']).trim();
                Route::Fujoshi(if ask.is_empty() { text.to_string() } else { ask.to_string() })
            }
            Some(name) if !name.is_empty() && !name.contains(['/', '.', '@']) => Route::Unknown(name.to_string()),
            _ => Route::Fujoshi(text.to_string()),
        };
    }
    let lead = text[..found[0].1].trim();
    let mut out: Vec<ProjectAsk> = vec![];
    for (k, &(p, _, end)) in found.iter().enumerate() {
        let stop = found.get(k + 1).map_or(text.len(), |n| n.1);
        let ask = text[end..stop].trim().trim_start_matches([',', ':']).trim().to_string();
        let ask = if ask.is_empty() { lead.to_string() } else { ask };
        match out.iter_mut().find(|a| a.path == projects[p].path) {
            Some(a) if !ask.is_empty() => {
                if a.ask.is_empty() {
                    a.ask = ask;
                } else {
                    a.ask = format!("{}\n{ask}", a.ask);
                }
            }
            Some(_) => {}
            None => out.push(ProjectAsk { path: projects[p].path.clone(), name: projects[p].name.clone(), ask }),
        }
    }
    Route::Projects(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ps() -> Vec<Mentionable> {
        ["Projeto A", "Projeto A2", "Projeto B"].iter().map(|n| Mentionable { path: PathBuf::from(format!("/p/{n}")), name: (*n).into() }).collect()
    }

    fn asks(r: Route) -> Vec<(String, String)> {
        match r {
            Route::Projects(v) => v.into_iter().map(|a| (a.name, a.ask)).collect(),
            other => panic!("not projects: {other:?}"),
        }
    }

    #[test]
    fn the_projects_come_before_the_fujoshi_and_only_by_how_the_name_starts() {
        let names = |q| matching(&ps(), q, "p", "f").into_iter().map(|c| (c.name, c.description)).collect::<Vec<_>>();
        assert_eq!(names("").iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["Projeto A", "Projeto A2", "Projeto B", FUJOSHI_NAME]);
        assert_eq!(names("projeto a2"), [("Projeto A2".into(), "p".into())]);
        assert_eq!(names("FU"), [(FUJOSHI_NAME.into(), "f".into())]);
        assert_eq!(names("Projeto A faz"), []);
    }

    #[test]
    fn no_mention_goes_to_the_fujoshi() {
        assert_eq!(route("oi, tudo bem?", &ps()), Route::Fujoshi("oi, tudo bem?".into()));
        assert_eq!(route("@Fujoshi o que acha?", &ps()), Route::Fujoshi("o que acha?".into()));
        assert_eq!(route("fala com a@b.com", &ps()), Route::Fujoshi("fala com a@b.com".into()), "an e-mail is no mention");
    }

    #[test]
    fn a_project_name_may_have_spaces_and_the_longest_wins() {
        assert_eq!(asks(route("@Projeto A faz isso", &ps())), [("Projeto A".into(), "faz isso".into())]);
        assert_eq!(asks(route("@projeto a2 faz aquilo", &ps())), [("Projeto A2".into(), "faz aquilo".into())]);
        assert_eq!(asks(route("@Projeto A, faz isso", &ps())), [("Projeto A".into(), "faz isso".into())]);
    }

    #[test]
    fn two_projects_are_two_asks_and_the_lead_is_shared_when_a_mention_has_no_text() {
        assert_eq!(asks(route("@Projeto A lê o README @Projeto B roda os testes", &ps())), [("Projeto A".into(), "lê o README".into()), ("Projeto B".into(), "roda os testes".into())]);
        assert_eq!(asks(route("veja a build @Projeto A @Projeto B", &ps())), [("Projeto A".into(), "veja a build".into()), ("Projeto B".into(), "veja a build".into())]);
        assert_eq!(asks(route("@Projeto A x @Projeto A y", &ps())), [("Projeto A".into(), "x\ny".into())], "a project is one participant");
    }

    #[test]
    fn an_at_name_that_is_nobody_is_unknown_only_at_the_start() {
        assert_eq!(route("@Nobody faz isso", &ps()), Route::Unknown("Nobody".into()));
        assert_eq!(route("olha o @types/node", &ps()), Route::Fujoshi("olha o @types/node".into()), "not at the start");
        assert_eq!(route("@types/node quebrou", &ps()), Route::Fujoshi("@types/node quebrou".into()), "a path is no name");
        assert_eq!(route("@Projeto Axe faz", &ps()), Route::Unknown("Projeto".into()), "a name is whole");
    }

    #[test]
    fn participant_ids_round_trip() {
        let id = participant_id(std::path::Path::new("/p/Projeto A"));
        assert_eq!(project_of(&id), Some(PathBuf::from("/p/Projeto A")));
        assert_eq!(project_of("fujoshi"), None);
    }
}
