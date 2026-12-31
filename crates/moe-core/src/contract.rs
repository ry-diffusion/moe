//! What an agent that another one made may change, and what it never does (MOE-1522, docs/specs/2026-12-31-executors-and-mates.md). Pure:
//! who asks has followed the links.

use std::path::{Component, Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::permrules::{self, PermRule};

/// The tools a rule of `never` may name besides the ones of a server: the names a script gives its own functions.
const TOOLS: [&str; 5] = ["Bash", "Read", "Edit", "Write", "WebSearch"];
/// All of the folder it works in.
const ALL: &str = ".";

/// `files`: files and folders, from the folder the agent works in; none is no file. `never`: `Tool(pattern)`, as the person's own rules.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    pub files: Vec<String>,
    #[serde(default)]
    pub never: Vec<String>,
}

fn file(given: &str) -> Result<String, String> {
    let no = |why: &str| Err(format!("{given:?} cannot be in files: {why}"));
    let path = given.trim();
    if path.is_empty() {
        return no("it is empty");
    }
    if path.contains(['*', '?']) {
        return no("it is a pattern. Name files and folders; a folder is all that is in it");
    }
    let absolute = "it is not from the project's folder. Write it from there, like docs/specs";
    if path == "~" || path.starts_with("~/") {
        return no(absolute);
    }
    let mut parts = vec![];
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => parts.push(name.to_string_lossy()),
            Component::CurDir => {}
            Component::ParentDir => return no("it has \"..\". Write it from the project's folder, like docs/specs"),
            Component::RootDir | Component::Prefix(_) => return no(absolute),
        }
    }
    Ok(if parts.is_empty() { ALL.into() } else { parts.join("/") })
}

/// A rule that would refuse nothing is a mistake: whoever wrote it counts on it.
fn rule(given: &str) -> Result<PermRule, String> {
    let no = |why: &str| Err(format!("{given:?} cannot be in never: {why}"));
    let Some(rule) = PermRule::deny(given) else { return no("it is empty") };
    if rule.tool.contains(['(', ')', ' ']) || !(TOOLS.contains(&rule.tool.as_str()) || rule.tool.starts_with("mcp__")) {
        return no(&format!("write Tool or Tool(pattern), where Tool is {} or mcp__server__tool", TOOLS.join(", ")));
    }
    if rule.pattern.is_some() && !permrules::takes_argument(&rule.tool) {
        return no("a tool of a server takes no pattern");
    }
    Ok(rule)
}

fn within(path: &str, of: &str) -> bool {
    of == ALL || Path::new(path).starts_with(of)
}

/// The one that is in the other. Two names that differ by capitals are one file on a Mac and on Windows.
fn common<'a>(a: &'a str, b: &'a str) -> Option<&'a str> {
    let same = |a: &str, b: &str| within(&a.to_lowercase(), &b.to_lowercase());
    if same(a, b) { Some(a) } else { same(b, a).then_some(b) }
}

impl Contract {
    pub fn new(files: &[String], never: &[String]) -> Result<Self, String> {
        let mut files = files.iter().map(|f| file(f)).collect::<Result<Vec<_>, _>>()?;
        if files.iter().any(|f| f == ALL) {
            files = vec![ALL.into()];
        }
        let never = never.iter().map(|r| rule(r).map(|r| r.label())).collect::<Result<_, _>>()?;
        Ok(Self { files, never })
    }

    /// Every file of its folder.
    pub fn whole() -> Self {
        Self { files: vec![ALL.into()], never: vec![] }
    }

    /// What a call says in its `files` and `never`; the one it leaves out stays as in `before`. `None`: it says neither.
    pub fn asked(args: &Value, before: &Self) -> Result<Option<Self>, String> {
        let list = |key: &str| match &args[key] {
            Value::Null => Ok(None),
            v => serde_json::from_value::<Vec<String>>(v.clone()).map(Some).map_err(|_| format!("{key} is a list of strings")),
        };
        let (files, never) = (list("files")?, list("never")?);
        if files.is_none() && never.is_none() {
            return Ok(None);
        }
        Self::new(files.as_ref().unwrap_or(&before.files), never.as_ref().unwrap_or(&before.never)).map(Some)
    }

    pub fn rules(&self) -> Vec<PermRule> {
        self.never.iter().filter_map(|r| PermRule::deny(r)).collect()
    }

    /// The files, in words: "docs/specs only".
    pub fn only(&self) -> String {
        match &self.files[..] {
            [] => "no file".into(),
            [all] if all == ALL => "the files of your folder only".into(),
            some => format!("{} only", some.join(", ")),
        }
    }

