//! The files of a project as its repository knows them, for the docs and the source of its pages (card MOE-1263). What git ignores is not
//! there: a private folder or a file of secrets is neither listed nor read.

use std::path::Path;

use crate::orchestra::worktree::git;

/// The most files that are listed, and the largest one that is read.
const FILES_MAX: usize = 20_000;
const FILE_MAX: u64 = 1 << 20;

/// The most declarations that are listed, and the longest line of one that is sent.
const SYMBOLS_MAX: usize = 100;
const LINE_MAX: usize = 200;
/// What comes before a name where it is declared, in the languages the projects are written in.
const DECLARES: &str = "^[[:space:]]*((pub(\\([a-z]+\\))?|export|default|async|static|private|public|abstract|unsafe)[[:space:]]+)*(fn|struct|enum|trait|type|const|static|mod|macro_rules!|class|interface|function|def|defp|defmodule|defmacro|func)[[:space:]]+[A-Za-z0-9_.]*";

#[derive(Debug, PartialEq, Eq)]
pub enum NoFile {
    /// It is not one of the project's, or left it.
    NotListed,
    TooLarge,
    /// It is not text.
    NotText,
}

/// Their paths inside the project, in order, and whether there are more.
pub fn list(dir: &Path) -> (Vec<String>, bool) {
    let said = git(dir, &["-c", "core.quotepath=off", "ls-files", "--cached", "--others", "--exclude-standard"]).unwrap_or_default();
    let mut all: Vec<String> = said.lines().map(str::to_string).collect();
    all.sort_unstable();
    // A file with a conflict is there once for each side.
    all.dedup();
    let more = all.len() > FILES_MAX;
    all.truncate(FILES_MAX);
    (all, more)
}

/// The text of one of them. `path` comes from a client: only what git lists by that very name is read, and never through a link out.
pub fn read(dir: &Path, path: &str) -> Result<String, NoFile> {
    // `:(literal)`: no pattern of git's, and nothing that starts with a dash is an option.
    let literal = format!(":(top,literal){path}");
    let said = git(dir, &["-c", "core.quotepath=off", "ls-files", "--full-name", "--cached", "--others", "--exclude-standard", "--", &literal]);
    if !said.is_ok_and(|s| s.lines().any(|l| l == path)) {
        return Err(NoFile::NotListed);
    }
    let (root, file) = (dir.canonicalize(), dir.join(path).canonicalize());
    let (Ok(root), Ok(file)) = (root, file) else { return Err(NoFile::NotListed) };
    if !file.starts_with(&root) || !file.is_file() {
        return Err(NoFile::NotListed);
    }
    if file.metadata().map_or(u64::MAX, |m| m.len()) > FILE_MAX {
        return Err(NoFile::TooLarge);
    }
    std::fs::read_to_string(file).map_err(|_| NoFile::NotText)
}

/// The copies of the project git keeps, the one worked on last first. The project itself is one of them.
pub fn worktrees(dir: &Path) -> moe_proto::Worktrees {
    let said = git(dir, &["worktree", "list", "--porcelain"]).unwrap_or_default();
    // One paragraph each, and the first is the project.
    let all = said.split("\n\n").enumerate().filter_map(|(n, one)| {
        let of = |key: &str| one.lines().find_map(|l| l.strip_prefix(key));
        let head = of("HEAD ")?.to_string();
        let name = Path::new(of("worktree ")?).file_name()?.to_string_lossy().into_owned();
        let branch = of("branch refs/heads/").map(str::to_string);
        Some((head, moe_proto::Worktree { name, branch, said: String::new(), at: 0, main: n == 0 }))
    });
    let mut all: Vec<_> = all.collect();
    let mut ask = vec!["log", "--no-walk=unsorted", "--format=%H%x09%ct%x09%s"];
    ask.extend(all.iter().map(|(head, _)| head.as_str()));
    let told = if all.is_empty() { String::new() } else { git(dir, &ask).unwrap_or_default() };
    let told: std::collections::HashMap<&str, (i64, &str)> = told
        .lines()
        .filter_map(|l| {
            let mut parts = l.splitn(3, '\t');
            Some((parts.next()?, (parts.next()?.parse().ok()?, parts.next()?)))
        })
        .collect();
    for (head, tree) in &mut all {
        if let Some((at, said)) = told.get(head.as_str()) {
            (tree.at, tree.said) = (*at, (*said).to_string());
        }
    }
    let mut worktrees: Vec<_> = all.into_iter().map(|(_, tree)| tree).collect();
    worktrees.sort_by_key(|t| std::cmp::Reverse(t.at));
    moe_proto::Worktrees { worktrees }
}

