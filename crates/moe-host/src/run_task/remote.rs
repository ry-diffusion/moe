//! A task on another machine (card #455, ADR 0124): the hosts the user listed, and the script the runner runs instead of the command.
//!
//! The script is one local `/bin/sh` process group, so the runner's log, progress and cancel work on it unchanged. It writes the working
//! tree as a commit without history through a temporary index (the user's index, branches and hooks are not touched), pushes it over the
//! system `ssh`, checks it out on the host and starts the command there, with its output and its exit code in files. Then it follows them. When
//! the line falls it follows again from where it was (ADR 0209). The runner holds the script's stdin open: when it closes, or on a cancel, the
//! command is stopped there; and the host stops by itself one that nobody follows for [`GRACE`] seconds.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use moe_core::tasks::shell::quote;

/// The user's list of machines, `name = "user@host"` a line, in Moe's data directory. Being in it is the opt-in: an alias of
/// `~/.ssh/config` alone never runs anything (that file may name production servers).
pub const HOSTS_FILE: &str = "task-hosts.toml";

/// The ssh program a run uses; a test sets its own.
#[cfg(test)]
pub(crate) static FAKE_SSH: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn ssh_program() -> String {
    #[cfg(test)]
    if let Some(ssh) = FAKE_SSH.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
        return ssh;
    }
    "ssh".into()
}

/// How a computer of the account is written where a target of `ssh` goes: `git` and `rsync` read a host in it, and nobody's network has one.
const ACCOUNT: &str = ".moe-account";

pub fn target_of(id: &str) -> String {
    format!("c-{id}{ACCOUNT}")
}

/// The computer of the account this target is.
pub fn id_of(target: &str) -> Option<&str> {
    target.strip_prefix("c-")?.strip_suffix(ACCOUNT)
}

/// What a script starts to run something at `target`, ready for a shell: `ssh`, or this same program over the line of the account.
fn carrier(ssh: &str, target: &str) -> String {
    if id_of(target).is_none() {
        return format!("{} {SSH_OPTIONS}", quote(ssh));
    }
    let me = std::env::current_exe().unwrap_or_else(|_| "moe".into());
    format!("{} task-line", quote(&me.display().to_string()))
}

/// Another computer of the account. What it calls itself is what the tasks know it by; its name is that too, until its person gives it another
/// (card MOE-1415).
#[derive(Clone, Debug)]
pub struct OfAccount {
    pub id: String,
    pub host: String,
    pub name: String,
}

static OF_ACCOUNT: std::sync::Mutex<Vec<OfAccount>> = std::sync::Mutex::new(Vec::new());

fn of_account() -> std::sync::MutexGuard<'static, Vec<OfAccount>> {
    OF_ACCOUNT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The line of the account says who is on it.
pub fn set_of_account(all: Vec<OfAccount>) {
    *of_account() = all;
}

/// The account took this name for it. The line says so too, a moment later.
pub fn renamed(id: &str, name: &str) {
    of_account().iter_mut().filter(|of| of.id == id).for_each(|of| name.clone_into(&mut of.name));
}

/// The one of the account that is this place of [`places`].
pub fn in_account(place: &str) -> Option<OfAccount> {
    let host = host_name(place).unwrap_or_else(|| plain(place));
    of_account().iter().find(|of| plain(&of.host) == host).cloned()
}

/// Everywhere a task may be told to run: the user's list, and the computers of their account that are in it by no other name.
pub fn places() -> Result<Hosts, String> {
    let mut all = hosts()?;
    let same: Vec<String> = all.keys().filter_map(|name| host_name(name)).collect();
    for of in of_account().iter().filter(|of| !same.contains(&plain(&of.host))) {
        all.entry(of.host.clone()).or_insert_with(|| target_of(&of.id));
    }
    Ok(all)
}

fn plain(host: &str) -> String {
    host.trim().trim_end_matches(".local").to_lowercase()
}

/// Where what a machine calls itself is kept, by its name in the list.
fn host_names() -> PathBuf {
    crate::settings::data_dir().join("task-host-names")
}