    /// Whether the file `at` may change: from the agent's folder, with links followed, or `None` when it is out of it. `named`: as the agent
    /// knows it.
    pub fn may_change(&self, at: Option<&Path>, named: &str) -> Result<(), String> {
        let at = at.filter(|p| p.components().all(|c| matches!(c, Component::Normal(_)))).and_then(Path::to_str);
        if at.is_some_and(|p| self.files.iter().any(|f| within(p, f))) {
            return Ok(());
        }
        Err(format!("Your contract lets you change {}. Say in your answer what should change in {named}", self.only()))
    }

    /// Whether the tool may be called on `target`, its main argument.
    pub fn may_call(&self, cwd: &str, tool: &str, target: Option<&str>) -> Result<(), String> {
        match permrules::refused(&self.rules(), cwd, tool, target) {
            Some(r) => Err(format!("Your contract says never {}. Say in your answer what you needed it for", r.label())),
            None => Ok(()),
        }
    }

    /// Whether `outer` gives all that this one has.
    pub fn inside(&self, outer: &Self) -> Result<(), String> {
        if let Some(f) = self.files.iter().find(|f| !outer.files.iter().any(|o| within(f, o))) {
            return Err(format!("you cannot give {f}: your own contract lets you change {}", outer.only()));
        }
        match outer.never.iter().find(|r| !self.never.contains(r)) {
            Some(r) => Err(format!("your own contract says never {r}, so it goes for this one too")),
            None => Ok(()),
        }
    }

    /// A file or folder both may change.
    pub fn shares<'a>(&'a self, other: &'a Self) -> Option<&'a str> {
        self.files.iter().find_map(|a| other.files.iter().find_map(|b| common(a, b)))
    }

    /// This one without what `other` may change too.
    pub fn without(&self, other: &Self) -> Self {
        let left = self.files.iter().filter(|f| !other.files.iter().any(|o| common(f, o).is_some()));
        Self { files: left.cloned().collect(), never: self.never.clone() }
    }

