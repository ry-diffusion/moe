//! Declared tasks and `run_task` (card #824, ADR 0115): what a project's heavy or side-effecting commands are, which queue each goes
//! to, and how a shell line that runs one of them directly is recognised. Window-free and pure: the Host, the adapters and the shims
//! all read the same tables.
//!
//! - [`TasksFile`]: `.moe/tasks.toml` (`[[task]] name, cmd, queue?, confirm?`; top-level `enforce` and `defaults`).
//! - [`defaults_for`]: Moe's tasks for Rust and Node projects; [`effective`] merges them under the declared ones.
//! - [`Kind`] and [`classify`]: the one table that tells a lint from a build, a test or a deploy; the queue is the kind.
//! - [`LIGHT`] and [`is_light`]: commands that are never refused (git, ls, rg, cargo fmt, cargo metadata...).
//! - [`find_direct`]: the first command of a shell line that matches a task, with the refusal text ([`refusal`]).

pub mod by_hand;
pub mod card;
pub mod load;
pub mod progress;
pub mod record;
pub mod shell;
pub mod summary;
pub mod view;

use serde::{Deserialize, Serialize};

/// Where a project declares its tasks, relative to its root.
pub const TASKS_FILE: &str = ".moe/tasks.toml";

/// The placeholder a template's arguments go in.
pub const ARGS: &str = "${args}";

/// One declared task: `run_task {name, args}` runs `cmd` with `${args}` replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskDef {
    pub name: String,
    pub cmd: String,
    /// The queue (lint, build, test, deploy...); unset: classified from `cmd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue: Option<String>,
    /// The user must approve every run (deploys are confirmed by default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<bool>,
    /// The machine it runs on, by its name in the user's `task-hosts.toml` (ADR 0124); unset, or a name the user has not listed: here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// A task of the same project that runs first, with the same args and wherever that one goes; this one then starts with
    /// `MOE_PREBUILT=1` (ADR 0150).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<String>,
    /// Files and folders that come back from another machine after a run that ended well, relative to the checkout (ADR 0150).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
}

impl TaskDef {
    pub fn new(name: &str, cmd: &str) -> Self {
        Self { name: name.into(), cmd: cmd.into(), queue: None, confirm: None, on: None, needs: None, outputs: Vec::new() }
    }

    /// The kind of this task: the declared queue when it names one, else the classification of the command.
    pub fn kind(&self) -> Kind {
        self.queue.as_deref().and_then(Kind::parse).unwrap_or_else(|| classify(&self.cmd))
    }

    /// The command with `args` in place of `${args}` (a template without it takes no arguments).
    pub fn render(&self, args: &str) -> String {
        let args = args.trim();
        let line = if self.cmd.contains(ARGS) { self.cmd.replace(ARGS, args) } else { self.cmd.clone() };
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The command with `args` already split into plain words ([`shell::plain_words`]): each word goes in quoted again, so a quoted
    /// `-E 'test(a) | test(b)'` stays one word and nothing in the args can add a command.
    pub fn render_words(&self, args: &[String]) -> String {
        let tidy = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some((head, tail)) = self.cmd.split_once(ARGS) else { return tidy(&self.cmd) };
        [tidy(head), shell::join(args), tidy(&tail.replace(ARGS, ""))].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// Whether the user must approve each run.
    pub fn needs_confirm(&self) -> bool {
        self.confirm.unwrap_or(self.kind() == Kind::Deploy)
    }
}

/// `.moe/tasks.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TasksFile {
    /// `false` turns the refusal of direct runs off for this project (`run_task` still works).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enforce: Option<bool>,
    /// `false` drops Moe's default tasks for Rust and Node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defaults: Option<bool>,
    #[serde(default, rename = "task")]
    pub tasks: Vec<TaskDef>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TasksError {
    #[error("{file}: {message}")]
    Parse { file: String, message: String },
    #[error("{file}: task {index} has no name or no cmd")]
    Incomplete { file: String, index: usize },
    #[error("{file}: task name {name:?} must be letters, digits, '_', '-' or '.'")]
    BadName { file: String, name: String },
    #[error("{file}: output {path:?} must be a path inside the project (letters, digits, '_', '-', '.' and '/'; no '..')")]
    BadOutput { file: String, path: String },
}

impl TasksFile {
    /// Parses the text of a tasks file.
    pub fn parse(text: &str) -> Result<Self, TasksError> {
        let file: Self = toml::from_str(text).map_err(|e| TasksError::Parse { file: TASKS_FILE.into(), message: e.message().to_string() })?;
        for (i, t) in file.tasks.iter().enumerate() {
            if t.name.trim().is_empty() || t.cmd.trim().is_empty() {
                return Err(TasksError::Incomplete { file: TASKS_FILE.into(), index: i + 1 });
            }
            if !t.name.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)) {
                return Err(TasksError::BadName { file: TASKS_FILE.into(), name: t.name.clone() });
            }
            if let Some(path) = t.outputs.iter().find(|p| !inside_project(p)) {
                return Err(TasksError::BadOutput { file: TASKS_FILE.into(), path: path.clone() });
            }
        }
        Ok(file)
    }
}

