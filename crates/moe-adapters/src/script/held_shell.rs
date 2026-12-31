//! The shell of an agent that has a contract (MOE-1537, docs/specs/2026-12-31-executors-and-mates.md): the same command, started by the
//! system's own sandbox, so what it may write does not depend on reading it. Reading stays free. Never an open shell in its place.

use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use moe_core::contract::Contract;

use super::hands::{lands, real};

/// A file, or a folder with all that is in it. The last rule that has a path wins.
#[derive(Debug, PartialEq, Eq)]
enum Rule {
    Open(PathBuf),
    Closed(PathBuf),
}

/// Where the repository of a folder keeps what a commit writes.
#[derive(Debug, PartialEq, Eq)]
struct Git {
    /// The .git of the folder: in a worktree, a file.
    at: PathBuf,
    /// The index and the HEAD of this copy.
    dir: PathBuf,
    /// The objects and the branches, of every copy.
    common: PathBuf,
    /// The folder of the branch it is on, as "refs/heads/moe".
    branch: Option<PathBuf>,
}

impl Git {
    fn of(cwd: &Path) -> Option<Self> {
        let at = cwd.ancestors().map(|d| d.join(".git")).find(|g| g.exists())?;
        let line = |file: PathBuf| std::fs::read_to_string(file).ok().map(|t| t.trim().to_string());
        let dir = if at.is_dir() { real(&at)? } else { real(&at.parent()?.join(line(at.clone())?.strip_prefix("gitdir:")?.trim()))? };
        let common = line(dir.join("commondir")).and_then(|c| real(&dir.join(c))).unwrap_or_else(|| dir.clone());
        // In the middle of a rebase HEAD has no branch, and its end moves the one kept here.
        let on = line(dir.join("HEAD")).and_then(|h| h.strip_prefix("ref: ").map(str::to_string)).or_else(|| ["rebase-merge", "rebase-apply"].iter().find_map(|d| line(dir.join(d).join("head-name"))));
        let branch = on.map(PathBuf::from).filter(|b| b.starts_with("refs/heads") && b.components().all(|c| matches!(c, Component::Normal(_)))).and_then(|b| b.parent().map(Path::to_path_buf));
        Some(Self { at, dir, common, branch })
    }

    /// What a commit on its own branch writes.
    fn commit(&self) -> Vec<PathBuf> {
        let branch = self.branch.iter().flat_map(|b| [self.common.join(b), self.common.join("logs").join(b)]);
        [self.dir.clone(), self.common.join("objects")].into_iter().chain(branch).collect()
    }
}

/// What a command writes to whatever it is for: the temporary folders, and the caches that cargo and npm do not work without.
fn places() -> Vec<PathBuf> {
    let home = moe_acp::home_dir();
    let cargo = std::env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    let mut all = vec![std::env::temp_dir(), "/tmp".into(), "/var/tmp".into()];
    if cfg!(target_os = "macos") {
        all.push("/private/var/folders".into());
    }
    // Not all of cargo's folder: its programs and its settings are there too.
    all.extend(["registry", "git", "shared-build"].map(|d| cargo.join(d)));
    all.extend([".npm", ".cache"].map(|d| home.join(d)));
    all.iter().filter_map(|p| lands(p)).collect()
}

/// The files of the contract, where a write to each lands. One that is a link gives nothing, as in edit(): what it leads to has to be named.
fn files(contract: &Contract, cwd: &Path) -> Vec<PathBuf> {
    contract.files.iter().map(|f| if f == "." { cwd.to_path_buf() } else { cwd.join(f) }).filter(|at| lands(at).as_ref() == Some(at)).collect()
}

