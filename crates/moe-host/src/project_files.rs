//! The files of a project as its repository knows them, for the docs and the source of its pages (card MOE-1263). What git ignores is not
//! there: a private folder or a file of secrets is neither listed nor read.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use moe_core::diff::{Kind, between};
use moe_proto::{FileMark, SourceFile};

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
    /// What the system said when it was written.
    Disk(String),
}

impl NoFile {
    fn disk(e: std::io::Error) -> Self {
        Self::Disk(e.to_string())
    }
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

/// Writes one of them, as the person left it. False: it has something else than `opened` now, and nothing was written. The new text is whole
/// on the disk before it takes the place of the old one, so a full disk or a fall leaves the file as it was.
pub fn save(dir: &Path, path: &str, opened: &str, text: &str) -> Result<bool, NoFile> {
    if text.len() as u64 > FILE_MAX {
        return Err(NoFile::TooLarge);
    }
    if read(dir, path)? != opened {
        return Ok(false);
    }
    let file = dir.join(path).canonicalize().map_err(NoFile::disk)?;
    let (folder, name) = file.parent().zip(file.file_name()).ok_or(NoFile::NotListed)?;
    let new = folder.join(format!(".{}.moe-{}", name.to_string_lossy(), std::process::id()));
    let write = || {
        let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(&new)?;
        to.write_all(text.as_bytes())?;
        to.set_permissions(file.metadata()?.permissions())?;
        to.sync_all()?;
        drop(to);
        std::fs::rename(&new, &file)
    };
    write().map(|()| true).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        NoFile::disk(e)
    })
}

/// The folder of one copy of the project, by its name in [`worktrees`], and the commit what is there is compared with: where an agent began,
/// or the last one of the project itself.
pub fn copy_of(dir: &Path, name: Option<&str>) -> Option<(PathBuf, String)> {
    let Some(name) = name else { return Some((dir.to_path_buf(), "HEAD".into())) };
    let said = git(dir, &["worktree", "list", "--porcelain"]).ok()?;
    let mut all = said.lines().filter_map(|l| l.strip_prefix("worktree ")).map(PathBuf::from);
    let copy = all.find(|p| p.file_name().is_some_and(|n| n == name))?;
    let own = git(dir, &["rev-parse", "HEAD"]).unwrap_or_default();
    let base = git(&copy, &["merge-base", "HEAD", own.trim()]).ok().map(|b| b.trim().to_string()).filter(|b| !b.is_empty());
    Some((copy, base.unwrap_or_else(|| "HEAD".into())))
}

/// The files of `dir` that are not as in `base`, in order.
pub fn changed(dir: &Path, base: &str) -> Vec<(String, FileMark)> {
    let said = git(dir, &["-c", "core.quotepath=off", "diff", "--name-status", "--no-renames", "--relative", base]).unwrap_or_default();
    let of = |l: &str| {
        let (is, path) = l.split_once('\t')?;
        let is = match is {
            "A" => FileMark::New,
            "D" => FileMark::Gone,
            _ => FileMark::Changed,
        };
        Some((path.to_string(), is))
    };
    let mut all: Vec<_> = said.lines().filter_map(of).collect();
    let new = git(dir, &["-c", "core.quotepath=off", "ls-files", "--others", "--exclude-standard"]).unwrap_or_default();
    all.extend(new.lines().map(|p| (p.to_string(), FileMark::New)));
    all.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    all.truncate(FILES_MAX);
    all
}

/// The text of one file of `dir` and the lines of it that are not as in `base`.
pub fn source(dir: &Path, base: &str, path: &str) -> Result<SourceFile, NoFile> {
    let text = read(dir, path)?;
    // As it is, with the empty lines at its ends. Nothing: git did not have it.
    let was = crate::changes::git_out(dir, &["show", &format!("{base}:./{path}")]);
    let changed = if was.is_empty() { vec![] } else { marks(&was, &text) };
    let was = Some(was).filter(|w| !changed.is_empty() && w.len() as u64 <= FILE_MAX);
    Ok(SourceFile { text, changed, was })
}