/// What a machine of the list calls itself, once a task ran there: the same computer may be in the account under that name.
fn host_name(name: &str) -> Option<String> {
    let kept = std::fs::read_to_string(host_names().join(name)).ok()?;
    // v263 kept what came before the name too.
    kept.lines().map(plain).rfind(|n| !n.is_empty())
}

/// What a computer of the account is called, wherever it is shown: the name its person gave it, or else the one it has in the list of this computer.
pub fn title(of: &OfAccount) -> String {
    if of.name != of.host {
        return of.name.clone();
    }
    let listed = hosts().unwrap_or_default().into_keys().find(|name| host_name(name).is_some_and(|host| host == plain(&of.host)));
    listed.unwrap_or_else(|| of.name.clone())
}

pub fn title_of(id: &str) -> Option<String> {
    let of = of_account().iter().find(|of| of.id == id).cloned();
    of.map(|of| title(&of))
}

/// Where the names are of the machines of the list that are in no account.
fn labels() -> PathBuf {
    crate::settings::data_dir().join("task-host-labels")
}

/// The name of a place of [`places`], for people. What runs there goes on knowing it by the place.
pub fn called(place: &str) -> String {
    let kept = || std::fs::read_to_string(labels().join(place)).ok().map(|name| name.trim().to_string()).filter(|name| !name.is_empty());
    in_account(place).map(|of| title(&of)).or_else(kept).unwrap_or_else(|| place.to_string())
}