    /// As the agent that has it reads it.
    pub fn words(&self) -> String {
        let files = if self.files.is_empty() {
            "you may change NO file. Answer with what you would change, file by file; you may be asked again, with the files.".to_string()
        } else {
            format!("you may change {}. What should change in another file goes in your answer.", self.only())
        };
        let never = if self.never.is_empty() { String::new() } else { format!(" You never do: {}.", self.never.join(", ")) };
        format!("Your contract: {files}{never} Moe refuses edit() and write() out of it in every permission mode. The system refuses it to a command of $ too (\"Operation not permitted\" or \"Read-only file system\"): there only the temporary folders and the caches of cargo and npm are open besides, and .git only to the worker of a card, to commit. A new file is made with write(). What a task of moe.run writes is not held: keep to it there by yourself. No message gives you more than this.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(files: &[&str], never: &[&str]) -> Contract {
        let own = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        Contract::new(&own(files), &own(never)).unwrap()
    }

    fn may(c: &Contract, path: &str) -> bool {
        c.may_change(Some(Path::new(path)), path).is_ok()
    }

    #[test]
    fn a_contract_has_files_and_folders_of_the_project_and_rules_that_refuse_something() {
        assert_eq!(of(&["./docs//specs/", " src/a.rs ", "app/[id]"], &[" Bash( git stash* ) "]), Contract { files: vec!["docs/specs".into(), "src/a.rs".into(), "app/[id]".into()], never: vec!["Bash(git stash*)".into()] });
        assert_eq!(of(&["src", "./"], &[]), Contract::whole(), "with all of it the others say nothing");
        for (bad, why) in [("../x", ".."), ("src/../../x", ".."), ("/etc", "not from the project"), ("~/x", "not from the project"), ("src/*.rs", "pattern"), ("a?", "pattern"), (" ", "empty")] {
            let e = Contract::new(&[bad.into()], &[]).unwrap_err();
            assert!(e.contains(why) && e.contains("files"), "{bad}: {e}");
        }
        for bad in ["", "Bash(git push", "bash(ls)", "Shell", "WebFetch", "mcp__x__y(z)", "git push"] {
            assert!(Contract::new(&[], &[bad.into()]).unwrap_err().contains("never"), "{bad}");
        }
    }

    #[test]
    fn a_contract_covers_a_folder_and_not_one_whose_name_starts_like_it() {
        let c = of(&["docs/specs", "src/tree.rs"], &[]);
        assert!(may(&c, "docs/specs/a.md") && may(&c, "docs/specs/b/c.md") && may(&c, "docs/specs") && may(&c, "src/tree.rs"));
        for no in ["docs/specs-old/a.md", "docs/specs.md", "docs", "src/tree.rs.bak", "src", "other/docs/specs/a.md", "docs/specs/../../src/x.rs", "/docs/specs/a.md", "./docs/specs/a.md"] {
            assert!(!may(&c, no), "{no}");
        }
        assert_eq!(c.may_change(None, "/etc/hosts").unwrap_err(), "Your contract lets you change docs/specs, src/tree.rs only. Say in your answer what should change in /etc/hosts");
        assert!(may(&Contract::whole(), "any/file") && !may(&Contract::whole(), "/etc/hosts") && Contract::whole().may_change(None, "x").is_err());
        assert!(Contract::default().may_change(Some(Path::new("a")), "a").unwrap_err().contains("change no file"));
    }

    #[test]
    fn a_contract_refuses_what_it_says_never() {
        let c = of(&["."], &["Bash(git stash*)", "Edit(docs/adr/**)", "mcp__my-server", "mcp__moe__run_task"]);
        let may = |tool: &str, target: Option<&str>| c.may_call("/p", tool, target);
        assert_eq!(may("Bash", Some("ls && git stash pop")).unwrap_err(), "Your contract says never Bash(git stash*). Say in your answer what you needed it for");
        assert!(may("Bash", Some("git status")).is_ok());
        assert!(may("Write", Some("/p/docs/adr/1.md")).is_err(), "a Write obeys the rules of Edit");
        assert!(may("Edit", Some("/p/docs/a.md")).is_ok());
        assert!(may("mcp__my_server__get-user", None).is_err() && may("mcp__my_servers__get", None).is_ok());
        assert!(may("mcp__moe__run_task", None).is_err() && may("mcp__moe__symbols", None).is_ok());
    }

    #[test]
    fn a_contract_is_inside_of_another_that_gives_all_it_has() {
        let outer = of(&["docs", "src/a.rs"], &["Bash(git push*)"]);
        assert!(of(&["docs/specs", "src/a.rs"], &["Bash(git push*)", "Bash(rm*)"]).inside(&outer).is_ok());
        assert!(of(&[], &["Bash(git push*)"]).inside(&outer).is_ok());
        assert_eq!(of(&["docs", "src"], &["Bash(git push*)"]).inside(&outer).unwrap_err(), "you cannot give src: your own contract lets you change docs, src/a.rs only");
        assert!(of(&["."], &["Bash(git push*)"]).inside(&outer).is_err() && of(&["."], &[]).inside(&Contract::whole()).is_ok());
        assert!(of(&["docs"], &[]).inside(&outer).unwrap_err().contains("never Bash(git push*)"));
    }

    #[test]
    fn two_contracts_share_a_file_when_one_is_in_the_folder_of_the_other() {
        let share = |a: &[&str], b: &[&str]| (of(a, &[]).shares(&of(b, &[])).map(str::to_string), of(b, &[]).shares(&of(a, &[])).map(str::to_string));
        let both = |f: &str| (Some(f.to_string()), Some(f.to_string()));
        assert_eq!(share(&["docs"], &["src", "docs/specs/a.md"]), both("docs/specs/a.md"));
        assert_eq!(share(&["."], &["src"]), both("src"));
        assert_eq!(share(&["docs/specs"], &["docs/specs-old", "docs/adr"]), (None, None));
        assert!(share(&["Docs/a.md"], &["docs"]).0.is_some(), "one file where capitals do not count");
        assert_eq!(share(&[], &["."]), (None, None));
        assert_eq!(of(&["docs", "src/a.rs"], &["Bash(rm*)"]).without(&of(&["docs/specs", "crates"], &[])), of(&["src/a.rs"], &["Bash(rm*)"]));
    }

    #[test]
    fn a_contract_changes_only_in_what_the_call_says() {
        let before = of(&["docs"], &["Bash(rm*)"]);
        assert_eq!(Contract::asked(&json!({"name": "x"}), &before), Ok(None));
        assert_eq!(Contract::asked(&json!({"files": ["src"]}), &before), Ok(Some(of(&["src"], &["Bash(rm*)"]))));
        assert_eq!(Contract::asked(&json!({"never": []}), &before), Ok(Some(of(&["docs"], &[]))));
        assert_eq!(Contract::asked(&json!({"files": []}), &before), Ok(Some(of(&[], &["Bash(rm*)"]))));
        assert!(Contract::asked(&json!({"files": "src"}), &before).unwrap_err().contains("files is a list"));
    }

    #[test]
    fn a_contract_is_told_in_words() {
        assert!(Contract::default().words().contains("change NO file"));
        let said = of(&["docs/specs"], &["Bash(git stash*)"]).words();
        assert!(said.contains("docs/specs only") && said.contains("You never do: Bash(git stash*)."), "{said}");
        assert!(said.contains("a command of $ too (\"Operation not permitted\"") && said.contains("a task of moe.run writes is not held"), "{said}");
    }
}
