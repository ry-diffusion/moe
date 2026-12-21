//! A task on another machine (card #455, ADR 0124): the hosts the user listed, and the script the runner runs instead of the command.
//!
//! The script is one local `/bin/sh` process group, so the runner's log, progress and cancel work on it unchanged. It writes the working
//! tree as a commit with no parent through a temporary index (the user's index, branches and hooks are not touched), pushes it over the
//! system `ssh`, checks it out on the host and runs the command there. The runner holds the last ssh's stdin open: when it closes (a
//! cancel, a dead runner, a lost link) the host kills the command's process group.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use moe_core::tasks::shell::quote;

/// The user's list of machines, `name = "user@host"` a line, in Moe's data directory. Being in it is the opt-in: an alias of
/// `~/.ssh/config` alone never runs anything (that file may name production servers).
pub const HOSTS_FILE: &str = "task-hosts.toml";

/// The `on` value that forces this machine.
pub const LOCAL: &str = "local";

const SSH_OPTIONS: &str = "-o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15 -o ServerAliveCountMax=4";

pub type Hosts = BTreeMap<String, String>;

/// The listed machines; none when the file does not exist.
pub fn hosts() -> Result<Hosts, String> {
    let path = moe_db::data_dir().join(HOSTS_FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_hosts(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Hosts::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub fn parse_hosts(text: &str) -> Result<Hosts, String> {
    let hosts: Hosts = toml::from_str(text).map_err(|e| format!("{HOSTS_FILE}: {}", e.message()))?;
    let plain = |s: &str, more: &str| !s.is_empty() && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || more.contains(c));
    for (name, target) in &hosts {
        if name == LOCAL || !plain(name, "-_") {
            return Err(format!("{HOSTS_FILE}: {name:?} cannot name a machine (letters, digits, '-' and '_'; not {LOCAL:?})"));
        }
        if !plain(target, "@._-") {
            return Err(format!("{HOSTS_FILE}: {name} must be an SSH host, like \"user@host\""));
        }
    }
    Ok(hosts)
}

/// The checkout `cwd` is in: its top folder, and `cwd` relative to it.
pub fn checkout(cwd: &Path) -> Option<(PathBuf, PathBuf)> {
    let top = cwd.ancestors().find(|d| d.join(".git").exists())?;
    Some((top.to_path_buf(), cwd.strip_prefix(top).ok()?.to_path_buf()))
}

/// The project's folder on the host, relative to the home there: one for the repository and all its worktrees, so its build stays warm.
fn remote_dir(top: &Path) -> String {
    format!(".cache/moe/tasks/{}", super::slug(&super::main_repo(top)))
}

/// The queue of a project on a host: its runs share one folder there, so they go one at a time.
pub fn queue_name(host: &str, top: &Path) -> String {
    format!("remote-{host}-{}", super::slug(&super::main_repo(top)))
}

/// What the host runs, in a login shell (its PATH has the toolchains): check the pushed commit out, then the command in a process group
/// of its own, killed when stdin closes. Ignored files stay (`clean` without -x): the build cache is there.
fn on_host(dir: &str, sub: &Path, cmd: &str) -> String {
    let sub = if sub.as_os_str().is_empty() { ".".into() } else { sub.display().to_string() };
    format!(
        r#"cd "$HOME"/{dir} && git checkout -q -f --detach refs/moe/run && git clean -ffdq && cd {sub} || exit 1
export CARGO_TERM_PROGRESS_WHEN=always CARGO_TERM_PROGRESS_WIDTH=120
exec 3<&0
set -m
sh -c {cmd} </dev/null 3<&- 2>&1 &
job=$!
{{ cat <&3 >/dev/null; kill -TERM -- -$job; }} >/dev/null 2>&1 &
watch=$!
exec >/dev/null 2>&1 # bash prints job notices ("[1]- Exit 7"); the command has its own output already
wait $job
code=$?
kill -KILL -- -$job -$watch 2>/dev/null
exit $code"#,
        dir = quote(dir),
        sub = quote(&sub),
        cmd = quote(cmd),
    )
}

/// The whole run as one local shell script, for `/bin/sh -c` with its folder at `top` and stdin held open. `ssh` is the program (tests
/// give a script).
// shortcut: submodules, Git LFS files and ignored files are not sent, and the host's login shell must read POSIX quotes; when a project
// needs them, a setup command per host.
pub fn script(ssh: &str, target: &str, top: &Path, sub: &Path, cmd: &str) -> String {
    let dir = remote_dir(top);
    let ssh = format!("{} {SSH_OPTIONS}", quote(ssh));
    format!(
        r#"set -e
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 143' TERM INT HUP
cp "$(git rev-parse --git-path index)" "$tmp/index" 2>/dev/null || :
export GIT_AUTHOR_NAME=moe GIT_AUTHOR_EMAIL=moe@localhost GIT_COMMITTER_NAME=moe GIT_COMMITTER_EMAIL=moe@localhost
GIT_INDEX_FILE="$tmp/index" git add -A </dev/null
tree=$(GIT_INDEX_FILE="$tmp/index" git write-tree)
commit=$(git commit-tree "$tree" -m "moe run_task" </dev/null)
{ssh} {target} {init} </dev/null
GIT_SSH_COMMAND={ssh_q} git push -q --no-verify --force {url} "$commit:refs/moe/run" </dev/null
{ssh} {target} {run}"#,
        target = quote(target),
        init = quote(&format!("git init -q {}", quote(&dir))),
        ssh_q = quote(&ssh),
        url = quote(&format!("{target}:{dir}")),
        run = quote(&format!("bash -lc {}", quote(&on_host(&dir, sub, cmd)))),
    )
}
