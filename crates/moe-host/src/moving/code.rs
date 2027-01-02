//! The code of a move: what the folder of a conversation has, committed or not, as a bundle of git, and a working copy made of it. The
//! folder of the person is never written in, on either side.

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use super::Refused;
use super::package::{Code, is_hex};
use crate::orchestra::{git, git_worktree};

/// The commits the destination says it has, at most.
const TIPS: usize = 4000;
/// The names of what stays, at most.
const STAYS: usize = 5000;
/// The project's own hooks run nothing of what came from outside.
const NO_HOOKS: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];

fn refused(e: String) -> Refused {
    Refused::Git(e)
}

pub(super) fn ref_of(id: &str) -> String {
    format!("refs/moe/moves/{id}")
}

fn is_commit(s: &str) -> bool {
    is_hex(s, 40) || is_hex(s, 64)
}

/// The folder of a conversation that may go.
#[derive(Clone, Debug)]
pub(super) struct Standing {
    pub top: PathBuf,
    pub inside: String,
    pub head: String,
    pub branch: Option<String>,
    pub repository: String,
}

pub(super) fn standing(cwd: &Path) -> Result<Standing, Refused> {
    let no = |why: &str| Refused::Git(why.to_string());
    let cwd = cwd.canonicalize().map_err(|_| no("the folder of the conversation is gone"))?;
    let top = git(&cwd, &["rev-parse", "--show-toplevel"]).map_err(|_| no("the folder is of no repository"))?;
    let top = PathBuf::from(top).canonicalize().map_err(|_| no("the folder is of no repository"))?;
    let repository = crate::repository::repository_of(&top).ok_or_else(|| no("the repository has no address of origin"))?;
    let head = git(&top, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).map_err(|_| no("the repository has no commit"))?;
    for (file, what) in [("MERGE_HEAD", "merge"), ("rebase-merge", "rebase"), ("rebase-apply", "rebase"), ("CHERRY_PICK_HEAD", "cherry-pick"), ("REVERT_HEAD", "revert"), ("BISECT_LOG", "bisect")] {
        if git(&top, &["rev-parse", "--git-path", file]).is_ok_and(|p| top.join(p).exists()) {
            return Err(no(&format!("there is a {what} half done")));
        }
    }
    if !git(&top, &["ls-files", "-u"]).map_err(refused)?.is_empty() {
        return Err(no("there are conflicts to solve"));
    }
    // What it leaves out of the folder would arrive as deleted.
    if git(&top, &["config", "--bool", "core.sparseCheckout"]).is_ok_and(|v| v == "true") {
        return Err(no("the working copy has only a part of the files"));
    }
    let inside = cwd.strip_prefix(&top).map_err(|_| no("the folder is out of its repository"))?;
    let inside = inside.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>().ok_or_else(|| no("the name of the folder does not read"))?.join("/");
    let branch = git(&top, &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok();
    Ok(Standing { top, inside, head, branch, repository })
}

/// The commits at the ends of what `project` has.
pub(super) fn tips(project: &Path) -> Vec<String> {
    let all = git(project, &["for-each-ref", "--sort=-committerdate", "--format=%(objectname)", "refs/heads", "refs/remotes"]).unwrap_or_default();
    let mut seen = HashSet::new();
    let head = git(project, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).ok();
    head.into_iter().chain(all.lines().map(str::to_string)).filter(|c| is_commit(c) && seen.insert(c.clone())).take(TIPS).collect()
}

/// Git with `input` on its way in.
fn git_fed(dir: &Path, args: &[&str], input: &str) -> Result<String, String> {
    let mut child = Command::new("git").arg("-C").arg(dir).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("git: {e}"))?;
    let mut to = child.stdin.take().ok_or("git takes no input")?;
    let text = input.to_string();
    // Beside the reading: git may answer before it read all.
    let feed = std::thread::Builder::new().name("moe-git-feed".into()).spawn(move || to.write_all(text.as_bytes())).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = feed.join();
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// What goes, in the bundle `to`: the folder as it is now, over the commits of `known` that are here too. The names are what stays.
pub(super) fn pack(at: &Standing, id: &str, known: &[String], to: &Path) -> Result<(Code, Vec<String>), Refused> {
    let name = ref_of(id);
    let commit = crate::checkpoint::capture(&at.top, &name).map_err(refused)?;
    let tree = git(&at.top, &["rev-parse", &format!("{commit}^{{tree}}")]).map_err(refused)?;
    let known: Vec<&str> = known.iter().map(String::as_str).filter(|c| is_commit(c)).take(TIPS).collect();
    let here = git_fed(&at.top, &["cat-file", "--batch-check"], &known.iter().map(|c| format!("{c}\n")).collect::<String>()).map_err(refused)?;
    let mut want = format!("{name}\n");
    for line in here.lines() {
        if let Some((c, _)) = line.split_once(" commit ") {
            want.push_str(&format!("^{c}\n"));
        }
    }
    let _ = std::fs::remove_file(to);
    let path = to.to_str().ok_or_else(|| Refused::Failed("the folder of Moe does not read".into()))?;
    git_fed(&at.top, &["bundle", "create", "-q", path, "--stdin"], &want).map_err(refused)?;
    #[cfg(unix)]
    std::fs::set_permissions(to, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(|e| Refused::Failed(e.to_string()))?;
    let files = files(&at.top, &commit).map_err(refused)?;
    let code = Code { head: at.head.clone(), commit, tree, branch: at.branch.clone(), inside: at.inside.clone(), bytes: files.iter().map(|f| f.size).sum() };
    Ok((code, stays(&at.top, &files).map_err(refused)?))
}

struct InTree {
    size: u64,
    /// A repository inside this one: only its name is in the tree.
    repository: bool,
    path: String,
}

fn files(top: &Path, commit: &str) -> Result<Vec<InTree>, String> {
    let out = git(top, &["ls-tree", "-r", "-l", "-z", commit])?;
    Ok(out.split('\0').filter_map(|line| line.split_once('\t')).map(|(what, path)| {
        let size = what.split_whitespace().last().and_then(|n| n.parse().ok()).unwrap_or(0);
        InTree { size, repository: what.starts_with("160000"), path: path.into() }
    }).collect())
}

/// The names of what git ignores in the folder, a whole folder as one.
pub(super) fn ignored(top: &Path) -> Result<Vec<String>, String> {
    let out = git(top, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory", "--no-empty-directory"])?;
    Ok(out.split('\0').filter(|n| !n.is_empty()).map(str::to_string).collect())
}

fn stays(top: &Path, goes: &[InTree]) -> Result<Vec<String>, String> {
    let mut all = ignored(top)?;
    all.extend(goes.iter().filter(|f| f.repository).map(|f| format!("{}/", f.path)));
    // Staged by force though ignored: not among the ones above, and not in what goes.
    let gone: HashSet<&str> = goes.iter().map(|f| f.path.as_str()).collect();
    let staged = git(top, &["diff", "--cached", "--name-only", "--diff-filter=A", "-z", "HEAD"])?;
    all.extend(staged.split('\0').filter(|n| !n.is_empty() && !gone.contains(n) && top.join(n).symlink_metadata().is_ok()).map(str::to_string));
    all.sort();
    all.dedup();
    if all.len() > STAYS {
        let more = all.len() - STAYS;
        all.truncate(STAYS);
        all.push(format!("… +{more}"));
    }
    Ok(all)
}

pub(super) fn drop_ref(dir: &Path, id: &str) -> Result<(), String> {
    git(dir, &[NO_HOOKS.as_slice(), &["update-ref", "-d", &ref_of(id)]].concat()).map(|_| ())
}

/// The code of a package is one that git could have, in a folder inside the copy.
pub(super) fn check(c: &Code) -> Result<(), Refused> {
    let inside = Path::new(&c.inside);
    let plain = !c.inside.contains(['\\', '\0']) && inside.components().all(|p| matches!(p, Component::Normal(n) if !n.eq_ignore_ascii_case(".git")));
    if [&c.head, &c.commit, &c.tree].into_iter().all(|s| is_commit(s)) && plain { Ok(()) } else { Err(Refused::Package("its code is not one of git".into())) }
}

/// The branch the copy gets: the one it had, or another name when that one is taken. Nothing is made.
pub(super) fn branch_for(project: &Path, had: Option<&str>, id: &str) -> Option<String> {
    let had = had?;
    let taken: Vec<String> = git(project, &["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"]).unwrap_or_default().lines().map(str::to_lowercase).collect();
    // A branch is a file, and `a` cannot be one when `a/b` is.
    let free = |name: &str| {
        let name = name.to_lowercase();
        taken.iter().all(|t| *t != name && !t.starts_with(&format!("{name}/")) && !name.starts_with(&format!("{t}/")))
    };
    let fits = |name: &str| !name.starts_with('-') && git(project, &["check-ref-format", &format!("refs/heads/{name}")]).is_ok();
    let short = &id[..8];
    [had.to_string(), format!("{had}-moe-{short}")].into_iter().find(|n| fits(n) && free(n)).or_else(|| Some(format!("moe-move-{short}")))
}

/// Brings the bundle into the repository of `project`, under the hidden ref alone.
pub(super) fn fetch(project: &Path, bundle: &Path, id: &str, c: &Code) -> Result<(), Refused> {
    let path = bundle.to_str().ok_or_else(|| Refused::Failed("the folder of Moe does not read".into()))?;
    let name = ref_of(id);
    let heads = git(project, &["bundle", "list-heads", path]).map_err(|_| Refused::Package("its code does not read".into()))?;
    if heads != format!("{} {name}", c.commit) {
        return Err(Refused::Package("its code is of another move".into()));
    }
    git(project, &["bundle", "verify", "-q", path]).map_err(|e| Refused::Git(format!("the repository here does not have what the code stands on: {e}")))?;
    let refs = format!("+{name}:{name}");
    let args = ["-c", "fetch.fsckObjects=true", "-c", "gc.auto=0", "-c", "maintenance.auto=false", "fetch", "-q", "--no-tags", "--no-write-fetch-head", "--no-recurse-submodules", path, &refs];
    git(project, &[NO_HOOKS.as_slice(), &args].concat()).map_err(refused)?;
    let is = |what: &str| git(project, &["rev-parse", "--verify", "--quiet", what]).unwrap_or_default();
    if is(&name) != c.commit || is(&format!("{name}^1")) != c.head || is(&format!("{name}^{{tree}}")) != c.tree {
        return Err(Refused::Package("its code is not what it says".into()));
    }
    Ok(())
}

/// The working copy `dir`, on `branch`, with what was not committed still not committed.
pub(super) fn lay(project: &Path, dir: &Path, branch: Option<&str>, c: &Code) -> Result<(), Refused> {
    let path = dir.to_str().ok_or_else(|| Refused::Failed("the folder of Moe does not read".into()))?;
    let on = match branch {
        Some(b) => vec!["-b", b],
        None => vec!["--detach"],
    };
    git_worktree(project, &[NO_HOOKS.as_slice(), &["worktree", "add", "-q", "--no-checkout"], &on, &[path, &c.head]].concat()).map_err(refused)?;
    git(dir, &[NO_HOOKS.as_slice(), &["read-tree", "-u", "--reset", &c.commit]].concat()).map_err(refused)?;
    git(dir, &[NO_HOOKS.as_slice(), &["reset", "-q", "--mixed"]].concat()).map_err(refused)?;
    if crate::checkpoint::tree(dir, Some(&c.commit)).map_err(refused)? != c.tree {
        return Err(Refused::Git("the files did not arrive as they left".into()));
    }
    Ok(())
}

/// Whether the copy is as [`lay`] left it, with no new file, ignored ones too.
pub(super) fn untouched(dir: &Path, c: &Code) -> bool {
    git(dir, &["rev-parse", "HEAD"]).is_ok_and(|h| h == c.head) && crate::checkpoint::tree(dir, Some(&c.commit)).is_ok_and(|t| t == c.tree) && ignored(dir).is_ok_and(|i| i.is_empty())
}

/// Takes the copy and its branch away. The branch stays when something was committed on it.
pub(super) fn take_away(project: &Path, dir: &Path, branch: Option<&str>, id: &str, c: &Code) -> Result<(), String> {
    let path = dir.to_str().ok_or("the folder of Moe does not read")?;
    let listed = git(project, &["worktree", "list", "--porcelain"])?.lines().any(|l| l.strip_prefix("worktree ").is_some_and(|p| Path::new(p) == dir));
    if listed {
        git_worktree(project, &[NO_HOOKS.as_slice(), &["worktree", "remove", "--force", path]].concat())?;
    }
    if dir.symlink_metadata().is_ok() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Only what this move made: it makes the branch after the hidden ref.
    if let Some(b) = branch
        && git(project, &["rev-parse", "--verify", "--quiet", &ref_of(id)]).is_ok()
        && git(project, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).is_ok_and(|at| at == c.head)
    {
        git(project, &[NO_HOOKS.as_slice(), &["update-ref", "-d", &format!("refs/heads/{b}"), &c.head]].concat())?;
    }
    drop_ref(project, id)
}
