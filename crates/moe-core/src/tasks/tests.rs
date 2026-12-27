use moe_i18n::{I18n, Lang};

use super::progress::{Parser, Throttle};
use super::record::{Progress, Record, State, Why, duration, gb, queued_message, state_message, summary_text, why_text};
use super::*;

fn w(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

fn rust() -> Vec<TaskDef> {
    defaults_for(Project { cargo: true, node: None, ..Project::default() })
}

// ---- tasks.toml and the defaults ------------------------------------------------------------------------------------------

#[test]
fn tasks_toml_parses_with_optional_queue_and_flags() {
    let f = TasksFile::parse("enforce = false\n[[task]]\nname = \"test_This\"\ncmd = \"cargo test ${args}\"\n\n[[task]]\nname = \"ship\"\ncmd = \"./scripts/ship.sh ${args}\"\nqueue = \"deploy\"\n").unwrap();
    assert_eq!(f.enforce, Some(false));
    assert_eq!(f.tasks.len(), 2);
    assert_eq!(f.tasks[0].kind(), Kind::Test);
    assert_eq!(f.tasks[1].kind(), Kind::Deploy);
    assert!(f.tasks[1].needs_confirm(), "a deploy is confirmed unless it says otherwise");
    assert!(!f.tasks[0].needs_confirm());
    assert_eq!(f.tasks[0].render("-p x"), "cargo test -p x");
    assert_eq!(f.tasks[0].render(""), "cargo test");
    assert!(matches!(TasksFile::parse("[[task]]\nname = \"a b\"\ncmd = \"x\""), Err(TasksError::BadName { .. })));
    assert!(matches!(TasksFile::parse("[[task]]\nname = \"a\"\ncmd = \"\""), Err(TasksError::Incomplete { index: 1, .. })));
    assert!(matches!(TasksFile::parse("[[task]\n"), Err(TasksError::Parse { .. })));
}

#[test]
fn defaults_cover_rust_and_node_and_a_declaration_overrides_them() {
    let names = |v: &[TaskDef]| super::names(v);
    assert_eq!(names(&rust()), ["build", "check", "clippy", "test", "nextest"]);
    let node = defaults_for(Project { cargo: false, node: Some(NodeRunner::Pnpm), ..Project::default() });
    assert_eq!(names(&node), ["build", "test", "lint"]);
    assert_eq!(node[0].cmd, "pnpm run build ${args}");
    let browser = defaults_for(Project { playwright: true, ..Project::default() });
    assert_eq!((names(&browser), browser[0].kind(), browser[0].render("a.spec.ts")), (vec!["playwright".into()], Kind::Test, "moe browser test a.spec.ts".into()));
    let both = defaults_for(Project { cargo: true, node: Some(NodeRunner::Npm), ..Project::default() });
    assert!(names(&both).contains(&"npm_build".to_string()));
    let file = TasksFile::parse("[[task]]\nname = \"test\"\ncmd = \"cargo nextest run --workspace ${args}\"\n").unwrap();
    let eff = effective(Some(&file), Project { cargo: true, node: None, ..Project::default() });
    assert_eq!(eff.iter().filter(|t| t.name == "test").count(), 1, "the declared test replaces Moe's");
    assert_eq!(eff[0].cmd, "cargo nextest run --workspace ${args}");
    let off = TasksFile { defaults: Some(false), ..file };
    assert_eq!(effective(Some(&off), Project { cargo: true, node: None, ..Project::default() }).len(), 1);
    assert!(listing(&eff).contains("- test: `cargo nextest run --workspace ${args}` [test]"), "{}", listing(&eff));
}

// ---- the classification table --------------------------------------------------------------------------------------------

#[test]
fn every_kind_has_its_queue_from_one_table() {
    for (cmd, kind) in [
        ("cargo build --release", Kind::Build),
        ("cargo +nightly test -p x", Kind::Test),
        ("cargo nextest run", Kind::Test),
        ("cargo clippy -- -D warnings", Kind::Lint),
        ("cargo check", Kind::Typecheck),
        ("cargo fmt --check", Kind::Format),
        ("cargo bench", Kind::Bench),
        ("cargo publish", Kind::Deploy),
        ("npm run lint", Kind::Lint),
        ("pnpm run test:unit", Kind::Test),
        ("npx tsc --noEmit", Kind::Typecheck),
        ("npx prettier --check .", Kind::Format),
        ("./bundle.sh", Kind::Bundle),
        ("npm run deploy", Kind::Deploy),
        ("wrangler deploy --env servidor-a", Kind::Deploy),
        ("sqlx migrate run", Kind::Migrate),
        ("make build", Kind::Build),
        ("cargo build && ./scripts/deploy.sh", Kind::Deploy),
        ("echo hi", Kind::Other),
    ] {
        assert_eq!(classify(cmd), kind, "{cmd}");
    }
    assert_eq!(Kind::Deploy.default_cap(), 1);
    assert!(Kind::Deploy.per_project() && !Kind::Build.per_project());
    assert!(Kind::Build.heavy() && Kind::Test.heavy() && !Kind::Lint.heavy() && !Kind::Deploy.heavy());
    for k in Kind::ALL {
        assert_eq!(Kind::parse(k.queue()), Some(k));
    }
}

#[test]
fn light_commands_stay_free() {
    for cmd in ["git status", "ls -la", "rg foo", "cargo fmt", "cargo metadata --format-version 1", "cargo tree", "cargo --version", "npm view x"] {
        assert!(is_light(&w(cmd)), "{cmd}");
        assert_eq!(find_direct(cmd, &rust()), None, "{cmd}");
    }
    for cmd in ["cargo build", "cargo test", "cargo fmt --check -- x"] {
        assert!(!is_light(&w(cmd)) || cmd.starts_with("cargo fmt"), "{cmd}");
    }
}

// ---- matching a shell line ---------------------------------------------------------------------------------------------

#[test]
fn a_direct_run_is_refused_with_the_exact_message() {
    let tasks = vec![TaskDef::new("test_This", "cargo test ${args}")];
    let d = find_direct("cargo test -p x", &tasks).unwrap();
    assert_eq!(d, DirectRun { command: "cargo test -p x".into(), task: "test_This".into(), args: "-p x".into() });
    assert_eq!(refusal(&d), "DO NOT RUN `cargo test -p x` directly anymore. Use run_task {name: \"test_This\", args: \"-p x\"}");
    let bare = find_direct("cargo test", &tasks).unwrap();
    assert_eq!(refusal(&bare), "DO NOT RUN `cargo test` directly anymore. Use run_task {name: \"test_This\"}");
}

#[test]
fn chains_pipes_subshells_and_env_prefixes_are_seen() {
    let t = rust();
    for (line, task, args) in [
        ("git add -A && cargo test -p moe-core", "test", "-p moe-core"),
        ("cd crates/x; cargo build", "build", ""),
        ("cargo clippy 2>&1 | tail -20", "clippy", ""),
        ("(cd x && CARGO_INCREMENTAL=0 cargo nextest run -p a -E 'test(b c)')", "nextest", "-p a -E 'test(b c)'"),
        ("env FOO=1 cargo check", "check", ""),
        ("sh -c 'cargo +stable test --lib'", "test", "--lib"),
        ("echo $(cargo build 2>&1)", "build", ""),
        ("/Users/x/.cargo/bin/cargo build -j2", "build", "-j2"),
        ("timeout 600 cargo test", "test", ""),
    ] {
        let d = find_direct(line, &t).unwrap_or_else(|| panic!("not refused: {line}"));
        assert_eq!((d.task.as_str(), d.args.as_str()), (task, args), "{line}");
    }
    for line in ["git log | head", "cargo fmt && git diff", "echo 'cargo test'", "grep -r 'cargo build' .", "cargo run --bin x", "rustc --version"] {
        assert_eq!(find_direct(line, &t), None, "{line} runs free");
    }
}

#[test]
fn the_most_specific_template_wins_and_fixed_tails_must_match() {
    let tasks = vec![TaskDef::new("any", "cargo ${args}"), TaskDef::new("nt", "cargo nextest run ${args}"), TaskDef::new("tail", "npm run e2e ${args} -- --ci"), TaskDef::new("exact", "./bundle.sh")];
    assert_eq!(find_direct("cargo nextest run -p a", &tasks).unwrap().task, "nt");
    assert_eq!(find_direct("npm run e2e spec/a -- --ci", &tasks).unwrap().args, "spec/a");
    assert_eq!(find_direct("npm run e2e spec/a", &tasks), None, "the fixed tail is part of the task");
    assert_eq!(find_direct("bash ./bundle.sh", &tasks), None, "`bash x` runs bash, not x");
    assert_eq!(find_direct("./bundle.sh", &tasks).unwrap().task, "exact");
    assert_eq!(find_direct("./bundle.sh --release", &tasks), None, "a template without ${{args}} takes none");
}

#[test]
fn node_aliases_share_the_name() {
    let t = defaults_for(Project { cargo: false, node: Some(NodeRunner::Npm), ..Project::default() });
    assert_eq!(find_direct("npm test -- --watch=false", &t).unwrap().task, "test");
    assert_eq!(find_direct("npm run test", &t).unwrap().task, "test");
    assert_eq!(find_direct("npm run lint", &t).unwrap().task, "lint");
    assert_eq!(find_direct("npm install", &t), None);
}

// ---- cargo progress, read from recorded output ---------------------------------------------------------------------------

fn run(kind: Kind, cmd: &str, fixture: &str) -> (Vec<Progress>, Vec<String>) {
    let mut p = Parser::new(kind, cmd);
    let mut seen = vec![];
    let mut lines = vec![];
    let clean = crate::ansi::strip_ansi(fixture);
    // Fed in small pieces, as a pipe delivers them.
    for chunk in clean.as_bytes().chunks(7) {
        lines.extend(p.feed(&String::from_utf8_lossy(chunk)));
        if seen.last() != Some(p.progress()) {
            seen.push(p.progress().clone());
        }
    }
    lines.extend(p.finish());
    (seen, lines)
}

#[test]
fn the_cargo_bar_becomes_building_crate_n_of_m() {
    let (seen, lines) = run(Kind::Build, "cargo build", include_str!("fixtures/cargo_build.txt"));
    let shown: Vec<String> = seen.iter().map(Progress::line).collect();
    assert!(shown.contains(&"Building crate-a… 120/300".to_string()), "{shown:?}");
    assert!(shown.contains(&"Building crate-a… 299/300".to_string()), "{shown:?}");
    assert!(seen.iter().any(|p| p.fraction().is_some_and(|f| (f - 0.4).abs() < 0.01)));
    assert!(lines.iter().all(|l| !l.contains('[') || !l.contains("Building [")), "bar redraws never reach the log: {lines:?}");
    assert!(lines.iter().any(|l| l.contains("Compiling crate-a")));
    assert!(lines.iter().any(|l| l.contains("Finished")));
}

#[test]
fn libtest_and_nextest_count_tests() {
    let (seen, _) = run(Kind::Test, "cargo test", include_str!("fixtures/cargo_test.txt"));
    assert_eq!(seen.get(1).map(Progress::line).as_deref(), Some("Building proj-a… 10/20"));
    assert_eq!(seen.last().map(Progress::line).as_deref(), Some("Testing… 4/4"));
    let (seen, _) = run(Kind::Test, "cargo nextest run", include_str!("fixtures/nextest.txt"));
    let shown: Vec<String> = seen.iter().map(Progress::line).collect();
    assert!(shown.contains(&"Testing… 0/4".to_string()) && shown.contains(&"Testing… 2/4".to_string()), "{shown:?}");
    assert_eq!(shown.last().map(String::as_str), Some("Testing… 4/4"), "SLOW is not a result: {shown:?}");
    // nextest 0.9.1xx prints its own counter: it wins over counting lines.
    let mut p = Parser::new(Kind::Test, "cargo nextest run");
    p.feed("    Starting 18 tests across 2 binaries (193 tests skipped)\n        FAIL [   0.023s] ( 9/18) moe-core tasks::x\n");
    assert_eq!(p.progress().line(), "Testing… 9/18");
    let clippy = Parser::new(Kind::Lint, "cargo clippy --all-targets");
    assert_eq!(clippy.progress().phase, "Clippy");
    assert_eq!(Parser::new(Kind::Deploy, "./ship.sh").progress().line(), "Deploying…");
}

#[test]
fn progress_is_written_at_most_eight_times_a_second() {
    let mut t = Throttle::default();
    let p = Progress { phase: "Building".into(), done: Some(1), total: Some(10), item: None };
    let passed = (0..1000u64).filter(|ms| t.pass(&p, *ms)).count();
    assert_eq!(passed, 8, "1 s of updates at 1 kHz");
    let testing = Progress { phase: "Testing".into(), ..p };
    assert!(t.pass(&testing, 1001), "a new phase always passes");
}

// ---- summaries and the messages to the model -------------------------------------------------------------------------------

#[test]
fn the_summary_keeps_the_first_error_lines() {
    let e = summary::errors(include_str!("fixtures/cargo_error.txt"), true);
    assert_eq!(e, ["error[E0308]: mismatched types", " --> src/main.rs:3:18"]);
    let t = summary::errors(include_str!("fixtures/cargo_test.txt"), true);
    assert!(t.contains(&"test tests::subtracts ... FAILED".to_string()), "{t:?}");
    assert!(t.iter().any(|l| l.contains("panicked at src/lib.rs:12:9")), "{t:?}");
    assert!(t.contains(&"error: test failed, to rerun pass `--lib`".to_string()));
    let n = summary::errors(include_str!("fixtures/nextest.txt"), true);
    assert_eq!(n, ["FAIL [   0.010s] proj-a tests::subtracts"].map(|s| format!("        {s}")));
    assert_eq!(summary::errors("a\nb\nexit 3\n", true), ["a", "b", "exit 3"], "nothing recognisable: the last lines");
    assert_eq!(summary::errors("all good\n", false), Vec::<String>::new());
    let short = "    Checking proj-a v0.1.0\nsrc/a.rs:3:5: error[E0308]: mismatched types\nerror: could not compile `proj-a` due to 1 previous error\n";
    assert_eq!(summary::errors(short, true), ["src/a.rs:3:5: error[E0308]: mismatched types"], "--message-format short");
}

fn record(state: State) -> Record {
    Record {
        id: "t1".into(),
        name: "test_This".into(),
        kind: Kind::Test,
        queue: "test".into(),
        cmd: "cargo test -p x".into(),
        args: "-p x".into(),
        cwd: "/work/proj-a".into(),
        project: "/work/proj-a".into(),
        session: Some("k".into()),
        card: Some(7),
        log: "/tmp/q/tasks/proj-a/t1-test_This.txt".into(),
        summary: "/tmp/q/tasks/proj-a/t1-test_This.summary.txt".into(),
        state,
        why: None,
        progress: None,
        created: 100,
        started: Some(110),
        ended: Some(182),
        exit: None,
        errors: vec![],
        result: None,
        pid: None,
        host: None,
        target: None,
        slot: None,
        outputs: vec![],
        needed: None,
    }
}

/// Card #856: the chat finds a run by the id in the reply of `run_task`, and reads a state message back for its card and its line.
#[test]
fn the_reply_and_the_state_messages_read_back() {
    use super::record::{Note, accepted, note, notes};
    let mut r = record(State::Queued);
    r.id = "20261220-101500-ab12".into();
    assert_eq!(accepted(&queued_message(&r)), Some(("20261220-101500-ab12", "test_This")));
    assert_eq!(accepted(&format!("{{\"text\": \"{}\"}}", queued_message(&r))), Some(("20261220-101500-ab12", "test_This")), "wrapped by an engine");
    for other in ["", "run 7 is being cancelled; Moe tells you when it stopped", "Tasks of /work/proj-a (.moe/tasks.toml, then Moe's defaults):", "run_task  `x` accepted", "run_task t1 `x` refused"] {
        assert_eq!(accepted(other), None, "{other}");
    }
    let read = |r: &Record| note(&state_message(r, 200).unwrap()).unwrap();
    let base = Note { id: r.id.clone(), name: "test_This".into(), state: State::Running, time: None, result: None, errors: vec![] };
    r.state = State::Running;
    assert_eq!(read(&r), base);
    r.state = State::Done;
    assert_eq!(read(&r), Note { state: State::Done, time: Some("1m 12s".into()), ..base.clone() });
    r.result = Some("2212 passed, 20 skipped".into());
    assert!(state_message(&r, 200).unwrap().contains("finished OK in 1m 12s (2212 passed, 20 skipped). summary: "));
    assert_eq!(read(&r), Note { state: State::Done, time: Some("1m 12s".into()), result: r.result.clone(), ..base.clone() });
    r.state = State::Failed;
    r.exit = Some(101);
    r.errors = vec!["error[E0308]: mismatched types".into(), " --> src/a.rs:1:1".into()];
    let failed = read(&r);
    assert_eq!(failed, Note { state: State::Failed, time: Some("1m 12s".into()), errors: r.errors.clone(), ..base.clone() });
    r.exit = None;
    assert_eq!(read(&r).time.as_deref(), Some("1m 12s"), "no exit code");
    r.state = State::Cancelled;
    assert_eq!(read(&r), Note { state: State::Cancelled, time: Some("1m 12s".into()), ..base });
    // Notes that waited together are one row: every piece must be a task's, or the row is not a tasks row.
    r.state = State::Failed;
    let two = format!("{}\n{}", state_message(&r, 200).unwrap(), state_message(&record(State::Done), 200).unwrap());
    assert_eq!(notes(&two).unwrap().iter().map(|n| (n.id.as_str(), n.state)).collect::<Vec<_>>(), [(r.id.as_str(), State::Failed), ("t1", State::Done)]);
    assert_eq!(notes(&two).unwrap()[0].errors.len(), 2, "the next note is not an error line");
    assert_eq!(notes(&format!("{two}\n[moe] card #7 moved building → validating")), None);
    assert_eq!(note("[moe] .moe/tasks.toml changed."), None);
    assert_eq!(note("[moe] task t1 `x` exploded"), None);
}

#[test]
fn a_run_speaks_the_persons_language_and_keeps_what_it_does_not_know() {
    let pt = I18n::new(Lang::PtBr);
    assert_eq!(card::in_words(&pt, "2212 passed, 20 skipped"), "2212 passaram, 20 pulados");
    assert_eq!(card::in_words(&pt, "Building moe-host"), "Compilando moe-host");
    assert_eq!(card::in_words(&I18n::new(Lang::En), "Building moe-host"), "Building moe-host");
}

#[test]
fn the_result_line_is_the_log_s_own_count() {
    assert_eq!(summary::result_line(include_str!("fixtures/nextest.txt")).as_deref(), Some("3 passed, 1 failed, 1 skipped"));
    assert_eq!(summary::result_line("     Summary [  12.0s] 2232 tests run: 2212 passed, 20 skipped\n").as_deref(), Some("2212 passed, 20 skipped"));
    assert_eq!(summary::result_line(include_str!("fixtures/cargo_test.txt")).as_deref(), Some("1 passed, 1 failed, 1 ignored"));
    let two = "test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.50s\n\ntest result: ok. 3 passed; 0 failed; 2 ignored; 0 measured\n";
    assert_eq!(summary::result_line(two).as_deref(), Some("15 passed, 2 ignored"));
    assert_eq!(summary::result_line("   Compiling proj-a v0.1.0\n    Finished `dev` profile in 4.2s\n"), None);
}

#[test]
fn each_change_of_state_has_a_short_message_with_the_log_path() {
    let mut r = record(State::Queued);
    assert_eq!(state_message(&r, 200), None, "queued is the reply of run_task itself");
    r.why = Some(Why::Behind { queue: "test".into(), place: 2, head: Some("ZED-749".into()), head_card: Some(749) });
    let q = queued_message(&r);
    assert!(q.starts_with("run_task t1 `test_This` accepted: In the test queue: 2nd (behind ZED-749)."), "{q}");
    assert!(q.contains("log: /tmp/q/tasks/proj-a/t1-test_This.txt") && q.contains("Do not poll"), "{q}");
    r.state = State::Running;
    assert_eq!(state_message(&r, 200).unwrap(), "[moe] task t1 `test_This` started (`cargo test -p x`). log: /tmp/q/tasks/proj-a/t1-test_This.txt");
    r.state = State::Done;
    assert_eq!(state_message(&r, 200).unwrap(), "[moe] task t1 `test_This` finished OK in 1m 12s. summary: /tmp/q/tasks/proj-a/t1-test_This.summary.txt · log: /tmp/q/tasks/proj-a/t1-test_This.txt");
    r.state = State::Failed;
    r.exit = Some(101);
    r.errors = vec!["error[E0308]: mismatched types".into()];
    assert_eq!(
        state_message(&r, 200).unwrap(),
        "[moe] task t1 `test_This` FAILED (exit 101) in 1m 12s.\nerror[E0308]: mismatched types\nsummary: /tmp/q/tasks/proj-a/t1-test_This.summary.txt\nfull log: /tmp/q/tasks/proj-a/t1-test_This.txt"
    );
    r.state = State::Cancelled;
    assert!(state_message(&r, 200).unwrap().contains("was cancelled after 1m 12s"));
    let s = summary_text(&record(State::Failed), 200);
    assert!(s.contains("state: failed\nduration: 1m 12s\nexit: -\n"), "{s}");
}

#[test]
fn the_reasons_carry_their_numbers() {
    assert_eq!(why_text(&Why::Disk { free: 15_676_630_630, need: 19_756_849_561 }), "Waiting for disk… 14,6 / 18,4 GB");
    assert_eq!(why_text(&Why::Cpu { load: 31.2, max: 15.0 }), "Waiting for CPU… load 31");
    assert_eq!(why_text(&Why::Ram { free: 1_288_490_189, min: 2 << 30 }), "Waiting for RAM… 1,2 / 2,0 GB");
    assert_eq!(why_text(&Why::GateSlot { running: 2, cap: 2 }), "Waiting for gate slot… 2/2");
    assert_eq!(why_text(&Why::SameCard { card: 837 }), "Waiting for another task of this card");
    assert_eq!(why_text(&Why::Jobserver), "Waiting for jobserver…");
    assert_eq!(gb(0), "0,0");
    assert_eq!(duration(3_725), "1h 2m");
}

#[test]
fn outputs_stay_inside_the_project() {
    let file = |path: &str| TasksFile::parse(&format!("[[task]]\nname = \"a\"\ncmd = \"make\"\noutputs = [\"{path}\"]\n"));
    assert!(file("target/x86_64-apple-darwin/debug/moe").is_ok() && file("target/.cache").is_ok());
    for bad in ["/etc/passwd", "../up", "a/../../b", "a//b", "a/", "", ".", "-rf", "a b", "$HOME/x", "~/x"] {
        assert!(matches!(file(bad), Err(TasksError::BadOutput { .. })), "{bad:?}");
    }
}

// ---- this repository's own tasks (ADR 0160) --------------------------------------------------------------------------------

fn repo() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn moe_features_names_every_crate_and_no_crate_uses_it() {
    let manifest = |dir: &std::path::Path| toml::from_str::<toml::Value>(&std::fs::read_to_string(dir.join("Cargo.toml")).unwrap()).unwrap();
    let mut crates = Vec::new();
    for dir in std::fs::read_dir(repo().join("crates")).unwrap().map(|e| e.unwrap().path()).filter(|d| d.join("Cargo.toml").is_file()) {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        if name != "moe-features" {
            assert!(!manifest(&dir).to_string().contains("moe-features"), "{name} must not depend on moe-features: it would get the features of every other crate");
            crates.push(name);
        }
    }
    crates.sort();
    let hack = manifest(&repo().join("crates/moe-features"));
    let mut listed: Vec<String> = hack["dependencies"].as_table().unwrap().keys().cloned().collect();
    listed.sort();
    assert_eq!(listed, crates, "crates/moe-features/Cargo.toml must list every other crate under [dependencies]: name = {{ path = \"../name\" }}");
}

#[test]
fn this_repositorys_cargo_tasks_pin_the_features_and_the_plain_commands_stay_refused() {
    let file = TasksFile::parse(&std::fs::read_to_string(repo().join(TASKS_FILE)).unwrap()).unwrap();
    let tasks = effective(Some(&file), Project { cargo: true, node: None, ..Project::default() });
    for (name, plain, kind) in [("nextest", "cargo nextest run", Kind::Test), ("test", "cargo test", Kind::Test), ("check", "cargo check", Kind::Typecheck), ("build", "cargo build", Kind::Build)] {
        let run = tasks.iter().find(|t| t.name == name).unwrap();
        assert_eq!((run.cmd.as_str(), run.kind()), (format!("sh scripts/cargo-task.sh {plain} {ARGS}").as_str(), kind));
        let refused = find_direct(&format!("{plain} -p moe-ui"), &tasks).unwrap();
        assert_eq!((refused.task.as_str(), refused.args.as_str()), (name, "-p moe-ui"));
    }
}