fn rules(cwd: &Path, files: Vec<PathBuf>, places: Vec<PathBuf>, git: Option<&Git>, commits: bool) -> Vec<Rule> {
    let mut all: Vec<Rule> = places.into_iter().map(Rule::Open).collect();
    all.push(Rule::Closed(cwd.into()));
    if cwd.join("Cargo.toml").is_file() {
        all.push(Rule::Open(cwd.join("target")));
    }
    all.extend(files.into_iter().filter(|f| git.is_none_or(|g| !f.starts_with(&g.at))).map(Rule::Open));
    if let Some(git) = git {
        all.extend([&git.at, &git.dir, &git.common].map(|p| Rule::Closed(p.clone())));
        if commits {
            all.extend(git.commit().into_iter().map(Rule::Open));
            // A new git takes it to forget a merge, after every commit, and says an error where it cannot. The branches in packed-refs stay closed.
            all.push(Rule::Open(git.common.join("packed-refs.lock")));
            // What git runs for whoever uses this repository next.
            all.extend(["hooks", "config"].map(|p| Rule::Closed(git.common.join(p))));
        }
    }
    // What is said of a folder does not hold for what is said of something in it: a project may be in a temporary folder.
    all.sort_by_key(|(Rule::Open(p) | Rule::Closed(p))| p.components().count());
    all
}

/// For sandbox-exec.
fn profile(rules: &[Rule]) -> String {
    let line = |does: &str, p: &Path| format!("({does} file-write* (subpath \"{}\"))\n", p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\""));
    let rules = rules.iter().map(|r| match r {
        Rule::Open(p) => line("allow", p),
        Rule::Closed(p) => line("deny", p),
    });
    ["(version 1)\n(allow default)\n(deny file-write*)\n".to_string(), line("allow", Path::new("/dev"))].into_iter().chain(rules).collect()
}

/// For bwrap.
fn arguments(rules: &[Rule]) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = ["--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev"].map(PathBuf::from).into();
    for r in rules {
        let (does, p) = match r {
            Rule::Open(p) => ("--bind-try", p),
            Rule::Closed(p) => ("--ro-bind-try", p),
        };
        all.extend([does.into(), p.clone(), p.clone()]);
    }
    all.push("--".into());
    all
}

/// Makes the folders that the command could not: the ones above a new name, which are closed, and for bwrap, which opens only what is there,
/// the new ones themselves. There a name with no extension is taken for a folder, and a new file named alone is for write().
fn make(files: &[PathBuf], git: Option<&Git>) {
    let above = files.iter().filter_map(|f| f.parent()).map(Path::to_path_buf);
    let own = files.iter().filter(|f| f.extension().is_none()).cloned().chain(git.map_or_default(Git::commit)).filter(|_| cfg!(target_os = "linux"));
    for dir in above.chain(own).filter(|d| !d.exists()) {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::warn!(dir = %dir.display(), error = %e, "a folder that a held shell may write to was not made");
        }
    }
}

fn no(why: &str) -> String {
    format!("$ is refused to you: your contract holds what a command may change, and {why}. file(), grep(), edit(), write() and moe.run work")
}

