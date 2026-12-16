//! Settings → Rules, the files (card #698): where CLAUDE.md / AGENTS.md live and reading and writing them. The page that edits them is
//! `moe_ui::settings::rules`; it reaches these through the shell's `ShellReads::settings_rule_files` / `settings_rule_read` and
//! `ShellActions::settings_rule_save`.

use std::io;
use std::path::{Path, PathBuf};

pub use moe_ui::settings::Saved;

pub struct RuleFile {
    pub path: PathBuf,
    /// "Global" or the project folder name.
    pub scope: Option<String>,
}

/// Global files first (`~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`), then CLAUDE.md, AGENTS.md and `.moe/memory.md` of each project.
pub fn rule_files(home: &Path, projects: &[PathBuf]) -> Vec<RuleFile> {
    let global = [home.join(".claude/CLAUDE.md"), home.join(".codex/AGENTS.md")].map(|path| RuleFile { path, scope: None });
    let per_project = projects.iter().flat_map(|p| {
        let name = p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        ["CLAUDE.md", "AGENTS.md", ".moe/memory.md"].map(|f| RuleFile { path: p.join(f), scope: Some(name.clone()) })
    });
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
        assert_eq!((f[0].scope.clone(), f[2].scope.clone()), (None, Some("app".into())));
    }

    #[test]
    fn draft_keeps_original_opened_content() {
        let d = tmp("draft");
        let read = |p: &Path| read(p);
        let p = d.join("CLAUDE.md");
        save(&p, "v1", None, false).unwrap();
        let draft = Some(("edited".to_string(), Some("v1".to_string())));
        std::fs::write(&p, "outside").unwrap();
        let (text, opened) = moe_ui::settings::rules::open_file(&p, draft, &read).unwrap();
        assert_eq!((text.as_str(), opened.as_deref()), ("edited", Some("v1")));
        assert_eq!(save(&p, &text, opened.as_deref(), false).unwrap(), Saved::Conflict);
        assert_eq!(moe_ui::settings::rules::open_file(&p, None, &read).unwrap(), ("outside".to_string(), Some("outside".to_string())));
        let _ = std::fs::remove_dir_all(&d);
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
