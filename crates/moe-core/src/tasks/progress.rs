//! Reads a task's output as it streams and says how far it is (card #824): cargo's progress bar (`Building [==>  ] 120/300: moe-ui`,
//! printed when `CARGO_TERM_PROGRESS_WHEN=always`), `Compiling x`, libtest's `running N tests` and `test x ... ok`, nextest's
//! `Starting N tests` and `PASS [` lines. The runner feeds it every chunk; it keeps the lines for the log (cargo's bar redraws with
//! `\r`, which never reaches the log) and writes the state at most 8 times a second.

use super::Kind;
use super::record::Progress;

/// The fastest the progress is written (the #776 grid: 8 Hz).
pub const MIN_INTERVAL_MS: u64 = 125;

/// The parser of one run.
#[derive(Debug, Clone)]
pub struct Parser {
    kind: Kind,
    cargo: bool,
    clippy: bool,
    progress: Progress,
    /// Tests seen by libtest (`running N tests` adds up).
    tests_total: u64,
    tests_done: u64,
    /// nextest said how many it runs.
    nextest_total: Option<u64>,
    partial: String,
}

impl Parser {
    /// A parser for a task of `kind` running `cmd` (cargo commands get the bar; clippy is labelled so).
    pub fn new(kind: Kind, cmd: &str) -> Self {
        let cmds = super::shell::commands(cmd);
        let cargo = cmds.iter().any(|w| w.first().is_some_and(|p| super::shell::basename(p) == "cargo"));
        let clippy = cmds.iter().any(|w| w.first().is_some_and(|p| super::shell::basename(p) == "cargo") && super::cargo_subcommand(&w[1..]).as_deref() == Some("clippy"));
        let phase = match kind {
            Kind::Deploy => "Deploying",
            Kind::Migrate => "Migrating",
            Kind::Bundle => "Bundling",
            Kind::Lint if clippy => "Clippy",
            Kind::Lint => "Linting",
            Kind::Format => "Formatting",
            Kind::Typecheck => "Checking",
            Kind::Test | Kind::Bench if cargo => "Building",
            Kind::Test => "Testing",
            Kind::Bench => "Benchmarking",
            Kind::Build => "Building",
            Kind::Other => "Running",
        };
        Self { kind, cargo, clippy, progress: Progress { phase: phase.into(), ..Progress::default() }, tests_total: 0, tests_done: 0, nextest_total: None, partial: String::new() }
    }

    pub fn progress(&self) -> &Progress {
        &self.progress
    }

    /// Feeds a chunk of output (ANSI already stripped). Returns the complete lines for the log; the bar's redraws are not lines.
    pub fn feed(&mut self, chunk: &str) -> Vec<String> {
        let mut lines = Vec::new();
        self.partial.push_str(chunk);
        loop {
            let Some(i) = self.partial.find(['\n', '\r']) else { break };
            let piece: String = self.partial[..i].to_string();
            let sep = self.partial.as_bytes()[i];
            self.partial.drain(..=i);
            if sep == b'\r' {
                // A bar redraw (or the `\r\n` of a Windows line): read it, keep it only if it is a real line.
                if !self.read_bar(&piece) && !piece.trim().is_empty() {
                    self.read_line(&piece);
                    lines.push(piece);
                }
            } else {
                if self.read_bar(&piece) {
                    continue;
                }
                self.read_line(&piece);
                lines.push(piece);
            }
        }
        lines
    }

