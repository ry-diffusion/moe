//! The staged gate plan (ADR 0093, card #714): the project's gate as named steps in groups, each step timed, the steps of a group
//! run together when the disk allows it.
//!
//! Behind `gate_steps_on = true` in the project's `.moe/worktree.toml` (default off: the single `gates` command, as before). The
//! plan is turned into ONE shell command, so the timeout, the process-group kill, the `# moe-gate` marker and the ADR 0088 gate
//! guard keep working unchanged. Each step prints `[moe-gate-step] <name> <secs> <exit>` when it ends; [`summary`] reads those
//! lines back into "clippy 7m · test 18m".

use std::fmt::Write as _;

/// Prefix of the line a step prints when it ends.
pub const STEP_MARK: &str = "[moe-gate-step]";

/// Appended to the result of a gate that ran only a subset of the suite (card #736, ADR 0105): its tree must not license skipping the
/// integrate gate (ADR 0094), so the "gates passed" line is written without the tree.
pub const PARTIAL_MARK: &str = "[moe-gate-partial]";

/// Whether the output of a gate run shows that `scripts/gate-card.sh` limited its tests to the crates the diff touches (`mode=subset`) or ran
/// nothing (`mode=none`). A script that leaves out only tests already proved says `mode=changed` (ADR 0155). Any other output, including
/// none at all, is a whole-suite gate.
pub fn was_partial(output: &str) -> bool {
    output.lines().any(|l| l.starts_with("[gate-card] phase=card ") && l.split_whitespace().any(|w| w == "mode=subset" || w == "mode=none"))
}

/// One step: `name`, the shell `cmd`, and `dir`, the target sub-directory it builds in when it runs beside others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub cmd: String,
    pub dir: Option<String>,
}

/// Groups run in order; the steps of a group may run together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatePlan {
    pub groups: Vec<Vec<Step>>,
    /// Run the steps of a group together. False runs them one after the other, all in the main target (the disk is tight).
    pub parallel: bool,
}

/// Parses `["name: cmd", "name@dir: cmd"]` groups. A step with `@dir` builds in `<target>/<dir>` while it runs beside others; at most
/// one step of a group may have no dir (it owns the main target: cargo locks a target dir per run).
pub fn parse(groups: &[Vec<String>]) -> Result<GatePlan, String> {
    let ident = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let mut out = Vec::new();
    let mut names = std::collections::HashSet::new();
    for g in groups {
        let mut steps = Vec::new();
        for raw in g {
            let (head, cmd) = raw.split_once(": ").ok_or_else(|| format!("step {raw:?} is not \"name: command\""))?;
            let (name, dir) = match head.split_once('@') {
                Some((n, d)) => (n, Some(d)),
                None => (head, None),
            };
            if !ident(name) || dir.is_some_and(|d| !ident(d)) || cmd.trim().is_empty() {
                return Err(format!("step {raw:?} has a bad name, dir or command"));
            }
            if !names.insert(name.to_string()) {
                return Err(format!("step name {name:?} is used twice"));
            }
            steps.push(Step { name: name.into(), cmd: cmd.trim().into(), dir: dir.map(String::from) });
        }
        if steps.is_empty() {
            return Err("a group has no steps".into());
        }
        if steps.iter().filter(|s| s.dir.is_none()).count() > 1 {
            return Err(format!("group {:?} has two steps in the main target; give all but one a @dir", steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>()));
        }
        out.push(steps);
    }
    if out.is_empty() {
        return Err("no steps".into());
    }
    Ok(GatePlan { groups: out, parallel: false })
}

/// Single-quotes `s` for sh.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

impl GatePlan {
    /// The order, for the card log and the result header: `clippy ‖ wasm ‖ linux → test → daemon → bins`.
    pub fn describe(&self) -> String {
        let sep = if self.parallel { " ‖ " } else { " + " };
        self.groups.iter().map(|g| g.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(sep)).collect::<Vec<_>>().join(" → ")
    }