/// Names a machine of the list that is in no account.
pub fn call(place: &str, name: &str) -> std::io::Result<()> {
    if place.contains(['/', '\\']) || place.starts_with('.') {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    std::fs::create_dir_all(labels())?;
    std::fs::write(labels().join(place), name)
}

/// After a task ran on it: asks once what it calls itself.
pub fn learn_name(name: &str, target: &str) {
    if id_of(target).is_some() || host_name(name).is_some() || name.contains(['/', '\\']) {
        return;
    }
    let said = ask(&ssh_program(), target, r#"echo "moe-host $(hostname)""#, Duration::from_secs(15)).unwrap_or_default();
    // The greeting of a shell may be around it.
    if let Some(host) = said.lines().find_map(|l| l.strip_prefix("moe-host ")) {
        let kept = std::fs::create_dir_all(host_names()).and_then(|()| std::fs::write(host_names().join(name), host.trim()));
        if let Err(error) = kept {
            tracing::warn!(%error, name, "what a machine calls itself was not kept");
        }
    }
}

/// The `on` value that forces this machine.
pub const LOCAL: &str = "local";

const SSH_OPTIONS: &str = "-o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=15 -o ServerAliveCountMax=4";

pub type Hosts = BTreeMap<String, String>;

/// Where the list is.
pub fn hosts_path() -> PathBuf {
    crate::settings::data_dir().join(HOSTS_FILE)
}

/// The listed machines; none when the file does not exist.
pub fn hosts() -> Result<Hosts, String> {
    hosts_in(&hosts_path())
}

static KNOWN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The names of the listed machines as the task monitor read them last: memory only, for the UI thread.
pub fn known() -> Vec<String> {
    KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

pub fn set_known(names: Vec<String>) {
    *KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = names;
}

pub fn hosts_in(path: &Path) -> Result<Hosts, String> {
    match std::fs::read_to_string(path) {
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

/// The most slots a project may have on a host.
pub const MAX_SLOTS: usize = 8;

fn slots_key(project: &Path, host: &str) -> String {
    format!("env_slots:{host}:{}", crate::orchestra::project_key(project))
}

/// How many tasks and gates of `project` (its main checkout) run at once on `host`: the user's choice in Settings → Machines, else 1.
pub fn slots(project: &Path, host: &str) -> usize {
    crate::store::setting(&slots_key(project, host)).and_then(|v| v.parse().ok()).filter(|n| (1..=MAX_SLOTS).contains(n)).unwrap_or(1)
}

/// The user's choice; the runs already waiting there see it too.
pub fn set_slots(project: &Path, host: &str, n: usize) {
    let n = n.clamp(1, MAX_SLOTS);
    tracing::info!(project = %project.display(), host, n, "slots on a machine set");
    crate::store::set_setting("machine slots", &slots_key(project, host), &n.to_string());
    publish_slots(project, host);
}

/// Writes the count where every waiter reads it (a runner is a process of its own, with no settings).
pub(crate) fn publish_slots(project: &Path, host: &str) {
    let (q, n) = (crate::task_queue::Queue::named(&queue_name(host, project)), slots(project, host));
    if q.cap() != Some(n)
        && let Err(e) = q.set_cap(n)
    {
        tracing::warn!(error = %e, host, "could not write a machine's slot count");
    }
}

/// The folder of a project's `slot` (from 1) on the host, relative to the home there: one for the repository and all its worktrees, so its
/// build stays warm. The first slot's has no number.
fn remote_dir(top: &Path, slot: usize) -> String {
    let n = if slot > 1 { format!("-{slot}") } else { String::new() };
    format!(".cache/moe/tasks/{}{n}", super::slug(&super::main_repo(top)))
}

/// The queue of a project on a host: it has as many slots as the user gave it there ([`slots`]), each with its own folder.
pub fn queue_name(host: &str, top: &Path) -> String {
    format!("remote-{host}-{}", super::slug(&super::main_repo(top)))
}

/// How long a command goes on at the host with nobody following it, in seconds.
const GRACE: u32 = if cfg!(test) { 10 } else { 180 };
/// How long the script tries to reach a host that does not answer, in seconds, and how often.
const GIVES_UP: u32 = if cfg!(test) { 6 } else { 600 };
const AGAIN: u32 = if cfg!(test) { 1 } else { 5 };

/// The files of the run that is in the project's folder `dir` on the host: `pid`, `out`, `exit` once it is over, and `seen`, when somebody
/// followed it last.
fn run_dir(dir: &str) -> String {
    format!("d=\"$HOME\"/{}\n", quote(&dir.replace("/tasks/", "/runs/")))
}

/// Starts the command and leaves, in a login shell (its PATH has the toolchains): stop what is still there of the run before, which nobody
/// follows, check the pushed commit out, then the command in a process group of its own. Ignored files stay (`clean` without -x): the build
/// cache is there.
///
/// Cargo locks its build folder, and the host's configuration may name one for everything: a slot after the first has its own.
fn starts(dir: &str, slot: usize, sub: &Path, cmd: &str) -> String {
    let build_dir = if slot > 1 { format!("export CARGO_BUILD_BUILD_DIR=\"$HOME/.cargo/shared-build-{slot}\"\n") } else { String::new() };
    let sub = if sub.as_os_str().is_empty() { ".".into() } else { sub.display().to_string() };
    // `$1` is the folder of the run, and it is how the process is known from another that got its number.
    let job = format!(
        r##"( trap '' TERM
while sleep {AGAIN}; do
  [ $(($(date +%s) - $(cat "$1/seen"))) -gt {GRACE} ] || continue
  echo "# nobody followed this run: stopped"
  kill -TERM 0; sleep 1; echo gone >"$1/exit"; kill -KILL 0
done ) &
sh -c "$2"
echo $? >"$1/code" && mv "$1/code" "$1/exit"
kill -KILL 0"##
    );
    format!(
        r#"{run}{stop}rm -rf "$d" && mkdir -p "$d" && cd "$HOME"/{dir} && git checkout -q -f --detach refs/moe/run && git clean -ffdq && cd {sub} || exit 1
export CARGO_TERM_PROGRESS_WHEN=always CARGO_TERM_PROGRESS_WIDTH=120
{build_dir}date +%s >"$d/seen"
set -m
sh -c {job} moe-run "$d" {cmd} </dev/null >"$d/out" 2>&1 &
echo $! >"$d/pid""#,
        run = run_dir(dir),
        stop = STOPS,
        dir = quote(dir),
        sub = quote(&sub),
        job = quote(&job),
        cmd = quote(cmd),
    )
}

/// Stops the run of `$d`, if its process is still the one.
const STOPS: &str = r#"p=$(cat "$d/pid" 2>/dev/null) && case "$(ps -ww -o args= -p "$p" 2>/dev/null)" in
*"$d"*) kill -TERM -- "-$p"; sleep 1; kill -KILL -- "-$p" ;;
esac 2>/dev/null
"#;

/// What came out of the run after the first `$1` bytes, until its end. It leaves with 143 when its stdin closes.
const FOLLOWS: &str = r#"n=$1 p=$(cat "$d/pid")
exec 3<&0 2>/dev/null
set -m
{ cat <&3; kill -TERM $$; } >/dev/null &
w=$!
trap 'exit 143' TERM
trap 'kill -KILL -- "-$w"' EXIT
i=0
while [ -d "$d" ]; do
  [ $((i % 5)) -ne 0 ] || { date +%s >"$d/seen.$$" && mv "$d/seen.$$" "$d/seen"; }
  i=$((i + 1)) over=
  # Over, or killed with no time to say so.
  if [ -f "$d/exit" ] || ! kill -0 "$p" 2>/dev/null; then over=1; fi
  s=$(($(wc -c <"$d/out")))
  if [ "$s" -gt "$n" ]; then
    tail -c "+$((n + 1))" "$d/out" | head -c "$((s - n))"
    n=$s
  elif [ -n "$over" ]; then break
  else sleep 0.2
  fi
done"#;

/// The exit code of the run, `runs` while it has none, or `gone` when it left without one.
const ENDS: &str = r#"cat "$d/exit" 2>/dev/null || if kill -0 "$(cat "$d/pid")" 2>/dev/null; then echo runs; else cat "$d/exit" 2>/dev/null || echo gone; fi"#;

/// The whole run as one local shell script, for `/bin/sh -c` with its folder at `top` and stdin held open. `ssh` is the program (tests
/// give a script), `slot` the one the run holds there, from 1.
///
/// With `base` (a card gate, ADR 0134's amendment) the pushed commit gets one parent: a commit of the merge-base's tree, without its
/// history, so `HEAD^1` there is what the card started from. Without it, or when git finds no merge-base, there is no parent and
/// `HEAD^1` does not resolve. Both commits are made up for the run: in this repository no ref points at them, on the host only
/// `refs/moe/run` does (the next run replaces it), and nothing is ever pushed back from there.
// shortcut: submodules, Git LFS files and ignored files are not sent, and the host's login shell must read POSIX quotes; when a project
// needs them, a setup command per host.
pub fn script(ssh: &str, target: &str, top: &Path, sub: &Path, cmd: &str, base: Option<&str>, slot: usize) -> String {
    let dir = remote_dir(top, slot);
    let parent = base.map_or_else(String::new, |base| {
        format!(
            r#"if base=$(git merge-base {} HEAD </dev/null) && base=$(git commit-tree "$base^{{tree}}" -m "moe base" </dev/null); then parent="-p $base"; fi
"#,
            quote(base)
        )
    });
    let ssh = carrier(ssh, target);
    let run = run_dir(&dir);
    let there = |shell: &str, script: &str| quote(&format!("bash {shell} {}", quote(script)));
    // Git asks a program it does not know what it is; this one takes a host and a command.
    let variant = if id_of(target).is_some() { "GIT_SSH_VARIANT=simple " } else { "" };
    format!(
        r#"set -e
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 143' TERM INT HUP
cp "$(git rev-parse --git-path index)" "$tmp/index" 2>/dev/null || :
export GIT_AUTHOR_NAME=moe GIT_AUTHOR_EMAIL=moe@localhost GIT_COMMITTER_NAME=moe GIT_COMMITTER_EMAIL=moe@localhost
GIT_INDEX_FILE="$tmp/index" git add -A </dev/null
tree=$(GIT_INDEX_FILE="$tmp/index" git write-tree)
parent=
{parent}commit=$(git commit-tree "$tree" $parent -m "moe run_task" </dev/null)
there() {{ {ssh} {target} "$@"; }}
there {init} </dev/null
{variant}GIT_SSH_COMMAND={ssh_q} git push -q --no-verify --force {url} "${{commit}}:refs/moe/run" </dev/null
there {starts} </dev/null
stop() {{ trap '' TERM INT HUP; there {stops} </dev/null >/dev/null 2>&1; exit 143; }}
trap stop TERM INT HUP
set +e
: >"$tmp/out"
last=$(date +%s) fell=
while :; do
  n=$(($(wc -c <"$tmp/out")))
  {{ there {follows}" moe $n"; echo $? >"$tmp/left"; }} | tee -a "$tmp/out"
  left=$(cat "$tmp/left")
  # Nobody holds this script any more.
  [ "$left" != 143 ] || stop
  code=$(there {ends} </dev/null)
  case "$code" in
  '') [ $(($(date +%s) - last)) -lt {GIVES_UP} ] || {{ printf '\n# no answer: gave up\n'; exit 255; }} ;;
  gone) printf '\n# the run is gone from there, with no exit code\n'; exit 255 ;;
  runs) last=$(date +%s) ;;
  # What came last may still be there.
  *) [ "$left" = 0 ] && break; last=$(date +%s) ;;
  esac
  [ -n "$fell" ] || printf '\n# the line fell: following the run again\n'
  fell=1
  sleep {AGAIN}
done
set -e
trap 'exit 143' TERM INT HUP
[ "$code" = 0 ] || exit "$code""#,
        target = quote(target),
        init = quote(&format!("git init -q {}", quote(&dir))),
        ssh_q = quote(&ssh),
        url = quote(&format!("{target}:{dir}")),
        starts = there("-lc", &starts(&dir, slot, sub, cmd)),
        follows = there("-c", &format!("{run}{FOLLOWS}")),
        ends = there("-c", &format!("{run}{ENDS}")),
        stops = there("-c", &format!("{run}{STOPS}")),
    )
}