    /// The rest when the output ended without a newline.
    pub fn finish(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.partial);
        (!rest.trim().is_empty() && !self.read_bar(&rest)).then(|| {
            self.read_line(&rest);
            rest
        })
    }

    /// cargo's bar: `    Building [=======>    ] 120/300: moe-ui, moe-core(build)`. True when `s` was one.
    fn read_bar(&mut self, s: &str) -> bool {
        let t = s.trim();
        let Some((word, rest)) = t.split_once(' ') else { return false };
        if !matches!(word, "Building" | "Checking" | "Documenting") || !rest.trim_start().starts_with('[') {
            return false;
        }
        let Some(close) = rest.find(']') else { return false };
        let after = rest[close + 1..].trim();
        let (nums, items) = after.split_once(':').map_or((after, ""), |(a, b)| (a.trim(), b.trim()));
        let Some((d, tot)) = nums.split_once('/') else { return true };
        let (Ok(d), Ok(tot)) = (d.trim().parse::<u64>(), tot.trim().parse::<u64>()) else { return true };
        if self.testing() {
            return true;
        }
        self.progress.done = Some(d);
        self.progress.total = Some(tot);
        let first = items.split(',').next().map(|x| x.trim().split('(').next().unwrap_or("").trim().to_string()).filter(|x| !x.is_empty());
        if first.is_some() {
            self.progress.item = first;
        }
        true
    }

    fn testing(&self) -> bool {
        self.progress.phase == "Testing"
    }

    fn start_testing(&mut self) {
        if !self.testing() {
            self.progress = Progress { phase: "Testing".into(), item: None, done: Some(0), total: None };
        }
    }

    fn read_line(&mut self, s: &str) {
        let t = s.trim();
        if self.cargo && !self.testing() {
            if let Some(rest) = t.strip_prefix("Compiling ").or_else(|| t.strip_prefix("Checking ")) {
                if let Some(name) = rest.split_whitespace().next() {
                    self.progress.item = Some(name.to_string());
                }
                return;
            }
            if t.starts_with("Finished ") && !self.clippy && matches!(self.kind, Kind::Build | Kind::Typecheck) {
                self.progress.item = None;
                return;
            }
        }
        // libtest
        if let Some(n) = t.strip_prefix("running ").and_then(|r| r.strip_suffix(" tests").or_else(|| r.strip_suffix(" test"))).and_then(|n| n.trim().parse::<u64>().ok()) {
            if self.nextest_total.is_none() {
                self.start_testing();
                self.tests_total += n;
                self.progress.total = Some(self.tests_total);
                self.progress.done = Some(self.tests_done);
            }
            return;
        }
        if t.starts_with("test ") && !t.starts_with("test result:") && (t.ends_with(" ok") || t.ends_with(" FAILED") || t.ends_with(" ignored") || t.contains(" ... ignored")) && self.nextest_total.is_none() {
            self.tests_done += 1;
            self.progress.done = Some(self.tests_done);
            return;
        }
        // nextest
        if let Some(rest) = t.strip_prefix("Starting ") {
            if let Some(n) = rest.split_whitespace().next().and_then(|n| n.parse::<u64>().ok())
                && rest.contains(" test")
            {
                self.start_testing();
                self.nextest_total = Some(n);
                self.tests_done = 0;
                self.progress.total = Some(n);
                self.progress.done = Some(0);
            }
            return;
        }
        if self.nextest_total.is_some() {
            let first = t.split_whitespace().next().unwrap_or("");
            if matches!(first, "PASS" | "FAIL" | "SIGSEGV" | "SIGABRT" | "SIGBUS" | "SIGKILL" | "TIMEOUT" | "ABORT" | "LEAK-FAIL") && t[first.len()..].trim_start().starts_with('[') {
                self.tests_done += 1;
                // Newer nextest prints `( 9/18)` after the time: that is the count.
                let counter = t.split_once("] (").and_then(|(_, r)| r.split_once(')')).and_then(|(c, _)| c.split_once('/')).and_then(|(d, _)| d.trim().parse::<u64>().ok());
                if let Some(c) = counter {
                    self.tests_done = c;
                }
                self.progress.done = Some(self.tests_done.min(self.nextest_total.unwrap_or(u64::MAX)));
            }
        }
    }
}

/// Lets through at most one write per [`MIN_INTERVAL_MS`]; a change of phase always passes.
#[derive(Debug, Default)]
pub struct Throttle {
    last_ms: Option<u64>,
    last_phase: Option<String>,
}

impl Throttle {
    /// Whether progress `p` may be written at `now_ms`.
    pub fn pass(&mut self, p: &Progress, now_ms: u64) -> bool {
        let phase_changed = self.last_phase.as_deref() != Some(p.phase.as_str());
        if phase_changed || self.last_ms.is_none_or(|l| now_ms.saturating_sub(l) >= MIN_INTERVAL_MS) {
            self.last_ms = Some(now_ms);
            self.last_phase = Some(p.phase.clone());
            return true;
        }
        false
    }
}