    /// The whole plan as one single-line `sh` command (the gate marker is appended after it as a comment).
    pub fn script(&self) -> String {
        // `__s name dir cmd`: runs the command (in its own target sub-dir when asked) and prints how long it took.
        let mut s = String::from(
            "T=\"${CARGO_TARGET_DIR:-target}\"; L=\"$T/gate-logs\"; mkdir -p \"$L\"; \
             __s() { __t=$(date +%s); if [ -n \"$2\" ]; then CARGO_TARGET_DIR=\"$T/$2\" CARGO_BUILD_BUILD_DIR=\"$T/$2\" sh -c \"$3\"; else sh -c \"$3\"; fi; __r=$?; \
             echo \"[moe-gate-step] $1 $(( $(date +%s) - __t )) $__r\"; return $__r; }; ",
        );
        for (gi, group) in self.groups.iter().enumerate() {
            if self.parallel && group.len() > 1 {
                for (i, st) in group.iter().enumerate() {
                    let _ = write!(s, "__s {} {} {} > \"$L/{gi}-{i}.log\" 2>&1 & __p{i}=$!; ", quote(&st.name), quote(st.dir.as_deref().unwrap_or("")), quote(&st.cmd));
                }
                s.push_str("__f=0; ");
                for i in 0..group.len() {
                    let _ = write!(s, "__c=0; wait $__p{i} || __c=$?; [ $__f -ne 0 ] || __f=$__c; cat \"$L/{gi}-{i}.log\"; rm -f \"$L/{gi}-{i}.log\"; ");
                }
                s.push_str("[ $__f -eq 0 ] || exit $__f; ");
            } else {
                for st in group {
                    // Alone or one after the other: always the main target, so the warm cache is shared as before.
                    let _ = write!(s, "__s {} '' {} || exit $?; ", quote(&st.name), quote(&st.cmd));
                }
            }
        }
        s.push_str("true");
        s
    }
}