/// What runs here after [`script`] when the run ended well there (`set -e` stops before it otherwise): each of the task's `outputs`
/// (plain paths inside the project, checked when tasks.toml is read) comes back to the same place in the checkout at `top`, where the
/// script runs. They come from the folder of the `slot` the run held. Symbolic links are not copied.
pub fn fetch(ssh: &str, target: &str, top: &Path, slot: usize, outputs: &[String]) -> String {
    let dir = remote_dir(top, slot);
    let rsh = quote(&carrier(ssh, target));
    outputs
        .iter()
        .map(|path| {
            let parent = path.rsplit_once('/').map_or(".", |(p, _)| p);
            let from = quote(&format!("{target}:{dir}/{path}"));
            format!("\necho {}\nmkdir -p {parent}\nrsync -rtz -e {rsh} {from} {parent}/ </dev/null", quote(&format!("# fetching {path}")))
        })
        .collect()
}

/// `moe browser` for a run on a host with Moe's daemon: only that, at the end of its PATH, as here (`cargo_shim::for_runs`).
pub const MOE_THERE: &str = r#"d=$(command -v moe-daemon || echo "$HOME/.local/share/moe/bin/moe-daemon"); m="$HOME/.cache/moe/bin"
if [ -x "$d" ]; then
  [ -x "$m/moe" ] || { mkdir -p "$m" && printf '#!/bin/sh\n[ "$1" = browser ] || exit 2\nexec "%s" "$@"\n' "$d" >"$m/moe.$$" && chmod 755 "$m/moe.$$" && mv "$m/moe.$$" "$m/moe"; }
  export PATH="$PATH:$m"