/// Whether `path` is a plain relative path that stays inside the project. The characters are few because it is also read by the
/// other machine's shell.
fn inside_project(path: &str) -> bool {
    !path.starts_with('-') && path.chars().all(|c| c.is_ascii_alphanumeric() || "_-./".contains(c)) && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// What a project looks like, for the default tasks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Project {
    pub cargo: bool,
    /// A `package.json`; with the runner its lockfile names.
    pub node: Option<NodeRunner>,
    /// It has Playwright's tests.
    pub playwright: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeRunner {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl NodeRunner {
    pub const fn program(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }
}

/// Moe's tasks for a project that does not declare its own (or keeps `defaults`): cargo build, check, clippy, test, nextest; npm
/// (pnpm, yarn, bun) build, test, lint. With both, the Node ones are named `npm_build`... With Playwright, its tests on Moe's browser,
/// where each one is a View.
pub fn defaults_for(p: Project) -> Vec<TaskDef> {
    let mut v = Vec::new();
    if p.cargo {
        for (name, cmd) in [("build", "cargo build ${args}"), ("check", "cargo check ${args}"), ("clippy", "cargo clippy ${args}"), ("test", "cargo test ${args}"), ("nextest", "cargo nextest run ${args}")] {
            v.push(TaskDef::new(name, cmd));
        }
    }
    if let Some(r) = p.node {
        let prog = r.program();
        let prefix = if p.cargo { format!("{prog}_") } else { String::new() };
        for (name, sub) in [("build", "run build"), ("test", "test"), ("lint", "run lint")] {
            v.push(TaskDef::new(&format!("{prefix}{name}"), &format!("{prog} {sub} {ARGS}")));
        }
        // `npm run test` is `npm test`: refused under the same name.
        v.push(TaskDef::new(&format!("{prefix}test"), &format!("{prog} run test {ARGS}")));
    }
    if p.playwright {
        v.push(TaskDef::new("playwright", "moe browser test ${args}"));
    }
    v
}

/// The tasks of a project: the declared ones, then the defaults whose name or command no declared task took.
pub fn effective(file: Option<&TasksFile>, project: Project) -> Vec<TaskDef> {
    let declared = file.map_or_else(Vec::new, |f| f.tasks.clone());
    let mut out = declared.clone();
    if file.and_then(|f| f.defaults) != Some(false) {
        for d in defaults_for(project) {
            if !declared.iter().any(|t| t.name == d.name || t.cmd == d.cmd) {
                out.push(d);
            }
        }
    }
    out
}

/// The tasks' names, deduplicated in order (aliases share a name).
pub fn names(tasks: &[TaskDef]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for t in tasks {
        if !v.contains(&t.name) {
            v.push(t.name.clone());
        }
    }
    v
}

/// The short list the model reads (worker prompt, the note when tasks.toml changes): `name: cmd [queue]`, one per line.
pub fn listing(tasks: &[TaskDef]) -> String {
    let mut seen = Vec::new();
    tasks
        .iter()
        .filter(|t| {
            let new = !seen.contains(&t.name);
            seen.push(t.name.clone());
            new
        })
        .map(|t| format!("- {}: `{}` [{}{}{}]", t.name, t.cmd, t.kind().queue(), t.on.as_ref().map_or_else(String::new, |h| format!(", on {h}")), if t.needs_confirm() { ", needs approval" } else { "" }))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---- kinds and queues --------------------------------------------------------------------------------------------------

/// What a task is; each kind has its own queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Lint,
    Format,
    Typecheck,
    Build,
    Test,
    Bench,
    Bundle,
    Migrate,
    Deploy,
    Other,
}

impl Kind {
    pub const ALL: [Self; 10] = [Self::Build, Self::Test, Self::Lint, Self::Format, Self::Typecheck, Self::Bench, Self::Bundle, Self::Migrate, Self::Deploy, Self::Other];

    /// The queue's name (also the `queue` value of a declaration).
    pub const fn queue(self) -> &'static str {
        match self {
            Self::Lint => "lint",
            Self::Format => "format",
            Self::Typecheck => "typecheck",
            Self::Build => "build",
            Self::Test => "test",
            Self::Bench => "bench",
            Self::Bundle => "bundle",
            Self::Migrate => "migrate",
            Self::Deploy => "deploy",
            Self::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        Some(match s.as_str() {
            "lint" | "clippy" => Self::Lint,
            "format" | "fmt" => Self::Format,
            "typecheck" | "check" | "types" => Self::Typecheck,
            "build" => Self::Build,
            "test" | "tests" => Self::Test,
            "bench" => Self::Bench,
            "bundle" | "package" => Self::Bundle,
            "migrate" | "migration" | "migrations" => Self::Migrate,
            "deploy" => Self::Deploy,
            "other" => Self::Other,
            _ => return None,
        })
    }

    /// How many tasks of this kind run at once by default. Deploy and migrations are one per project (the queue is per project);
    /// build and test also wait for a slot of the machine's heavy queue (ADR 0114), so theirs can be wider.
    pub const fn default_cap(self) -> usize {
        match self {
            Self::Lint | Self::Format | Self::Other => 4,
            Self::Typecheck | Self::Build | Self::Test => 3,
            Self::Bench | Self::Bundle | Self::Migrate | Self::Deploy => 1,
        }
    }

    /// One queue per project (never two deploys of a project at once) instead of one per machine.
    pub const fn per_project(self) -> bool {
        matches!(self, Self::Deploy | Self::Migrate)
    }

    /// Takes a slot of the machine-wide heavy queue too (ADR 0114): it compiles or runs test processes.
    pub const fn heavy(self) -> bool {
        matches!(self, Self::Typecheck | Self::Build | Self::Test | Self::Bench | Self::Bundle)
    }

    /// The order the board and the composer list the queues in.
    pub fn rank(self) -> usize {
        Self::ALL.iter().position(|k| *k == self).unwrap_or(usize::MAX)
    }
}

/// Words that name a kind when they appear in a command (a script name, a make target): the first table that matches wins, so a
/// "deploy-test" is a deploy.
const KIND_WORDS: &[(Kind, &[&str])] = &[
    (Kind::Deploy, &["deploy", "publish", "rollout", "terraform apply", "kubectl apply", "helm upgrade", "wrangler deploy", "fly deploy", "vercel"]),
    (Kind::Migrate, &["migrate", "migration", "db:push", "db push"]),
    (Kind::Bundle, &["bundle", "notarize", "dmg"]),
    (Kind::Bench, &["bench"]),
    (Kind::Test, &["nextest", "test", "spec", "jest", "vitest", "pytest", "mocha", "playwright", "cypress", "e2e"]),
    (Kind::Format, &["fmt", "format", "prettier"]),
    (Kind::Lint, &["clippy", "lint", "eslint", "biome", "ruff", "stylelint", "credo", "golangci"]),
    (Kind::Typecheck, &["typecheck", "type-check", "tsc", "mypy", "pyright", "check"]),
    (Kind::Build, &["build", "compile", "make", "webpack", "vite", "rollup", "esbuild"]),
];

/// The kind of a command line (the `run_task` queue when the declaration names none). Cargo subcommands are read exactly; anything
/// else by the words of [`KIND_WORDS`], first table first. Unknown: [`Kind::Other`].
pub fn classify(cmd: &str) -> Kind {
    let cmds = shell::commands(&cmd.replace(ARGS, ""));
    let mut best: Option<Kind> = None;
    for words in &cmds {
        let k = classify_words(words);
        // The most consequential command of a chain decides (a "build && deploy" is a deploy).
        if k != Kind::Other && best.is_none_or(|b| severity(k) > severity(b)) {
            best = Some(k);
        }
    }
    best.unwrap_or(Kind::Other)
}

fn severity(k: Kind) -> usize {
    match k {
        Kind::Deploy => 9,
        Kind::Migrate => 8,
        Kind::Bundle => 7,
        Kind::Bench => 6,
        Kind::Test => 5,
        Kind::Build => 4,
        Kind::Typecheck => 3,
        Kind::Lint => 2,
        Kind::Format => 1,
        Kind::Other => 0,
    }
}

fn classify_words(words: &[String]) -> Kind {
    let Some(prog) = words.first().map(|w| shell::basename(w)) else { return Kind::Other };
    if prog == "cargo" {
        let sub = cargo_subcommand(&words[1..]);
        return match sub.as_deref() {
            Some("build" | "b" | "doc" | "d" | "install") => Kind::Build,
            Some("check" | "c") => Kind::Typecheck,
            Some("clippy") => Kind::Lint,
            Some("test" | "t" | "nextest" | "miri") => Kind::Test,
            Some("bench") => Kind::Bench,
            Some("fmt") if words.iter().any(|w| w == "--check") => Kind::Format,
            Some("publish") => Kind::Deploy,
            Some("bundle" | "packager" | "dist") => Kind::Bundle,
            _ => Kind::Other,
        };
    }
    let text = words.iter().map(|w| shell::basename(w).to_ascii_lowercase()).collect::<Vec<_>>().join(" ");
    for (kind, list) in KIND_WORDS {
        if list.iter().any(|w| contains_word(&text, w)) {
            return *kind;
        }
    }
    Kind::Other
}

/// `needle` in `hay` at word edges (`test` in `npm run test:unit` and `unit-test`, not in `attestation`).
fn contains_word(hay: &str, needle: &str) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
    let mut from = 0;
    while let Some(i) = hay[from..].find(needle) {
        let s = from + i;
        let e = s + needle.len();
        if edge(hay[..s].chars().next_back()) && edge(hay[e..].chars().next()) {
            return true;
        }
        from = s + 1;
        if from >= hay.len() {
            break;
        }
    }
    false
}

/// Cargo global options that take a value (the value is not the subcommand).
const CARGO_WITH_VALUE: &[&str] = &["-Z", "-C", "--config", "--color", "--manifest-path"];

/// The subcommand of cargo's arguments (`+toolchain` and global options skipped).
pub fn cargo_subcommand(args: &[String]) -> Option<String> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a.starts_with('+') {
            continue;
        }
        if CARGO_WITH_VALUE.contains(&a.as_str()) {
            it.next();
            continue;
        }
        if a.starts_with('-') {
            continue;
        }
        return Some(a.clone());
    }
    None
}