fn marks(was: &str, is: &str) -> Vec<(u32, u32, FileMark)> {
    let (was, is): (Vec<&str>, Vec<&str>) = (was.lines().collect(), is.lines().collect());
    let all = between(&was, &is);
    let line = |n: usize| u32::try_from(n + 1).unwrap_or(u32::MAX);
    let mut marks = vec![];
    for one in all.chunk_by(|a, b| (a.0 == Kind::Ctx) == (b.0 == Kind::Ctx)).filter(|c| c[0].0 != Kind::Ctx) {
        let gone = one.iter().any(|l| l.0 == Kind::Del);
        let mut came = one.iter().filter(|l| l.0 == Kind::Add).map(|l| line(l.2));
        marks.push(match (came.next(), gone) {
            (Some(from), gone) => (from, came.next_back().unwrap_or(from), if gone { FileMark::Changed } else { FileMark::New }),
            // What went from the end is after the last line there is.
            (None, _) => {
                let at = line(one[0].2).min(line(is.len().saturating_sub(1)));
                (at, at, FileMark::Gone)
            }
        });
    }
    marks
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
    fn a_file_is_written_only_when_it_is_what_was_opened() {
        let dir = moe_tmp::TempPath::dir("moe-project-save");
        for args in [&["init", "-q"][..], &["config", "user.email", "a@b.c"], &["config", "user.name", "a"]] {
            git(&dir, args).unwrap();
        }
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let file = dir.join("src/ação.sh");
        std::fs::write(&file, "um\n").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let now = || std::fs::read_to_string(&file).unwrap();
        assert_eq!(save(&dir, "src/ação.sh", "um\n", "dois\n"), Ok(true));
        assert_eq!(now(), "dois\n");
        assert_eq!(save(&dir, "src/ação.sh", "um\n", "tres\n"), Ok(false), "somebody wrote in it since");
        assert_eq!(now(), "dois\n");
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o755, "it still runs");
        assert_eq!(save(&dir, "src/ação.sh", "dois\n", &"a".repeat(FILE_MAX as usize + 1)), Err(NoFile::TooLarge));
        // What is not read is not written either.
        std::fs::write(dir.join(".gitignore"), ".env\n").unwrap();
        std::fs::write(dir.join(".env"), "S=1").unwrap();
        for no in [".env", "../x", "/etc/hosts", "src", "novo.rs", ""] {
            assert_eq!(save(&dir, no, "S=1", "x"), Err(NoFile::NotListed), "{no}");
        }
        // One that cannot be written stays as it was, with nothing left beside it.
        #[cfg(unix)]
        {
            let mode = |m| std::fs::set_permissions(dir.join("src"), std::os::unix::fs::PermissionsExt::from_mode(m)).unwrap();
            mode(0o555);
            let said = save(&dir, "src/ação.sh", "dois\n", "quatro\n");
            mode(0o755);
            assert!(matches!(said, Err(NoFile::Disk(_))), "{said:?}");
        }
        assert_eq!(now(), "dois\n");
        assert_eq!(std::fs::read_dir(dir.join("src")).unwrap().count(), 1);
    }

    #[test]
    fn the_lines_that_changed_have_a_mark() {
        use FileMark::{Changed, Gone, New};
        assert_eq!(marks("a\nb\nc\nd\n", "a\nB\nc\nd\ne\nf\n"), [(2, 2, Changed), (5, 6, New)]);
        assert_eq!(marks("a\nb\nc\n", "a\nc\n"), [(2, 2, Gone)]);
        assert_eq!(marks("a\nb\n", "a\n"), [(1, 1, Gone)], "from the end");
        assert_eq!(marks("a\n", "a\n"), []);
    }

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
        // Of each copy, what is there and what an agent changed since it began (MOE-1505).
        for args in [&["config", "user.email", "a@b.c"][..], &["config", "user.name", "a"], &["add", ".gitignore", "docs"], &["commit", "-qm", "a"]] {
            git(&dir, args).unwrap();
        }
        let far = dir.with_extension("copia-1");
        let _ = std::fs::remove_dir_all(&far);
        git(&dir, &["worktree", "add", "-q", "-b", "outra", far.to_str().unwrap()]).unwrap();
        std::fs::write(far.join("docs/adr/0001-não.md"), "# Não\n\nmais\n").unwrap();
        std::fs::write(far.join("novo.rs"), "fn a() {}\n").unwrap();
        let name = far.file_name().unwrap().to_str().unwrap();
        let (at, base) = copy_of(&dir, Some(name)).unwrap();
        assert_eq!(changed(&at, &base), [("docs/adr/0001-não.md".to_string(), FileMark::Changed), ("novo.rs".into(), FileMark::New)]);
        let new = source(&at, &base, "docs/adr/0001-não.md").unwrap();
        assert_eq!((new.changed, new.was.as_deref()), (vec![(2, 3, FileMark::New)], Some("# Não")));
        assert_eq!(source(&at, &base, "novo.rs").unwrap(), SourceFile { text: "fn a() {}\n".into(), changed: vec![], was: None });
        assert!(copy_of(&dir, Some("nada")).is_none() && source(&at, &base, ".env").is_err());
        let own = copy_of(&dir, None).unwrap();
        assert_eq!((own.0.as_path(), source(&own.0, &own.1, "docs/adr/0001-não.md").unwrap().changed), (dir.as_path(), vec![]));
        let _ = std::fs::remove_dir_all(&far);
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