fi
"#;

/// Where a run's tests leave their Views on the host, from its home.
pub fn views(run: &str) -> String {
    format!(".cache/moe/views/{run}")
}

/// Brings them here, and removes them there.
pub fn fetch_views(target: &str, run: &str, to: &Path) {
    let (ssh, there) = (ssh_program(), views(run));
    let rsh = carrier(&ssh, target);
    let line = format!("mkdir -p {to} && rsync -rtz -e {} {} {to}/ && {rsh} {} {}", quote(&rsh), quote(&format!("{target}:{there}/")), quote(target), quote(&format!("rm -rf {}", quote(&there))), to = quote(&to.display().to_string()));
    let done = std::process::Command::new("/bin/sh").arg("-c").arg(line).stdin(std::process::Stdio::null()).output();
    match done {
        Ok(o) if o.status.success() => {}
        Ok(o) => tracing::warn!(run, said = %String::from_utf8_lossy(&o.stderr).trim(), "the Views of a run did not come"),
        Err(e) => tracing::warn!(run, error = %e, "the Views of a run did not come"),
    }
}

// ---- testing a machine (card #917) -------------------------------------------------------------------------------------------

/// How long a test may take in all: past it the ssh is killed.
pub const PROBE_LIMIT: Duration = Duration::from_secs(30);