// ---- light commands -------------------------------------------------------------------------------------------------------

/// Commands that are never refused, whatever a template says: reading, searching, git, and the cargo/npm subcommands that build
/// nothing. `(program, None)` is the whole program; `(program, Some(sub))` one subcommand. The one list (card #824 mitigation).
pub const LIGHT: &[(&str, Option<&str>)] = &[
    ("git", None),
    ("gh", None),
    ("ls", None),
    ("rg", None),
    ("grep", None),
    ("cat", None),
    ("head", None),
    ("tail", None),
    ("find", None),
    ("fd", None),
    ("echo", None),
    ("printf", None),
    ("pwd", None),
    ("cd", None),
    ("wc", None),
    ("sed", None),
    ("awk", None),
    ("jq", None),
    ("diff", None),
    ("which", None),
    ("cargo", Some("fmt")),
    ("cargo", Some("metadata")),
    ("cargo", Some("tree")),
    ("cargo", Some("search")),
    ("cargo", Some("locate-project")),
    ("cargo", Some("pkgid")),
    ("cargo", Some("version")),
    ("cargo", Some("--version")),
    ("cargo", Some("-V")),
    ("npm", Some("view")),
    ("npm", Some("ls")),
    ("npm", Some("outdated")),
    ("npm", Some("--version")),
    ("node", Some("--version")),
];

