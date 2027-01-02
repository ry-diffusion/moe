//! Which repository each project is of (MOE-1609): what tells that a project of one computer is the one of another. Read from the files of git,
//! with no process: the list of projects is asked for often, and there are tens of them.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use crate::host::Host;

/// What was read of the config of each project, and when that file had changed.
type Known = HashMap<PathBuf, (SystemTime, Option<String>)>;

static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

/// The config of the repository `project` is the top of. In a worktree it is the one of the main copy.
fn config_of(project: &Path) -> Option<PathBuf> {
    let git = project.join(".git");
    if git.is_dir() {
        return Some(git.join("config"));
    }
    let at = std::fs::read_to_string(&git).ok()?;
    let own = project.join(at.strip_prefix("gitdir:")?.trim());
    let common = std::fs::read_to_string(own.join("commondir")).ok();
    Some(common.map_or(own.clone(), |c| own.join(c.trim())).join("config"))
}

/// The address of `origin` in the words of a config of git.
/// shortcut: `insteadOf` and included files are not followed; ask git itself if somebody's projects are missed for it.
fn origin(config: &str) -> Option<String> {
    let mut here = false;
    config.lines().map(str::trim).find_map(|line| {
        if line.starts_with('[') {
            here = line == r#"[remote "origin"]"#;
            return None;
        }
        let (key, value) = line.split_once('=').filter(|_| here)?;
        key.trim().eq_ignore_ascii_case("url").then(|| value.trim().trim_matches('"').to_string())
    })
}

pub(crate) fn repository_of(project: &Path) -> Option<String> {
    let config = config_of(project)?;
    let changed = std::fs::metadata(&config).and_then(|m| m.modified()).ok()?;
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, is)) = known.get(project).filter(|k| k.0 == changed) {
        return is.clone();
    }
    let text = std::fs::read_to_string(&config).ok()?;
    let is = origin(&text).and_then(|url| moe_core::changes::repository(&url));
    known.insert(project.to_path_buf(), (changed, is.clone()));
    is
}

/// The choice of a project, in the settings: when it was made.
const CHOSEN: &str = "run_here";

fn chosen(project: &Path) -> Option<i64> {
    crate::orchestra::project_pick(project, CHOSEN)?.parse().ok()
}

/// An older choice that comes late changes nothing.
pub(crate) fn choose(project: &Path, at: i64) {
    if chosen(project).is_none_or(|was| was < at) {
        crate::orchestra::set_project_pick(project, CHOSEN, Some(&at.to_string()));
    }
}

impl Host {
    /// The projects whose new conversations the person chose to start here, and when.
    pub(crate) fn chosen(&self) -> BTreeMap<String, i64> {
        self.projects.iter().filter_map(|p| Some((p.display().to_string(), chosen(p)?))).collect()
    }

    /// By project, as it is listed.
    pub(crate) fn repositories(&self) -> BTreeMap<String, String> {
        self.projects.iter().filter_map(|p| Some((p.display().to_string(), repository_of(p)?))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repository_is_read_from_the_files_of_git_and_again_when_they_change() {
        let dir = moe_tmp::TempPath::dir("moe-1609");
        let (main, copy, plain) = (dir.join("loja"), dir.join("copia"), dir.join("pasta"));
        for d in [main.join(".git/worktrees/copia"), copy.clone(), plain.clone()] {
            std::fs::create_dir_all(d).unwrap();
        }
        let config = |url: &str| format!("[core]\n\tbare = false\n[remote \"fork\"]\n\turl = git@github.com:bia/loja.git\n[remote \"origin\"]\n\turl = {url}\n\tfetch = +refs/heads/*\n");
        std::fs::write(main.join(".git/config"), config("https://ana:s3cret@github.com/ana/loja.git")).unwrap();
        std::fs::write(copy.join(".git"), format!("gitdir: {}\n", main.join(".git/worktrees/copia").display())).unwrap();
        std::fs::write(main.join(".git/worktrees/copia/commondir"), "../..\n").unwrap();
        assert_eq!(repository_of(&main).as_deref(), Some("github.com/ana/loja"));
        assert_eq!(repository_of(&copy), repository_of(&main), "a worktree is of the same one");
        assert_eq!(repository_of(&plain), None);

        std::fs::write(main.join(".git/config"), config("git@github.com:ana/outra.git")).unwrap();
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options().write(true).open(main.join(".git/config")).unwrap().set_modified(later).unwrap();
        assert_eq!(repository_of(&main).as_deref(), Some("github.com/ana/outra"));
        assert_eq!(origin("[remote \"up\"]\nurl = x\n"), None);
    }
}
