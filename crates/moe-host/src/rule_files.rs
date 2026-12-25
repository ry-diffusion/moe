//! The files with the rules and the memory the agents read (card #698; the Host's since card MOE-1224): where CLAUDE.md, AGENTS.md and
//! `.moe/memory.md` live, and reading and writing them. The current app's Rules page and `SetRuleFile` both end here.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    Done,
    /// The file on disk is no longer what was opened; nothing was written.
    Conflict,
}

pub struct RuleFile {
    pub path: PathBuf,
    /// The project's folder; none for the global files.
    pub project: Option<PathBuf>,
}

/// Global files first (`~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`), then CLAUDE.md, AGENTS.md and `.moe/memory.md` of each project.
pub fn rule_files(home: &Path, projects: &[PathBuf]) -> Vec<RuleFile> {
    let global = [home.join(".claude/CLAUDE.md"), home.join(".codex/AGENTS.md")].map(|path| RuleFile { path, project: None });
    let per_project = projects.iter().flat_map(|p| ["CLAUDE.md", "AGENTS.md", ".moe/memory.md"].map(|f| RuleFile { path: p.join(f), project: Some(p.clone()) }));
    global.into_iter().chain(per_project).collect()
}

/// `None` = the file does not exist.
pub fn read(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes `text` (creating parent dirs). Unless `force`, refuses when the disk content differs from `opened`.
/// shortcut: compares content only (an mtime-only touch is not a conflict); upgrade if editors that rewrite equal content matter.
pub fn save(path: &Path, text: &str, opened: Option<&str>, force: bool) -> io::Result<Saved> {
    if !force && read(path)?.as_deref() != opened {
        return Ok(Saved::Conflict);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)?;
    Ok(Saved::Done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> moe_tmp::TempPath {
        moe_tmp::TempPath::new(&format!("moe-rules-{name}"), "")
    }

    #[test]
    fn lists_global_then_per_project() {
        let f = rule_files(Path::new("/h"), &[PathBuf::from("/w/app"), PathBuf::from("/w/lib")]);
        let paths: Vec<_> = f.iter().map(|f| f.path.as_path()).collect();
        assert_eq!(
            paths,
            [
                Path::new("/h").join(".claude/CLAUDE.md"),
                Path::new("/h").join(".codex/AGENTS.md"),
                Path::new("/w/app").join("CLAUDE.md"),
                Path::new("/w/app").join("AGENTS.md"),
                Path::new("/w/app").join(".moe/memory.md"),
                Path::new("/w/lib").join("CLAUDE.md"),
                Path::new("/w/lib").join("AGENTS.md"),
                Path::new("/w/lib").join(".moe/memory.md"),
            ]
        );
        assert_eq!((f[0].project.clone(), f[2].project.clone()), (None, Some("/w/app".into())));
    }

    #[test]
    fn save_creates_parents_and_detects_conflict() {
        let d = tmp("save");
        let p = d.join("a/b/CLAUDE.md");
        assert_eq!(read(&p).unwrap(), None);
        assert_eq!(save(&p, "one", None, false).unwrap(), Saved::Done);
        assert_eq!(read(&p).unwrap().as_deref(), Some("one"));
        // changed on disk since opened (opened as "one")
        std::fs::write(&p, "other").unwrap();
        assert_eq!(save(&p, "two", Some("one"), false).unwrap(), Saved::Conflict);
        assert_eq!(read(&p).unwrap().as_deref(), Some("other"));
        assert_eq!(save(&p, "two", Some("one"), true).unwrap(), Saved::Done);
        assert_eq!(read(&p).unwrap().as_deref(), Some("two"));
        // opened as missing but created meanwhile
        let q = d.join("new.md");
        std::fs::write(&q, "x").unwrap();
        assert_eq!(save(&q, "y", None, false).unwrap(), Saved::Conflict);
        let _ = std::fs::remove_dir_all(&d);
    }
}