/// Whether a simple command is light (never refused).
pub fn is_light(words: &[String]) -> bool {
    let Some(prog) = words.first().map(|w| shell::basename(w)) else { return true };
    let sub = if prog == "cargo" { cargo_subcommand(&words[1..]).or_else(|| words.get(1).cloned()) } else { words.get(1).cloned() };
    LIGHT.iter().any(|(p, s)| *p == prog && s.is_none_or(|s| sub.as_deref() == Some(s)))
}

// ---- matching a shell line against the templates ---------------------------------------------------------------------------

/// A command of a shell line that is a declared task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectRun {
    /// The command as the line ran it (one simple command, quoted back).
    pub command: String,
    pub task: String,
    /// What `${args}` took.
    pub args: String,
}

/// The first simple command of `line` that runs a task of `tasks` directly; light commands never match.
pub fn find_direct(line: &str, tasks: &[TaskDef]) -> Option<DirectRun> {
    shell::commands(line).into_iter().filter(|w| !is_light(w)).find_map(|words| {
        tasks
            .iter()
            .filter_map(|t| match_template(&t.cmd, &words).map(|args| (t, args)))
            // The most specific template wins (`cargo nextest run` over a looser one).
            .max_by_key(|(t, _)| template_words(&t.cmd).0.len() + template_words(&t.cmd).1.len())
            .map(|(t, args)| DirectRun { command: shell::join(&words), task: t.name.clone(), args })
    })
}