/// What a machine that answered has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    pub git: bool,
    pub cargo: bool,
    /// Free bytes in the home, where the code and the builds go; None when `df` did not say.
    pub free: Option<u64>,
}

/// Why a machine cannot be used, in the kinds the screen has words for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeError {
    /// It wants a password or does not know the key.
    Login,
    /// Its host key was never accepted on this computer.
    NewHost,
    /// Its host key is not the one this computer knows.
    HostChanged,
    /// The address has no machine.
    Address,
    Unreachable,
    TimedOut,
    /// It answered, but the check did not run there (no bash).
    Shell,
    /// The local ssh did not start.
    NoSsh(String),
    Other(String),
}

/// Connects once to `target` and asks what a task would find there ([`ask`]).
pub fn probe(ssh: &str, target: &str, limit: Duration) -> Result<Probe, ProbeError> {
    let check = r#"command -v git >/dev/null 2>&1 && echo moe-git
command -v cargo >/dev/null 2>&1 && echo moe-cargo
echo "moe-free $(df -Pk "$HOME" 2>/dev/null | awk 'END { print $4 }')""#;
    let out = ask(ssh, target, check, limit)?;
    let has = |word: &str| out.lines().any(|l| l == word);
    let free = out.lines().find_map(|l| l.strip_prefix("moe-free ")).and_then(|kb| kb.trim().parse::<u64>().ok()).map(|kb| kb.saturating_mul(1024));
    Ok(Probe { git: has("moe-git"), cargo: has("moe-cargo"), free })
}

/// Connects once to `target` as a task would (no password, a login shell), runs `check` there and returns what it printed; a greeting of
/// the shell may come first. It blocks for up to `limit` and only runs when the user asks. `ssh` is the program (tests give a script), and
/// `target` an address [`parse_hosts`] took: it goes after `--`, never as an option.
pub fn ask(ssh: &str, target: &str, check: &str, limit: Duration) -> Result<String, ProbeError> {
    // ControlPath=none: an open shared connection would answer for a login that no longer works.
    let mut child = Command::new(ssh)
        .args(SSH_OPTIONS.split(' '))
        .args(["-o", "ControlPath=none", "--", target, &format!("bash -lc {}", quote(&format!("echo moe-probe\n{check}")))])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ProbeError::NoSsh(e.to_string()))?;
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let end = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ProbeError::TimedOut);
            }
            Err(e) => return Err(ProbeError::NoSsh(e.to_string())),
        }
    };
    // A proxy command of the user's ssh configuration may keep the pipes open after ssh ended: never wait on them for long.
    let text = |rx: mpsc::Receiver<String>| rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    let (out, err) = (text(out), text(err));
    if out.lines().any(|l| l == "moe-probe") {
        return Ok(out);
    }
    // 255 is ssh's own failure; anything else is the remote command's.
    Err(if status.code() == Some(255) { why_not(&err) } else { ProbeError::Shell })
}

fn drain(pipe: Option<impl std::io::Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name("moe-ssh-read".into()).spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    rx
}

/// The kind of an ssh failure, from what it printed.
fn why_not(err: &str) -> ProbeError {
    let e = err.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| e.contains(w));
    if says(&["remote host identification has changed"]) {
        ProbeError::HostChanged
    } else if says(&["host key verification failed"]) {
        ProbeError::NewHost
    } else if says(&["permission denied", "too many authentication failures"]) {
        ProbeError::Login
    } else if says(&["could not resolve"]) {
        ProbeError::Address
    } else if says(&["timed out"]) {
        ProbeError::TimedOut
    } else if says(&["connection refused", "no route to host", "network is unreachable", "host is down"]) {
        ProbeError::Unreachable
    } else {
        ProbeError::Other(err.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("ssh").to_string())
    }
}
