//! Projects: the folder list, display names and icons, discovered worktrees and git facts. The
//! decisions are sync `impl Host` methods; the shell spawns the background reads and shows the result
//! (card #453, ADR 0053).

use std::path::{Path, PathBuf};

use crate::host::Host;

/// A git worktree of a project: its folder and branch.
#[derive(Clone, Debug, PartialEq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
}

/// A project's icon as a local file (blocking).
pub fn resolve_icon(project: &std::path::Path) -> Option<PathBuf> {
    // The tests' `Moe` starts in the home directory (its saved cwd) and the icon walk of a home with a slow folder
    // stalled every gpui test for minutes, so the gates timed out (card #349). No test looks at icons.
    // `cfg(test)` does not cross crates: the shell's tests turn on `test-support` (ADR 0050 store guard).
    if cfg!(any(test, feature = "test-support")) {
        return None;
    }
    match moe_core::discover_icon(project)? {
        moe_core::ProjectIcon::File(f) => Some(f),
        moe_core::ProjectIcon::Remote(url) => {
            let dir = moe_db::cache_dir().join("icons");
            let name = format!(
                "{:016x}.png",
                url.bytes()
                    .fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)))
            );
            let file = dir.join(name);
            if file.is_file() {
                return Some(file);
            }
            std::fs::create_dir_all(&dir).ok()?;
            #[cfg(unix)]
            let curl = "curl";
            #[cfg(windows)]
            let curl = "curl.exe";
            let mut cmd = std::process::Command::new(curl);
            cmd.args(["-fsSL", "--max-time", "10", "-o"])
                .arg(&file)
                .arg(&url);
            crate::platform::configure_background_command(&mut cmd);
            let ok = cmd.status().is_ok_and(|s| s.success());
            if !ok {
                tracing::debug!(%url, "project avatar not downloaded");
                let _ = std::fs::remove_file(&file);
            }
            ok.then_some(file)
        }
    }
}

/// Local branches of a repo, current first.
pub fn local_branches(dir: &std::path::Path) -> Vec<(String, bool)> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "branch",
            "--format=%(HEAD)%(refname:short)",
            "--sort=-committerdate",
        ])
        .output();
    let Ok(o) = out else { return vec![] };
    let mut v: Vec<(String, bool)> = String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| {
            (
                l.trim_start_matches(['*', ' ']).to_string(),
                l.starts_with('*'),
            )
        })
        .filter(|(b, _)| !b.is_empty())
        .collect();
    v.sort_by_key(|(_, cur)| !cur);
    v
}

pub fn git_changes(dir: &std::path::Path) -> Option<(u64, u64, usize)> {
    let run = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let numstat = run(&["diff", "--numstat", "HEAD"]).or_else(|| run(&["diff", "--numstat"]))?;
    let (mut add, mut del, mut files) = (0, 0, 0);
    for l in numstat.lines() {
        let mut it = l.split('\t');
        add += it.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        del += it.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        files += 1;
    }
    // New files: count their lines, capped so a huge untracked tree stays cheap.
    for f in run(&["ls-files", "--others", "--exclude-standard"])
        .unwrap_or_default()
        .lines()
        .take(2000)
    {
        files += 1;
        if let Ok(meta) = std::fs::metadata(dir.join(f))
            && meta.len() < 2_000_000
            && let Ok(text) = std::fs::read_to_string(dir.join(f))
        {
            add += text.lines().count() as u64;
        }
    }
    Some((add, del, files))
}

/// `git worktree list --porcelain`, minus the main checkout.
pub fn list_worktrees(project: &std::path::Path) -> Vec<Worktree> {
    let Ok(out) = std::process::Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(project)
        .output()
    else {
        return vec![];
    };
    if !out.status.success() {
        return vec![];
    }
    parse_worktrees(&String::from_utf8_lossy(&out.stdout), project)
}