/// A template's fixed words before and after `${args}`, and whether it takes arguments.
fn template_words(cmd: &str) -> (Vec<String>, Vec<String>, bool) {
    let takes = cmd.contains(ARGS);
    let marker = "\u{1}ARGS\u{1}";
    let cmds = shell::commands(&cmd.replace(ARGS, marker));
    let words = cmds.into_iter().next().unwrap_or_default();
    match words.iter().position(|w| w.contains(marker)) {
        Some(i) => (words[..i].to_vec(), words[i + 1..].to_vec(), takes),
        None => (words, vec![], takes),
    }
}

/// The arguments `words` gives a template, or None when it is not that task. The program is compared by its last path component
/// (`/usr/bin/cargo` is `cargo`), and cargo's `+toolchain` is ignored.
pub fn match_template(template: &str, words: &[String]) -> Option<String> {
    let (pre, post, takes) = template_words(template);
    if pre.is_empty() {
        return None;
    }
    let words: Vec<String> = words.iter().enumerate().filter(|(i, w)| !(*i == 1 && w.starts_with('+'))).map(|(_, w)| w.clone()).collect();
    if words.len() < pre.len() + post.len() {
        return None;
    }
    let same = |a: &str, b: &str, first: bool| if first { shell::basename(a) == shell::basename(b) } else { a == b };
    if !pre.iter().zip(&words).enumerate().all(|(i, (t, w))| same(t, w, i == 0)) {
        return None;
    }
    let rest = &words[pre.len()..];
    if !rest.ends_with(&post) {
        return None;
    }
    let args = &rest[..rest.len() - post.len()];
    if !takes && !args.is_empty() {
        return None;
    }
    Some(shell::join(args))
}

/// The refusal a direct run gets (exact text: the adapters, the shim and the tests use it).
pub fn refusal(d: &DirectRun) -> String {
    let args = if d.args.is_empty() { String::new() } else { format!(", args: \"{}\"", d.args.replace('\\', "\\\\").replace('"', "\\\"")) };
    format!("DO NOT RUN `{}` directly anymore. Use run_task {{name: \"{}\"{args}}}", d.command, d.task)
}

#[cfg(test)]
mod tests;
