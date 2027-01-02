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


/// Larger than any icon that is worth drawing in a row.
const LOGO_MAX: u64 = 512 * 1024;

/// A logo that was read, and when its file had last changed.
pub struct Logo {
    changed: std::time::SystemTime,
    sha: String,
    bytes: std::sync::Arc<[u8]>,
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
            let name = format!("{:016x}.png", url.bytes().fold(0u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b))));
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
            cmd.args(["-fsSL", "--max-time", "10", "-o"]).arg(&file).arg(&url);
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
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(["branch", "--format=%(HEAD)%(refname:short)", "--sort=-committerdate"]).output();
    let Ok(o) = out else { return vec![] };
    let mut v: Vec<(String, bool)> = String::from_utf8_lossy(&o.stdout).lines().map(|l| (l.trim_start_matches(['*', ' ']).to_string(), l.starts_with('*'))).filter(|(b, _)| !b.is_empty()).collect();
    v.sort_by_key(|(_, cur)| !cur);
    v
}

/// Why [`switch_branch`] did not switch.
#[derive(Debug, thiserror::Error)]
pub enum SwitchError {
    #[error("no such local branch")]
    NoSuchBranch,
    /// Git's own words.
    #[error("{0}")]
    Refused(String),
    #[error("git could not run: {0}")]
    NotRunnable(std::io::Error),
}

