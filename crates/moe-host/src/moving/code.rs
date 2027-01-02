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

/// Is there when the branch of the copy was made by move `id`: it comes to be in the same write as the branch.
fn made_of(id: &str) -> String {
    format!("refs/moe/moves/{id}-branch")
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

impl Standing {
    /// The real path of the folder of the conversation.
    pub fn cwd(&self) -> PathBuf {
        if self.inside.is_empty() { self.top.clone() } else { self.top.join(&self.inside) }
    }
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

/// The commits that every one of `projects` has, at the ends of what one of them has: the conversation may go to any of them.
pub(super) fn shared_tips(projects: &[PathBuf]) -> Vec<String> {
    let mut seen = HashSet::new();
    let all: Vec<String> = projects.iter().flat_map(|p| tips(p)).filter(|c| seen.insert(c.clone())).collect();
    if projects.len() < 2 {
        return all;
    }
    projects.iter().fold(all, |left, p| reached(p, left)).into_iter().take(TIPS).collect()
}

/// The ones of `commits` that a branch of `project` leads to. When git does not say, none: then all of the code comes.
fn reached(project: &Path, commits: Vec<String>) -> Vec<String> {
    let fed = |args: &[&str], of: &[String]| git_fed(project, args, &of.iter().map(|c| format!("{c}\n")).collect::<String>());
    let Ok(kinds) = fed(&["cat-file", "--batch-check"], &commits) else { return vec![] };
    let here: HashSet<&str> = kinds.lines().filter_map(|l| l.split_once(" commit ")).map(|(c, _)| c).collect();
    let here: Vec<String> = commits.into_iter().filter(|c| here.contains(c.as_str())).collect();
    if here.is_empty() {
        return here;
    }
    let Ok(loose) = fed(&["rev-list", "--stdin", "--not", "--all"], &here) else { return vec![] };
    let loose: HashSet<&str> = loose.lines().collect();
    here.into_iter().filter(|c| !loose.contains(c.as_str())).collect()
}

/// The commits at the ends of what `project` has.
fn tips(project: &Path) -> Vec<String> {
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
    let commit = crate::checkpoint::capture_without(&at.top, &name, &let_go(&at.top).map_err(refused)?, &beside(&at.top).map_err(refused)?).map_err(refused)?;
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
    let sizes = git(&at.top, &["ls-tree", "-r", "-l", "-z", &commit]).map_err(refused)?;
    let bytes = sizes.split('\0').filter_map(|line| line.split_once('\t')?.0.split_whitespace().last()?.parse::<u64>().ok()).sum();
    let code = Code { head: at.head.clone(), commit, tree, branch: at.branch.clone(), inside: at.inside.clone(), bytes };
    Ok((code, stays(&at.top).map_err(refused)?))
}

fn names(out: &str) -> impl Iterator<Item = &str> {
    out.split('\0').filter(|n| !n.is_empty())
}

/// The ones of `all` that the rules of the folder ignore, whatever git knows of them.
fn ruled_out(top: &Path, all: &str) -> Result<Vec<String>, String> {
    if all.is_empty() {
        return Ok(vec![]);
    }
    match git_fed(top, &["check-ignore", "-z", "--no-index", "--stdin"], all) {
        Ok(out) => Ok(names(&out).map(str::to_string).collect()),
        // It ends badly, and says nothing, when none of them is. With any other end nobody knows, and nothing goes.
        Err(e) if e.is_empty() => Ok(vec![]),
        Err(e) => Err(e),
    }
}

/// What the last commit has, the person took out of git since (`git rm --cached`) and git ignores now: a secret, most of the time.
fn let_go(top: &Path) -> Result<Vec<String>, String> {
    ruled_out(top, &git(top, &["diff", "--cached", "--no-renames", "--name-only", "--diff-filter=D", "-z", "HEAD"])?)
}

/// The names of what git ignores in the folder, a whole folder as one.
pub(super) fn ignored(top: &Path) -> Result<Vec<String>, String> {
    let out = git(top, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory", "--no-empty-directory"])?;
    Ok(out.split('\0').filter(|n| !n.is_empty()).map(str::to_string).collect())
}

/// The repositories inside this one that it does not know, with a `/` at the end.
fn strangers(top: &Path) -> Result<Vec<String>, String> {
    Ok(names(&git(top, &["ls-files", "-o", "--exclude-standard", "-z"])?).filter(|n| n.ends_with('/')).map(str::to_string).collect())
}

/// The ones it knows, which it keeps as the name of a commit.
fn known(top: &Path) -> Result<Vec<String>, String> {
    let all = git(top, &["ls-files", "-s", "-z"])?;
    Ok(names(&all).filter(|l| l.starts_with("160000")).filter_map(|l| l.split_once('\t')).map(|(_, n)| n.to_string()).collect())
}

/// The folders git is not to look into: the repositories it does not know, and a known one that has no commit now, at which it would stop.
fn beside(top: &Path) -> Result<Vec<String>, String> {
    let mut all = strangers(top)?;
    all.extend(known(top)?.into_iter().filter(|n| top.join(n).join(".git").exists() && git(&top.join(n), &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err()));
    Ok(all)
}

/// The names of what does not go. Nothing changes.
pub(super) fn stays(top: &Path) -> Result<Vec<String>, String> {
    let here = |n: &str| top.join(n).symlink_metadata().is_ok();
    let mut all = ignored(top)?;
    // Repositories inside this one, which git knows or not.
    all.extend(known(top)?.into_iter().filter(|n| here(n)).map(|n| format!("{n}/")));
    all.extend(strangers(top)?);
    // Staged by force though ignored.
    all.extend(ruled_out(top, &git(top, &["diff", "--cached", "--no-renames", "--name-only", "--diff-filter=A", "-z", "HEAD"])?)?.into_iter().filter(|n| here(n)));
    all.sort();
    all.dedup();
    if all.len() > STAYS {
        let more = all.len() - STAYS;
        all.truncate(STAYS);
        all.push(format!("… +{more}"));
    }
    Ok(all)
}

/// What the files that go take on the disk. Nothing changes.
pub(super) fn weigh(top: &Path) -> Result<u64, String> {
    let all = git(top, &["ls-files", "-c", "-o", "--exclude-standard", "--deduplicate", "-z"])?;
    let forced = ruled_out(top, &git(top, &["diff", "--cached", "--no-renames", "--name-only", "--diff-filter=A", "-z", "HEAD"])?)?;
    Ok(names(&all).filter(|n| !forced.iter().any(|f| f == n)).filter_map(|n| top.join(n).symlink_metadata().ok()).filter(|m| !m.is_dir()).map(|m| m.len()).sum())
}

pub(super) fn drop_ref(dir: &Path, id: &str) -> Result<(), String> {
    for name in [made_of(id), ref_of(id)] {
        git(dir, &[NO_HOOKS.as_slice(), &["update-ref", "-d", &name]].concat())?;
    }
    Ok(())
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
pub(super) fn lay(project: &Path, dir: &Path, branch: Option<&str>, id: &str, c: &Code) -> Result<(), Refused> {
    let path = dir.to_str().ok_or_else(|| Refused::Failed("the folder of Moe does not read".into()))?;
    let on = if let Some(b) = branch {
        // Refused when somebody made a branch of this name since it was chosen.
        let both = format!("create refs/heads/{b} {head}\ncreate {} {head}\n", made_of(id), head = c.head);
        git_fed(project, &[NO_HOOKS.as_slice(), &["update-ref", "--stdin"]].concat(), &both).map_err(refused)?;
        vec![path, b]
    } else {
        vec!["--detach", path, &c.head]
    };
    git_worktree(project, &[NO_HOOKS.as_slice(), &["worktree", "add", "-q", "--no-checkout"], &on].concat()).map_err(refused)?;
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
    // Only the one this move made, and nobody uses.
    if let Some(b) = branch.map(|b| format!("refs/heads/{b}"))
        && git(project, &["rev-parse", "--verify", "--quiet", &made_of(id)]).is_ok()
        && git(project, &["rev-parse", "--verify", "--quiet", &b]).is_ok_and(|at| at == c.head)
        && !git(project, &["worktree", "list", "--porcelain"])?.lines().any(|l| l.strip_prefix("branch ") == Some(&b))
    {
        git(project, &[NO_HOOKS.as_slice(), &["update-ref", "-d", &b, &c.head]].concat())?;
    }
    drop_ref(project, id)
}