pub fn parse_worktrees(text: &str, project: &std::path::Path) -> Vec<Worktree> {
    let mut v = vec![];
    for block in text.split("\n\n") {
        let path = block
            .lines()
            .find_map(|l| l.strip_prefix("worktree "))
            .map(PathBuf::from);
        let branch = block
            .lines()
            .find_map(|l| l.strip_prefix("branch refs/heads/"))
            .map(str::to_string)
            .or_else(|| {
                block
                    .lines()
                    .any(|l| l == "detached")
                    .then(|| "detached".into())
            });
        if let (Some(path), Some(branch)) = (path, branch)
            && path != project
            // Same folder through a symlink (/tmp vs /private/tmp) is still the main checkout.
            && !matches!((std::fs::canonicalize(&path), std::fs::canonicalize(project)), (Ok(a), Ok(b)) if a == b)
        {
            v.push(Worktree { path, branch });
        }
    }
    v
}

/// What "New project" does with a picked folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewProjectAction {
    AddAndStartOrchestrator,
    StartOrchestrator,
    Refuse,
}

/// Same folder through a trailing slash, `..` or a symlink (falls back to path equality).
pub fn same_folder(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Pure decision: workers' worktrees are refused, known projects just open their
/// orchestrator, new folders (git or not) are added first.
pub fn new_project_action(
    picked: &std::path::Path,
    projects: &[PathBuf],
    is_worker_worktree: bool,
) -> NewProjectAction {
    if is_worker_worktree {
        NewProjectAction::Refuse
    } else if projects.iter().any(|p| same_folder(p, picked)) {
        NewProjectAction::StartOrchestrator
    } else {
        NewProjectAction::AddAndStartOrchestrator
    }
}

impl Host {
    /// Adds a project folder: false when it is known, or a worker's worktree. The shell saves and discovers.
    pub fn add_project(&mut self, p: PathBuf) -> bool {
        if self.projects.iter().any(|k| same_folder(k, &p))
            || crate::orchestra::is_worker_worktree(&p)
        {
            return false;
        }
        tracing::info!(project = %p.display(), "project added");
        self.projects.push(p);
        true
    }

    /// Takes the project out of the list (its folder and sessions stay on disk).
    pub fn remove_project(&mut self, project: &Path) {
        self.projects.retain(|p| p != project);
        tracing::info!(project = %project.display(), "project removed from the sidebar");
    }

    /// What "New project" does with a picked folder: a known project keeps its stored form.
    pub fn plan_new_project(&self, picked: PathBuf) -> (PathBuf, NewProjectAction) {
        let p = self
            .projects
            .iter()
            .find(|k| same_folder(k, &picked))
            .cloned()
            .unwrap_or(picked);
        let action =
            new_project_action(&p, &self.projects, crate::orchestra::is_worker_worktree(&p));
        tracing::info!(folder = %p.display(), ?action, "new project picked");
        (p, action)
    }

    /// Reserves the icon lookup of a project: false when it was already asked for.
    pub fn icon_begin(&mut self, project: &Path) -> bool {
        if self.project_icons.contains_key(project) {
            return false;
        }
        self.project_icons.insert(project.to_path_buf(), None);
        true
    }

    pub fn icon_found(&mut self, project: PathBuf, found: Option<PathBuf>) {
        tracing::debug!(project = %project.display(), icon = ?found, "project icon");
        self.project_icons.insert(project, found);
    }

    pub fn worktrees_found(&mut self, project: PathBuf, found: Vec<Worktree>) {
        tracing::debug!(project = %project.display(), count = found.len(), "worktrees discovered");
        self.worktrees.insert(project, found);
    }

    /// Whether `cwd` is one of the discovered worktrees of a project.
    pub fn in_worktree(&self, cwd: &Path) -> bool {
        self.worktrees.values().flatten().any(|w| w.path == cwd)
    }

    /// The project's name in the sidebar: the user's, else its folder's.
    pub fn project_name(&self, project: &Path) -> String {
        self.project_names
            .get(&project.display().to_string())
            .cloned()
            .unwrap_or_else(|| {
                project.file_name().map_or_else(
                    || project.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                )
            })
    }

    /// The project's icon: the user's pick, else the discovered one.
    pub fn project_icon_file(&self, project: &Path) -> Option<PathBuf> {
        self.custom_icons
            .get(&project.display().to_string())
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(|| self.project_icons.get(project).cloned().flatten())
    }

    /// Editar projeto: a name equal to the folder's (or empty) clears the user's name.
    pub fn rename_project(&mut self, project: &Path, name: &str) {
        let key = project.display().to_string();
        let folder = project
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned());
        if name.is_empty() || name == folder {
            self.project_names.remove(&key);
        } else {
            self.project_names.insert(key, name.to_string());
        }
        tracing::info!(project = %project.display(), name, "project renamed");
    }

    pub fn set_project_icon(&mut self, project: &Path, icon: Option<PathBuf>) {
        let key = project.display().to_string();
        match icon {
            Some(f) => self.custom_icons.insert(key, f.display().to_string()),
            None => self.custom_icons.remove(&key),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_project_action_maps_the_pick() {
        use std::path::Path;
        let known = vec![PathBuf::from("/a")];
        assert_eq!(
            new_project_action(Path::new("/b"), &known, false),
            NewProjectAction::AddAndStartOrchestrator
        );
        assert_eq!(
            new_project_action(Path::new("/a"), &known, false),
            NewProjectAction::StartOrchestrator
        );
        assert_eq!(
            new_project_action(Path::new("/w"), &known, true),
            NewProjectAction::Refuse
        );
        // A worker worktree is refused even when it is somehow already listed.
        assert_eq!(
            new_project_action(Path::new("/a"), &known, true),
            NewProjectAction::Refuse
        );
        // Another spelling of a known folder (trailing slash, `..`) is the same project.
        assert_eq!(
            new_project_action(Path::new("/a/"), &known, false),
            NewProjectAction::StartOrchestrator
        );
        // Not being a git repo does not matter here: it is still added.
        assert_eq!(
            new_project_action(Path::new("/not-git"), &[], false),
            NewProjectAction::AddAndStartOrchestrator
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_spelling_is_the_same_folder() {
        let d = std::env::temp_dir().join(format!("moe-321-{}", std::process::id()));
        let real = d.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = d.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(
            new_project_action(&link, &[real], false),
            NewProjectAction::StartOrchestrator
        );
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn worktrees_skip_the_main_checkout() {
        let text = "worktree /r\nHEAD a\nbranch refs/heads/main\n\nworktree /r-wt\nHEAD b\nbranch refs/heads/fix/x\n\nworktree /r-d\nHEAD c\ndetached\n";
        let w = parse_worktrees(text, std::path::Path::new("/r"));
        assert_eq!(
            w,
            vec![
                Worktree {
                    path: "/r-wt".into(),
                    branch: "fix/x".into()
                },
                Worktree {
                    path: "/r-d".into(),
                    branch: "detached".into()
                }
            ]
        );
    }

    #[test]
    fn add_and_remove_a_project() {
        let mut h = Host::new();
        assert!(h.add_project("/p/a".into()));
        assert!(!h.add_project("/p/a".into()), "known");
        assert!(
            !h.add_project(crate::settings::data_dir().join("worktrees/x")),
            "a worker's worktree"
        );
        assert_eq!(h.projects, vec![PathBuf::from("/p/a")]);
        h.remove_project(Path::new("/p/a"));
        assert_eq!(h.projects, Vec::<PathBuf>::new());
    }

    #[test]
    fn names_and_icons_fall_back_to_the_folder() {
        let mut h = Host::new();
        let p = Path::new("/p/moe");
        assert_eq!(h.project_name(p), "moe");
        h.rename_project(p, "Mo");
        assert_eq!(h.project_name(p), "Mo");
        h.rename_project(p, "moe");
        assert_eq!(
            h.project_name(p),
            "moe",
            "the folder's own name clears the user's"
        );
        assert!(h.icon_begin(p) && !h.icon_begin(p));
        h.icon_found(p.into(), Some("/nonexistent.png".into()));
        assert_eq!(
            h.project_icon_file(p),
            Some(PathBuf::from("/nonexistent.png"))
        );
    }
}