/// Checks out `branch` in the project's main checkout; git refuses when local changes would be lost. Slow on a big checkout (hooks, LFS):
/// never on the UI or the actor's thread.
pub fn switch_branch(project: &Path, branch: &str) -> Result<(), SwitchError> {
    let out = std::process::Command::new("git").arg("-C").arg(project).args(["switch", branch]).output().map_err(SwitchError::NotRunnable)?;
    if out.status.success() {
        tracing::info!(project = %project.display(), %branch, "branch switched");
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    tracing::warn!(project = %project.display(), %branch, %err, "branch switch refused");
    Err(SwitchError::Refused(err))
}

pub fn git_changes(dir: &std::path::Path) -> Option<(u64, u64, usize)> {
    let run = |args: &[&str]| std::process::Command::new("git").args(args).current_dir(dir).env("GIT_OPTIONAL_LOCKS", "0").output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let numstat = run(&["diff", "--numstat", "HEAD"]).or_else(|| run(&["diff", "--numstat"]))?;
    let (mut add, mut del, mut files) = (0, 0, 0);
    for l in numstat.lines() {
        let mut it = l.split('\t');
        add += it.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        del += it.next().and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        files += 1;
    }
    // New files: count their lines, capped so a huge untracked tree stays cheap.
    for f in run(&["ls-files", "--others", "--exclude-standard"]).unwrap_or_default().lines().take(2000) {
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
/// Of which of these projects `cwd` is the working copy a conversation got when it came from another computer (`moving/arrive.rs`).
pub fn project_of_copy<'a>(projects: &'a [PathBuf], cwd: &Path) -> Option<&'a PathBuf> {
    let name = |p: &Path| p.file_name().and_then(|n| n.to_str()).map(str::to_string);
    let copy = cwd.ancestors().find(|p| name(p).is_some_and(|n| n.starts_with("move-")) && p.ancestors().nth(2).and_then(name).as_deref() == Some("worktrees"))?;
    let of = name(copy.parent()?)?;
    projects.iter().find(|p| crate::orchestra::project_slug(p) == of)
}

pub fn list_worktrees(project: &std::path::Path) -> Vec<Worktree> {
    let Ok(out) = std::process::Command::new("git").args(["worktree", "list", "--porcelain"]).current_dir(project).output() else { return vec![] };
    if !out.status.success() {
        return vec![];
    }
    parse_worktrees(&String::from_utf8_lossy(&out.stdout), project)
}

pub fn parse_worktrees(text: &str, project: &std::path::Path) -> Vec<Worktree> {
    let mut v = vec![];
    for block in text.split("\n\n") {
        let path = block.lines().find_map(|l| l.strip_prefix("worktree ")).map(PathBuf::from);
        let branch = block.lines().find_map(|l| l.strip_prefix("branch refs/heads/")).map(str::to_string).or_else(|| block.lines().any(|l| l == "detached").then(|| "detached".into()));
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
    a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Pure decision: workers' worktrees are refused, known projects just open their
/// orchestrator, new folders (git or not) are added first.
pub fn new_project_action(picked: &std::path::Path, projects: &[PathBuf], is_worker_worktree: bool) -> NewProjectAction {
    if is_worker_worktree {
        NewProjectAction::Refuse
    } else if projects.iter().any(|p| same_folder(p, picked)) {
        NewProjectAction::StartOrchestrator
    } else {
        NewProjectAction::AddAndStartOrchestrator
    }
}

fn group_unplaced(layout: &mut moe_core::sidebar_layout::SidebarLayout, path: &Path) {
    use moe_core::sidebar_layout::Slot;
    let Some(parent) = path.parent().and_then(Path::file_name).and_then(|n| n.to_str()).map(str::trim) else {
        return;
    };
    let Some(first) = parent.chars().next() else { return };
    let key = path.to_string_lossy();
    if layout.slot_of(&key) != Slot::Ungrouped || layout.ungrouped.iter().any(|p| p == key.as_ref()) {
        return;
    }
    let name = if parent.eq_ignore_ascii_case("personal") {
        "Pessoal".to_owned()
    } else {
        format!("{}{}", first.to_uppercase(), &parent[first.len_utf8()..])
    };
    let folded = name.to_lowercase();
    let existing = layout.groups.iter().position(|g| g.name.to_lowercase() == folded || g.name.eq_ignore_ascii_case(parent));
    if let Some(index) = existing.or_else(|| layout.create_group(&name)) {
        layout.groups[index].projects.push(key.into_owned());
    }
}

impl Host {
    /// ADR 0123: seed ordinary editable groups. Explicitly loose projects stay loose.
    pub fn set_group_column(&mut self, enabled: bool) {
        self.group_new_projects = enabled;
        if enabled {
            let chats = crate::settings::data_dir().join("chats");
            for project in &self.projects {
                if !project.starts_with(&chats) {
                    group_unplaced(&mut self.sidebar_layout, project);
                }
            }
        }
    }

    /// Adds a project folder: false when it is known, or a worker's worktree. The shell saves and discovers.
    pub fn add_project(&mut self, p: PathBuf) -> bool {
        if self.projects.iter().any(|k| same_folder(k, &p)) || crate::orchestra::is_worker_worktree(&p) {
            return false;
        }
        tracing::info!(project = %p.display(), "project added");
        if self.group_new_projects && !p.starts_with(crate::settings::data_dir().join("chats")) {
            group_unplaced(&mut self.sidebar_layout, &p);
        }
        self.projects.push(p);
        true
    }

    /// The letters of each listed project's card codes; one that has no code yet gets its suggestion now.
    pub fn project_codes(&self) -> std::collections::BTreeMap<String, String> {
        let known = crate::store::read("project codes", moe_db::Db::project_codes).unwrap_or_default();
        self.projects
            .iter()
            .filter_map(|p| {
                let key = crate::orchestra::project_key(p);
                let code = known.get(&key).cloned().or_else(|| crate::store::with("project code", |db| db.ensure_project_code(&key)))?;
                Some((p.display().to_string(), code))
            })
            .collect()
    }

    /// Takes the project out of the list (its folder and sessions stay on disk).
    pub fn remove_project(&mut self, project: &Path) {
        self.projects.retain(|p| p != project);
        self.sidebar_layout.forget(&project.display().to_string());
        tracing::info!(project = %project.display(), "project removed from the sidebar");
    }

    /// What "New project" does with a picked folder: a known project keeps its stored form.
    pub fn plan_new_project(&self, picked: PathBuf) -> (PathBuf, NewProjectAction) {
        let p = self.projects.iter().find(|k| same_folder(k, &picked)).cloned().unwrap_or(picked);
        let action = new_project_action(&p, &self.projects, crate::orchestra::is_worker_worktree(&p));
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
        self.project_names.get(&project.display().to_string()).cloned().unwrap_or_else(|| project.file_name().map_or_else(|| project.display().to_string(), |n| n.to_string_lossy().into_owned()))
    }

    /// The project's icon: the user's pick, else the discovered one.
    pub fn project_icon_file(&self, project: &Path) -> Option<PathBuf> {
        self.custom_icons.get(&project.display().to_string()).map(PathBuf::from).filter(|p| p.is_file()).or_else(|| self.project_icons.get(project).cloned().flatten())
    }

    /// For a Host with no shell to do it (the daemon): takes in the icons that were found and looks, on a thread of its own, for the
    /// ones nobody asked for yet. A client that lists the projects after that is told of them.
    pub fn discover_icons(&mut self) {
        self.discover_icons_with(resolve_icon);
    }

    fn discover_icons_with(&mut self, find: fn(&Path) -> Option<PathBuf>) {
        let found = std::mem::take(&mut *self.icons_found.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for (project, icon) in found {
            self.icon_found(project, icon);
        }
        let mut wanted = Vec::new();
        for i in 0..self.projects.len() {
            if !self.project_icons.contains_key(&self.projects[i]) {
                let project = self.projects[i].clone();
                self.icon_begin(&project);
                wanted.push(project);
            }
        }
        if wanted.is_empty() {
            return;
        }
        let sink = self.icons_found.clone();
        let spawned = std::thread::Builder::new().name("project-icons".into()).spawn(move || {
            for project in wanted {
                let icon = find(&project);
                sink.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((project, icon));
            }
        });
        if let Err(error) = spawned {
            tracing::warn!(%error, "project icons not looked for");
        }
    }

    /// The logo of each project that has one, by the SHA-256 that `GetBlob` answers for. A file is read again only when it changed.
    pub fn project_logos(&self) -> std::collections::BTreeMap<String, String> {
        use sha2::{Digest as _, Sha256};
        let mut read = self.logos.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut out = std::collections::BTreeMap::new();
        for project in &self.projects {
            let Some(file) = self.project_icon_file(project) else { continue };
            let changed = std::fs::metadata(&file).ok().filter(|m| m.len() <= LOGO_MAX).and_then(|m| m.modified().ok());
            let Some(changed) = changed else { continue };
            if read.get(&file).is_none_or(|l| l.changed != changed) {
                let Ok(bytes) = std::fs::read(&file) else { continue };
                // A client names the icon: without this, it could name any file and ask for its bytes (ADR 0102).
                if !moe_core::icon::is_image_bytes(&bytes) {
                    tracing::warn!(file = %file.display(), "a project icon that is no picture is not sent");
                    read.remove(&file);
                    continue;
                }
                let sha = Sha256::digest(&bytes).iter().fold(String::new(), |s, b| s + &format!("{b:02x}"));
                read.insert(file.clone(), Logo { changed, sha, bytes: bytes.into() });
            }
            out.extend(read.get(&file).map(|l| (project.display().to_string(), l.sha.clone())));
        }
        out
    }

    /// The bytes of a logo that [`Host::project_logos`] named.
    pub(crate) fn logo(&self, sha256: &str) -> Option<Vec<u8>> {
        let read = self.logos.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        read.values().find(|l| l.sha == sha256).map(|l| l.bytes.to_vec())
    }

    /// Editar projeto: a name equal to the folder's (or empty) clears the user's name.
    pub fn rename_project(&mut self, project: &Path, name: &str) {
        let key = project.display().to_string();
        let folder = project.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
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
        assert_eq!(new_project_action(Path::new("/b"), &known, false), NewProjectAction::AddAndStartOrchestrator);
        assert_eq!(new_project_action(Path::new("/a"), &known, false), NewProjectAction::StartOrchestrator);
        assert_eq!(new_project_action(Path::new("/w"), &known, true), NewProjectAction::Refuse);
        // A worker worktree is refused even when it is somehow already listed.
        assert_eq!(new_project_action(Path::new("/a"), &known, true), NewProjectAction::Refuse);
        // Another spelling of a known folder (trailing slash, `..`) is the same project.
        assert_eq!(new_project_action(Path::new("/a/"), &known, false), NewProjectAction::StartOrchestrator);
        // Not being a git repo does not matter here: it is still added.
        assert_eq!(new_project_action(Path::new("/not-git"), &[], false), NewProjectAction::AddAndStartOrchestrator);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_spelling_is_the_same_folder() {
        let d = std::env::temp_dir().join(format!("moe-321-{}", std::process::id()));
        let real = d.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let link = d.join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(new_project_action(&link, &[real], false), NewProjectAction::StartOrchestrator);
        std::fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn worktrees_skip_the_main_checkout() {
        let text = "worktree /r\nHEAD a\nbranch refs/heads/main\n\nworktree /r-wt\nHEAD b\nbranch refs/heads/fix/x\n\nworktree /r-d\nHEAD c\ndetached\n";
        let w = parse_worktrees(text, std::path::Path::new("/r"));
        assert_eq!(w, vec![Worktree { path: "/r-wt".into(), branch: "fix/x".into() }, Worktree { path: "/r-d".into(), branch: "detached".into() }]);
    }

    #[test]
    fn group_column_places_only_unassigned_projects_and_respects_later_edits() {
        use moe_core::sidebar_layout::Slot;
        let mut h = Host::new();
        h.projects = vec!["/work/team/a".into(), "/work/team/b".into(), "/work/personal/c".into(), "/work/team/d".into(),
            "/work/team/e".into(), crate::settings::data_dir().join("chats"), "/".into()];
        let l = &mut h.sidebar_layout;
        l.create_group("TEAM");
        l.create_group("Custom");
        l.move_project("/work/team/a", Slot::Pinned, None);
        l.move_project("/work/team/b", Slot::Group(1), None);
        l.move_project("/work/team/d", Slot::Ungrouped, None);
        let before = l.clone();
        h.set_group_column(false);
        assert_eq!(h.sidebar_layout, before);
        h.set_group_column(true);
        h.set_group_column(true);
        assert_eq!(h.sidebar_layout.groups.len(), 3);
        assert_eq!(h.sidebar_layout.groups[0].projects, ["/work/team/e"]);
        assert_eq!(h.sidebar_layout.groups[2].name, "Pessoal");
        assert_eq!(h.sidebar_layout.groups[2].projects, ["/work/personal/c"]);
        assert_eq!(h.sidebar_layout.pinned, before.pinned);
        assert_eq!(h.sidebar_layout.groups[1], before.groups[1]);
        assert_eq!(h.sidebar_layout.ungrouped, before.ungrouped);
        assert!(h.add_project("/work/team/f".into()));
        assert_eq!(h.sidebar_layout.groups[0].projects, ["/work/team/e", "/work/team/f"]);
        h.sidebar_layout.delete_group(0);
        h.set_group_column(false);
        assert!(h.add_project("/work/other/g".into()));
        assert_eq!(h.sidebar_layout.groups.len(), 2);
        h.set_group_column(true);
        assert_eq!(h.sidebar_layout.groups.len(), 3);
        assert_eq!(h.sidebar_layout.groups[2].name, "Other");
        assert_eq!(h.sidebar_layout.slot_of("/work/team/f"), Slot::Ungrouped);
    }

    #[test]
    fn add_and_remove_a_project() {
        let mut h = Host::new();
        assert!(h.add_project("/p/a".into()));
        assert!(!h.add_project("/p/a".into()), "known");
        assert!(!h.add_project(crate::settings::data_dir().join("worktrees/x")), "a worker's worktree");
        assert_eq!(h.projects, vec![PathBuf::from("/p/a")]);
        h.remove_project(Path::new("/p/a"));
        assert_eq!(h.projects, Vec::<PathBuf>::new());
    }

    /// Card #735: a project taken out of the sidebar leaves its group too, and the list reply carries the layout only once it is organised.
    #[test]
    fn removing_a_project_takes_it_out_of_its_group_and_the_reply_carries_the_layout() {
        use moe_core::sidebar_layout::{LayoutOp, Slot};
        let mut h = Host::new();
        h.projects = vec!["/p/a".into(), "/p/b".into()];
        let reply = |h: &Host| match h.read_command(&moe_proto::Command::ListProjects, None, 0) {
            Ok(moe_proto::Reply::Projects(r)) => r,
            other => panic!("{other:?}"),
        };
        assert_eq!(reply(&h).layout, None, "flat list: nothing extra on the wire");
        LayoutOp::CreateGroup("Empresa".into()).apply(&mut h.sidebar_layout);
        LayoutOp::MoveProject { project: "/p/a".into(), to: Slot::Group(0), before: None }.apply(&mut h.sidebar_layout);
        assert_eq!(reply(&h).layout.map(|l| l.groups[0].projects.clone()), Some(vec!["/p/a".to_string()]));
        h.remove_project(Path::new("/p/a"));
        assert_eq!(h.sidebar_layout.groups[0].projects, Vec::<String>::new());
    }

    /// Card MOE-1179: a client asks for a logo by the hash the list names, and a page says what its items do not.
    #[test]
    fn a_client_is_told_of_the_logos_and_of_what_a_page_is_about() {
        let tmp = moe_tmp::TempPath::dir("moe-logos-1179");
        let dir = tmp.path().to_path_buf();
        std::fs::write(dir.join("logo.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        // A 3 by 2 picture, as far as its header says.
        let png: Vec<u8> = [&b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x03\0\0\0\x02"[..], &[8, 6, 0, 0, 0, 0, 0, 0, 0]].concat();
        let mut h = Host::new();
        h.projects = vec![dir.to_path_buf(), dir.join("none")];
        h.set_project_icon(&dir, Some(dir.join("logo.svg")));
        let logos = h.project_logos();
        let sha = logos.get(&dir.display().to_string()).expect("the project with a logo");
        assert_eq!((logos.len(), h.get_blob(sha).unwrap().data.is_empty()), (1, false));

        let mut s = crate::session::Session::new(1, moe_acp::AgentKind::Claude, dir.to_path_buf(), moe_core::Level::default());
        s.key = "k1".into();
        let picture = moe_core::Img::new("image/png", png);
        let sha = picture.sha256().to_string();
        s.t.items.push(moe_core::Item::User { text: "a".into(), images: vec![picture], files: vec![], at: 1, system: None });
        s.t.publish(None, "markdown", "Report", "# Done".into());
        h.sessions.push(s);
        let page = |h: &Host| match h.read_command(&moe_proto::Command::GetTranscriptPage { session_id: "k1".into(), before: None, limit: 10 }, None, 0) {
            Ok(moe_proto::Reply::TranscriptPage(p)) => p,
            other => panic!("{other:?}"),
        };
        let first = page(&h);
        assert_eq!(first.image_sizes.get(&sha), Some(&(3, 2)));
        assert_eq!(first.artifacts.iter().map(|a| (a.title.as_str(), a.content.as_str())).collect::<Vec<_>>(), [("Report", "# Done")]);
        assert_eq!(first.checkpoints, Vec::<usize>::new(), "no git folder, no copy");

        let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&dir).status().unwrap().success());
        git(&["init", "-q"]);
        // A machine with no identity of its own cannot write the copy.
        git(&["config", "user.name", "t"]);
        git(&["config", "user.email", "t@example.com"]);
        crate::checkpoint::capture(&dir, &crate::checkpoint::ref_name("k1", 0)).unwrap();
        assert_eq!(page(&h).checkpoints, [0]);
    }

    /// An icon is whatever file a client named: its bytes are sent only when they are a picture.
    #[test]
    fn a_file_that_is_no_picture_is_never_sent_as_a_logo() {
        use sha2::{Digest as _, Sha256};
        let tmp = moe_tmp::TempPath::dir("moe-icon-text-1179");
        let dir = tmp.path().to_path_buf();
        let secret = b"a private key, which quotes <svg in passing";
        std::fs::write(dir.join("id_key"), secret).unwrap();
        let sha = Sha256::digest(secret).iter().fold(String::new(), |s, b| s + &format!("{b:02x}"));
        let mut h = Host::new();
        h.projects = vec![dir.clone()];
        h.set_project_icon(&dir, Some(dir.join("id_key")));
        assert!(h.project_logos().is_empty());
        assert!(h.get_blob(&sha).is_err());
    }

    #[test]
    fn a_host_with_no_shell_finds_the_logos_itself() {
        let tmp = moe_tmp::TempPath::dir("moe-icons-1179");
        let dir = tmp.path().to_path_buf();
        std::fs::write(dir.join("logo.svg"), "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        let mut h = Host::new();
        h.projects = vec![dir.clone()];
        assert!(h.project_logos().is_empty());
        for _ in 0..500 {
            h.discover_icons_with(|project| Some(project.join("logo.svg")));
            if !h.project_logos().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(h.project_logos().contains_key(&dir.display().to_string()));
    }

    #[test]
    fn names_and_icons_fall_back_to_the_folder() {
        let mut h = Host::new();
        let p = Path::new("/p/moe");
        assert_eq!(h.project_name(p), "moe");
        h.rename_project(p, "Mo");
        assert_eq!(h.project_name(p), "Mo");
        h.rename_project(p, "moe");
        assert_eq!(h.project_name(p), "moe", "the folder's own name clears the user's");
        assert!(h.icon_begin(p) && !h.icon_begin(p));
        h.icon_found(p.into(), Some("/nonexistent.png".into()));
        assert_eq!(h.project_icon_file(p), Some(PathBuf::from("/nonexistent.png")));
    }
}