/// "clippy 7m · test 18m" from the step lines in a gate's output ("?" marks a failed step). Empty when there are none.
pub fn summary(out: &str) -> String {
    out.lines()
        .filter_map(|l| {
            let mut t = l.strip_prefix(STEP_MARK)?.split_whitespace();
            let (name, secs, code) = (t.next()?, t.next()?.parse::<u64>().ok()?, t.next()?);
            Some(format!("{name} {}{}", human(secs), if code == "0" { "" } else { " FAILED" }))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The steps that ended in a gate's output, each with whether it passed and its seconds.
pub fn ended(out: &str) -> Vec<(String, bool, i64)> {
    let one = |l: &str| {
        let mut t = l.strip_prefix(STEP_MARK)?.split_whitespace();
        Some((t.next()?.to_string(), t.next()?.parse().ok()?, t.next()? == "0"))
    };
    out.lines().filter_map(one).map(|(name, secs, ok)| (name, ok, secs)).collect()
}

fn human(secs: u64) -> String {
    if secs < 90 { format!("{secs}s") } else { format!("{}m", (secs + 30) / 60) }
}

/// Parallel steps need room for the extra target dirs: only when free disk is at least twice the gate estimate (ADR 0088 item 2).
pub fn parallel_allowed(free: Option<u64>, estimate: u64, min_free: u64) -> bool {
    super::gate_disk::admission(free, estimate, min_free, 1) == super::gate_disk::Admission::Go
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moe() -> Vec<Vec<String>> {
        let g = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
        vec![
            g(&["clippy: cargo clippy --workspace --all-targets --quiet -- -D warnings", "wasm@gate-wasm: cargo check --target wasm32-unknown-unknown -p moe-core --quiet", "linux@gate-linux: sh scripts/check-linux.sh"]),
            g(&["test: cargo test --workspace --quiet"]),
            g(&["daemon: cargo test -p moe-daemon --quiet"]),
            g(&["bins: cargo build --workspace --bins --quiet"]),
        ]
    }

    #[test]
    fn a_subset_gate_is_partial_and_everything_else_is_not() {
        assert!(was_partial("x\n[gate-card] phase=card mode=subset step=test  affected: moe-ui\n"));
        assert!(was_partial("[gate-card] phase=card mode=none step=test (only documentation changed) affected: all"));
        assert!(!was_partial("[gate-card] phase=card mode=full step=test (Cargo.lock is outside every crate) affected: all"));
        assert!(!was_partial("[gate-card] phase=integrate mode=full step=test (integrate gate: the whole suite) affected: all"));
        assert!(!was_partial("running 3 tests\n"), "a gate that never used the script is a whole-suite gate");
        assert!(!was_partial(""));
    }

    #[test]
    fn the_plan_shows_its_stages_and_their_order() {
        let mut p = parse(&moe()).unwrap();
        assert_eq!(p.describe(), "clippy + wasm + linux → test → daemon → bins");
        p.parallel = true;
        assert_eq!(p.describe(), "clippy ‖ wasm ‖ linux → test → daemon → bins");
        let s = p.script();
        let at = |needle: &str| s.find(needle).unwrap_or_else(|| panic!("{needle} missing in {s}"));
        // Order: the parallel group first, then test, daemon, bins.
        assert!(at("'clippy'") < at("'test'") && at("'test'") < at("'daemon'") && at("'daemon'") < at("'bins'"));
        // The parallel steps use their own target dirs; the one without a dir keeps the main target.
        assert!(s.contains("__s 'wasm' 'gate-wasm' ") && s.contains("__s 'linux' 'gate-linux' ") && s.contains("__s 'clippy' '' "));
        assert_eq!(s.matches(" & __p").count(), 3, "three steps start together");
        assert!(!s.contains('\n'), "one line, so the gate marker stays a trailing comment");
    }

    #[test]
    fn a_tight_disk_runs_every_step_in_turn_in_the_main_target() {
        let p = parse(&moe()).unwrap();
        let s = p.script();
        assert!(!s.contains(" & __p") && !s.contains("gate-wasm"), "{s}");
        assert_eq!(s.matches("|| exit $?;").count(), 6);
    }

    #[test]
    fn every_check_of_the_old_gate_is_still_in_the_plan() {
        let cmds: Vec<String> = parse(&moe()).unwrap().groups.concat().into_iter().map(|s| s.cmd).collect();
        for needle in ["cargo test --workspace", "cargo test -p moe-daemon", "cargo clippy --workspace --all-targets", "cargo check --target wasm32-unknown-unknown", "scripts/check-linux.sh", "cargo build --workspace --bins"] {
            assert!(cmds.iter().any(|c| c.contains(needle)), "{needle}");
        }
    }

    #[test]
    fn bad_plans_are_refused() {
        let one = |s: &str| vec![vec![s.to_string()]];
        assert!(parse(&one("no colon")).is_err());
        assert!(parse(&one("bad name: x")).is_err());
        assert!(parse(&[]).is_err());
        assert!(parse(&[vec!["a: x".into(), "a: y".into()]]).is_err(), "names are unique");
        assert!(parse(&[vec!["a: x".into(), "b: y".into()]]).is_err(), "two steps would fight for the main target");
        assert!(parse(&[vec!["a: x".into(), "b@d: y".into()]]).is_ok());
    }

    #[test]
    fn the_summary_reads_the_step_lines() {
        let out = "noise\n[moe-gate-step] clippy 420 0\n[moe-gate-step] wasm 45 0\n[moe-gate-step] test 1080 101\n";
        assert_eq!(summary(out), "clippy 7m · wasm 45s · test 18m FAILED");
        assert_eq!(summary("nothing"), "");
    }

    #[test]
    fn parallel_needs_twice_the_estimate_free() {
        let gb = 1u64 << 30;
        assert!(parallel_allowed(Some(20 * gb), 8 * gb, 6 * gb));
        assert!(!parallel_allowed(Some(15 * gb), 8 * gb, 6 * gb), "under 2x the estimate");
        assert!(!parallel_allowed(Some(10 * gb), 8 * gb, 6 * gb));
        assert!(parallel_allowed(None, 8 * gb, 6 * gb), "an unreadable disk never blocks");
    }

    #[cfg(unix)]
    #[test]
    fn the_script_runs_times_and_fails_like_the_old_chain() {
        let dir = std::env::temp_dir().join(format!("moe-plan-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let run = |groups: &[Vec<String>], parallel: bool| {
            let mut p = parse(groups).unwrap();
            p.parallel = parallel;
            let o = std::process::Command::new("sh").arg("-c").arg(format!("({}) 2>&1", p.script())).current_dir(&dir).env_remove("CARGO_TARGET_DIR").output().unwrap();
            (o.status.code(), String::from_utf8_lossy(&o.stdout).into_owned())
        };
        let g = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
        for parallel in [false, true] {
            let ok = run(&[g(&["a: echo one", "b@db: echo two"]), g(&["c: echo three"])], parallel);
            assert_eq!(ok.0, Some(0), "{}", ok.1);
            assert!(ok.1.contains("one") && ok.1.contains("two") && ok.1.contains("three"), "{}", ok.1);
            let names: Vec<_> = summary(&ok.1).split(" · ").map(|s| s.split(' ').next().unwrap_or("").to_string()).collect();
            assert_eq!(names, ["a", "b", "c"], "{}", ok.1);
            // A failing step fails the gate with its code, and the later groups do not run.
            let bad = run(&[g(&["a: echo one", "b@db: echo boom; exit 3"]), g(&["c: echo three"])], parallel);
            assert_eq!(bad.0, Some(3), "{}", bad.1);
            assert!(bad.1.contains("boom") && !bad.1.contains("three"), "{}", bad.1);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