/// Where something with these letters in its name is declared. `query` comes from a client: only the letters of a name are looked for.
pub fn symbols(dir: &Path, query: &str) -> moe_proto::Symbols {
    let letters: String = query.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(80).collect();
    if letters.is_empty() {
        return moe_proto::Symbols::default();
    }
    let pattern = format!("{DECLARES}{letters}");
    // It ends with an error when nothing is found.
    let said = git(dir, &["-c", "core.quotepath=off", "grep", "--untracked", "--full-name", "-z", "-n", "-I", "-i", "-E", "-e", &pattern]).unwrap_or_default();
    let at = |l: &str| {
        let mut parts = l.splitn(3, '\0');
        let (path, line, text) = (parts.next()?, parts.next()?, parts.next()?);
        Some(moe_proto::SymbolAt { path: path.into(), line: line.parse().ok()?, text: text.trim().chars().take(LINE_MAX).collect() })
    };
    let mut symbols: Vec<_> = said.lines().filter_map(at).take(SYMBOLS_MAX + 1).collect();
    let more = symbols.len() > SYMBOLS_MAX;
    symbols.truncate(SYMBOLS_MAX);
    moe_proto::Symbols { symbols, more }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_git_lists_is_listed_and_read() {
        let dir = std::env::temp_dir().join(format!("moe-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs/adr")).unwrap();
        std::fs::create_dir_all(dir.join("privado")).unwrap();
        git(&dir, &["init", "-q"]).unwrap();
        for (path, text) in [(".gitignore", "privado/\n.env\n"), ("docs/adr/0001-não.md", "# Não"), (".env", "SEGREDO=1"), ("privado/a.md", "x"), ("foto.bin", "")] {
            std::fs::write(dir.join(path), text).unwrap();
        }
        std::fs::write(dir.join("foto.bin"), [0xff, 0xfe, 0x00]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", dir.join("fora")).unwrap();
        let (all, more) = list(&dir);
        assert!(!more && all.contains(&"docs/adr/0001-não.md".to_string()), "{all:?}");
        assert!(!all.iter().any(|f| f.starts_with("privado") || f == ".env"), "{all:?}");
        assert_eq!(read(&dir, "docs/adr/0001-não.md").as_deref(), Ok("# Não"));
        for no in [".env", "privado/a.md", "../etc/hosts", "/etc/hosts", "fora", "docs", "docs/*", "--help", ""] {
            assert_eq!(read(&dir, no), Err(NoFile::NotListed), "{no}");
        }
        assert_eq!(read(&dir, "foto.bin"), Err(NoFile::NotText));
        std::fs::write(dir.join("a.rs"), "// price here\npub(crate) async fn get_price() {}\n").unwrap();
        std::fs::write(dir.join("privado/b.rs"), "fn price() {}\n").unwrap();
        let found = symbols(&dir, "Price");
        let at = moe_proto::SymbolAt { path: "a.rs".into(), line: 2, text: "pub(crate) async fn get_price() {}".into() };
        assert_eq!((found.symbols, found.more), (vec![at], false), "a word in a comment is no declaration, and what is ignored is not there");
        let offered = crate::files::mentions(&dir, &[], "get_pr", "").into_iter().map(|c| c.name);
        assert_eq!(offered.collect::<Vec<_>>(), ["a.rs:2"], "a function is cited by where it is");
        for args in [&["config", "user.email", "a@b.c"][..], &["config", "user.name", "a"], &["add", "a.rs"], &["commit", "-qm", "Preço"], &["worktree", "add", "-q", "-b", "cards/7", "copia"]] {
            git(&dir, args).unwrap();
        }
        let trees = worktrees(&dir).worktrees;
        let there: Vec<_> = trees.iter().map(|t| (t.branch.as_deref() == Some("cards/7"), t.main, t.said.as_str())).collect();
        assert!(there.contains(&(true, false, "Preço")) && there.contains(&(false, true, "Preço")), "{trees:?}");
        assert!(symbols(&dir, ".*").symbols.is_empty() && symbols(&dir, "").symbols.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