/// Whether `program` is there and the system lets it start.
fn starts(program: &Path) -> Result<(), String> {
    let mac = cfg!(target_os = "macos");
    let mut cmd = Command::new(program);
    cmd.args(if mac { &["-p", "(version 1)(allow default)"][..] } else { &["--ro-bind", "/", "/", "--"] }).arg("true").env("PATH", moe_acp::search_path()).stdin(Stdio::null());
    moe_acp::configure_child(&mut cmd, false);
    let said = match cmd.output() {
        Ok(o) if o.status.success() => return Ok(()),
        Ok(o) => String::from_utf8_lossy(&o.stderr).trim().to_string(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !mac => {
            return Err(no("on Linux that takes bubblewrap, which is not installed here. Ask the person to install it: sudo apt install bubblewrap (Debian, Ubuntu), sudo dnf install bubblewrap (Fedora) or sudo pacman -S bubblewrap (Arch)"));
        }
        Err(e) => e.to_string(),
    };
    Err(no(&if mac {
        format!("{} does not start here ({said})", program.display())
    } else {
        format!("bubblewrap does not start here ({said}). The system may refuse user namespaces to it: ask the person to allow them (sudo sysctl kernel.unprivileged_userns_clone=1 on Debian, an AppArmor profile for bwrap on Ubuntu)")
    }))
}

/// The program that holds a command.
fn program() -> Result<PathBuf, String> {
    static FOUND: OnceLock<PathBuf> = OnceLock::new();
    if let Some(p) = FOUND.get() {
        return Ok(p.clone());
    }
    let p = if cfg!(target_os = "macos") {
        PathBuf::from("/usr/bin/sandbox-exec")
    } else if cfg!(target_os = "linux") {
        moe_acp::which("bwrap").unwrap_or_else(|| "bwrap".into())
    } else {
        return Err(no("Moe has nothing to hold it with on this system"));
    };
    starts(&p).inspect_err(|e| tracing::warn!(error = %e, "no shell for an agent with a contract"))?;
    Ok(FOUND.get_or_init(|| p).clone())
}

/// `shell`, for the arguments that come after, that can change only what the contract has. `commits`: it is the worker of a card, which has a
/// branch of its own.
pub(super) fn held(contract: &Contract, cwd: &Path, commits: bool, shell: &Path) -> Result<Command, String> {
    let mut cmd = Command::new(program()?);
    let (files, git) = (files(contract, cwd), Git::of(cwd));
    make(&files, git.as_ref().filter(|_| commits));
    let rules = rules(cwd, files, places(), git.as_ref(), commits);
    if cfg!(target_os = "macos") {
        cmd.arg("-p").arg(profile(&rules));
    } else {
        cmd.args(arguments(&rules));
    }
    cmd.arg(shell);
    Ok(cmd)
}

/// Whether this computer can hold a shell; a test that needs it says so and passes where it cannot.
#[cfg(test)]
pub(super) fn here() -> bool {
    program().inspect_err(|e| eprintln!("SKIPPED: {e}")).is_ok()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn git(branch: Option<&str>) -> Git {
        Git { at: "/w/card/.git".into(), dir: "/p/.git/worktrees/card".into(), common: "/p/.git".into(), branch: branch.map(Into::into) }
    }

    fn said(rules: &[Rule]) -> Vec<String> {
        rules.iter().map(|r| match r { Rule::Open(p) => format!("+{}", p.display()), Rule::Closed(p) => format!("-{}", p.display()) }).collect()
    }

    #[test]
    fn a_mate_writes_to_its_files_and_the_temporary_folders_and_never_to_git() {
        let of = |files: &[&str]| said(&rules(Path::new("/w/card"), files.iter().map(PathBuf::from).collect(), vec!["/tmp".into()], Some(&git(Some("refs/heads/moe"))), false));
        assert_eq!(of(&["/w/card/docs/specs"]), ["+/tmp", "-/w/card", "-/p/.git", "-/w/card/.git", "+/w/card/docs/specs", "-/p/.git/worktrees/card"]);
        assert_eq!(of(&["/w/card"]), ["+/tmp", "-/w/card", "+/w/card", "-/p/.git", "-/w/card/.git", "-/p/.git/worktrees/card"], "all of its folder is not its .git");
        assert_eq!(of(&["/w/card/.git/hooks"]), of(&[]), "nor is a file of .git by name");
    }

    #[test]
    fn who_has_a_card_writes_what_a_commit_on_its_branch_needs() {
        let of = |g: &Git| said(&rules(Path::new("/w/card"), vec![], vec![], Some(g), true));
        assert_eq!(
            of(&git(Some("refs/heads/moe"))),
            ["-/w/card", "-/p/.git", "-/w/card/.git", "+/p/.git/objects", "+/p/.git/packed-refs.lock", "-/p/.git/hooks", "-/p/.git/config", "-/p/.git/worktrees/card", "+/p/.git/worktrees/card", "+/p/.git/refs/heads/moe", "+/p/.git/logs/refs/heads/moe"]
        );
        let plain = Git { at: "/w/card/.git".into(), dir: "/w/card/.git".into(), common: "/w/card/.git".into(), branch: None };
        let all = of(&plain);
        assert_eq!(all[all.len() - 5..], ["+/w/card/.git", "+/w/card/.git/objects", "+/w/card/.git/packed-refs.lock", "-/w/card/.git/hooks", "-/w/card/.git/config"], "with one copy, all but what git runs");
    }

    #[test]
    fn a_project_in_a_temporary_folder_is_closed_and_a_temporary_folder_in_it_is_open() {
        let of = |cwd: &str| said(&rules(Path::new(cwd), vec![], vec!["/tmp".into(), "/home/a/.cache".into()], None, false));
        assert_eq!(of("/tmp/p"), ["+/tmp", "-/tmp/p", "+/home/a/.cache"]);
        assert_eq!(of("/home/a"), ["+/tmp", "-/home/a", "+/home/a/.cache"]);
    }

    #[test]
    fn the_rules_are_told_to_each_system_in_order() {
        let rules = [Rule::Open("/tmp".into()), Rule::Closed("/tmp/a \"b\\".into())];
        assert_eq!(profile(&rules), "(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write* (subpath \"/dev\"))\n(allow file-write* (subpath \"/tmp\"))\n(deny file-write* (subpath \"/tmp/a \\\"b\\\\\"))\n");
        let args = arguments(&rules);
        let args: Vec<_> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(args, ["--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev", "--bind-try", "/tmp", "/tmp", "--ro-bind-try", "/tmp/a \"b\\", "/tmp/a \"b\\", "--"]);
    }

    #[test]
    fn the_repository_of_a_worktree_is_found_and_a_name_that_leaves_it_is_no_branch() {
        let d = moe_tmp::TempPath::dir("moe-held-git");
        let d = real(&d).unwrap();
        let (own, copy) = (d.join("p/.git/worktrees/c"), d.join("c/src"));
        std::fs::create_dir_all(own.join("rebase-merge")).unwrap();
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(d.join("c/.git"), "gitdir: ../p/.git/worktrees/c\n").unwrap();
        std::fs::write(own.join("commondir"), "../..\n").unwrap();
        let branch = |head: &str| {
            std::fs::write(own.join("HEAD"), head).unwrap();
            let g = Git::of(&copy).unwrap();
            assert_eq!((&g.at, &g.dir, &g.common), (&d.join("c/.git"), &own, &d.join("p/.git")));
            g.branch
        };
        assert_eq!(branch("ref: refs/heads/moe/A-1\n"), Some("refs/heads/moe".into()));
        assert_eq!(branch("ref: refs/heads/one\n"), Some("refs/heads".into()));
        assert_eq!(branch("ref: refs/heads/../../hooks/x\n"), None);
        assert_eq!(branch("0123abc\n"), None);
        std::fs::write(own.join("rebase-merge/head-name"), "refs/heads/moe/A-1\n").unwrap();
        assert_eq!(branch("0123abc\n"), Some("refs/heads/moe".into()), "a rebase ends on the branch it began with");
    }

    #[test]
    fn a_system_that_cannot_hold_a_shell_refuses_it_and_says_what_to_do() {
        let e = starts(Path::new("/nowhere/bwrap")).unwrap_err();
        assert!(e.contains("$ is refused to you") && e.contains("edit(), write()"), "{e}");
        #[cfg(target_os = "linux")]
        assert!(e.contains("sudo apt install bubblewrap") && e.contains("not installed"), "{e}");
        // One that is there and is not let go on, as where user namespaces are refused.
        let e = starts(Path::new("/bin/ls")).unwrap_err();
        assert!(e.contains("does not start here"), "{e}");
        #[cfg(target_os = "linux")]
        assert!(e.contains("bubblewrap") && e.contains("user namespaces"), "{e}");
    }
}
