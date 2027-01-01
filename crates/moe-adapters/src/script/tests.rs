use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::engine::{Answer, LIMIT, run};
use super::hands::{What, free};
use super::*;

/// A project with a file, and what the scripts of it told the conversation.
struct Trial {
    dir: moe_tmp::TempPath,
    world: Arc<World>,
    told: Arc<Mutex<Vec<Value>>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

/// In `mode`; the person answers each request with `says`.
fn trial(mode: &str, says: &'static str) -> Trial {
    trial_with(mode, says, vec![])
}

fn trial_with(mode: &str, says: &'static str, servers: Vec<Slot>) -> Trial {
    let dir = moe_tmp::TempPath::dir("moe-script");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.rs"), "fn um() {}\nfn dois() { um() }\n").unwrap();
    let (told, asked): (Arc<Mutex<Vec<Value>>>, Arc<Mutex<Vec<Value>>>) = Default::default();
    let (t, a) = (told.clone(), asked.clone());
    let world = World {
        agent: AgentKind::Claude,
        cwd: hands::real(&dir).unwrap(),
        guard: false,
        denied: vec![],
        mode: Arc::new(Mutex::new(Some(mode.into()))),
        contract: Mutex::default(),
        commits: AtomicBool::default(),
        always: Arc::default(),
        up: Box::new(move |u| t.lock().unwrap().push(u)),
        ask: Box::new(move |call, _, then| {
            a.lock().unwrap().push(call);
            then(Some(says.into()), &json!({"_meta": {"moe": {"answers": {"Cor?": "azul"}}}}));
        }),
        servers,
        talks: OnceLock::new(),
        replies: Mutex::default(),
        left: Mutex::default(),
        commands: Mutex::default(),
    };
    Trial { dir, world: Arc::new(world), told, asked }
}

impl Trial {
    fn run(&self, code: &str) -> Answer {
        let call = format!("c{}", self.told.lock().unwrap().len());
        run(&self.world, &call, code, false, &Arc::default(), LIMIT)
    }

    fn says(&self, code: &str) -> String {
        let a = self.run(code);
        assert!(!a.failed, "{}", a.text);
        a.text
    }

    fn fails(&self, code: &str) -> String {
        let a = self.run(code);
        assert!(a.failed, "{}", a.text);
        a.text
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.dir.join("src/a.rs")).unwrap()
    }

    /// `(title, state, diffs)` of each step, in order, as it ended.
    fn steps(&self) -> Vec<(String, String, usize)> {
        let mut all: Vec<(String, String, usize)> = vec![];
        let mut at = HashMap::new();
        for u in self.told.lock().unwrap().iter() {
            let id = u["toolCallId"].as_str().unwrap().to_string();
            let i = *at.entry(id).or_insert_with(|| {
                let title = u["title"].as_str().unwrap().replace(&format!("{}{}", self.world.cwd.display(), std::path::MAIN_SEPARATOR), "");
                // A command keeps its own.
                let of_file = ["Read ", "Edit ", "Write "].iter().any(|v| title.starts_with(v));
                all.push((if cfg!(windows) && of_file { title.replace('\\', "/") } else { title }, String::new(), 0));
                all.len() - 1
            });
            if let Some(s) = u["status"].as_str() {
                all[i].1 = s.into();
            }
            if let Some(c) = u["content"].as_array() {
                all[i].2 = c.iter().filter(|c| c["type"] == "diff").count();
            }
        }
        all
    }
}

/// MOE-1550: what comes by agy's door does not say which call it is; agy told of it before, with its code.
#[test]
fn a_call_of_agy_is_the_one_it_told_of() {
    let t = trial("bypassPermissions", "allow");
    let scripts = scripts(&t);
    scripts.told_of("call_1", "'um'");
    scripts.told_of("call_2", "'dois'");
    let (tx, rx) = std::sync::mpsc::channel();
    scripts.on(1, &json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "script", "arguments": {"code": "'dois'"}}}), move |r| drop(tx.send(r)));
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap()["result"]["content"][0]["text"], "dois");
    assert_eq!(*scripts.told_of.lock().unwrap(), [("call_1".to_string(), "'um'".to_string())]);
}

#[test]
fn what_agy_refuses_the_script_refuses_too() {
    let settings = json!({"permissions": {"allow": ["command(ls)"], "deny": ["command(git push)", "write_file(/etc/**)", "read_file(.env)", "command(regex:rm.*)", "mcp(x/y)"]}});
    let labels: Vec<String> = refused_by_agy(&settings).iter().map(PermRule::label).collect();
    assert_eq!(labels, ["Bash(git push*)", "Edit(/etc/**)", "Write(/etc/**)", "Read(.env)"]);
}

#[test]
fn the_last_expression_is_the_answer_and_what_is_printed_comes_before() {
    let t = trial("bypassPermissions", "allow");
    assert_eq!(t.says("1 + 1"), "2");
    assert_eq!(t.says("print('a', {b: 1}); const x = await file('src/a.rs').lines(2, 2); x"), "a {\"b\":1}\nfn dois() { um() }");
    assert_eq!(t.says("return 'com return'"), "com return");
    assert_eq!(t.says("const x = 1"), "(no output)");
    assert_eq!(t.says("'🙂'.slice(0, 1)"), "\u{fffd}", "half of an emoji is not an error");
    assert_eq!(t.fails("const a = 1\nnada()"), "ERROR ReferenceError: nada is not defined\n  at line 2");
    assert!(t.fails("let = = 3").starts_with("ERROR SyntaxError"), "a script that is not JavaScript");
    assert_eq!(t.fails("print('antes'); throw new Error('quebrou')").lines().take(2).collect::<Vec<_>>(), ["antes", "ERROR quebrou"]);
    assert_eq!(t.says("typeof require + typeof process + typeof fetch + typeof __now + typeof __came"), "undefined".repeat(5), "nothing but its functions");
}

#[test]
fn each_function_is_a_step_with_the_look_of_the_agents_own_tool() {
    let t = trial("bypassPermissions", "allow");
    let said = t.says(
        "const found = await grep(/\\bum\\b/, {glob: 'src/**/*.rs'});
         await file('src/a.rs').text();
         await edit('src/a.rs', 'fn um()', 'fn one()');
         await edit('src/a.rs', [['dois', 'two'], ['um()', 'one()']]);
         await write('novo/b.txt', 'oi');
         const r = await $`echo ${\"it's\"} && ls ${'src'}`;
         [found.length, await glob('**/*.txt'), r]",
    );
    assert_eq!(said, r#"[2,["novo/b.txt"],{"exitCode":0,"output":"it's\na.rs"}]"#);
    assert_eq!(t.text(), "fn one() {}\nfn two() { one() }\n");
    let steps = t.steps();
    let is = |i: usize| (steps[i].0.as_str(), steps[i].1.as_str(), steps[i].2);
    assert_eq!(is(0), ("Grep /\\bum\\b/", "completed", 0));
    assert_eq!(is(1), ("Read src/a.rs", "completed", 0));
    assert_eq!(is(2), ("Edit src/a.rs", "completed", 1));
    assert_eq!(is(3), ("Edit src/a.rs", "completed", 1), "two that touch are one place");
    assert_eq!(is(4), ("Write novo/b.txt", "completed", 1));
    assert_eq!(is(5), ("echo 'it'\\''s' && ls src", "completed", 0));
    assert_eq!(is(6), ("Glob **/*.txt", "completed", 0));
    assert!(t.asked.lock().unwrap().is_empty(), "nobody is asked in this mode");
}

#[test]
fn an_edit_is_exact_and_all_or_nothing() {
    let t = trial("bypassPermissions", "allow");
    let before = t.text();
    assert!(t.fails("await edit('src/a.rs', 'um()', 'x')").contains("2 matches in src/a.rs: \"um()\", at lines 1, 2. Nothing was changed"));
    assert!(t.fails("await edit('src/a.rs', [['dois', 'x'], ['nada', 'y']])").contains("text not found in src/a.rs"));
    assert!(t.fails("await edit('src/a.rs', 'fn  um( ) { }', 'x')").contains("Lines 1-1 are the same but for spaces: \"fn um() {}\""));
    assert!(t.fails("await edit('nao.rs', 'a', 'b')").contains("nao.rs does not exist"));
    assert!(t.fails("await write('src/a.rs', 'x')").contains("src/a.rs exists: change it with edit"));
    assert_eq!(t.text(), before, "nothing changed");
    assert!(t.steps().is_empty(), "what changed nothing is not an edit");
    assert_eq!(t.says("await edit('src/a.rs', /(\\w+)\\(\\)/g, '$1(x)')"), "3");
    assert_eq!(t.text(), "fn um(x) {}\nfn dois(x) { um(x) }\n");
    let told = t.told.lock().unwrap();
    let diffs: Vec<&Value> = told.iter().filter_map(|u| u["content"].as_array()).flatten().filter(|c| c["oldText"].is_string()).collect();
    let places = [("fn um() {}\nfn dois() { um() }", "fn um(x) {}\nfn dois(x) { um(x) }", json!([1, 1]))];
    assert_eq!(diffs.iter().map(|d| (d["oldText"].as_str().unwrap(), d["newText"].as_str().unwrap(), d["_meta"]["moe"]["at"].clone())).collect::<Vec<_>>(), places, "whole lines, and where they are");
}

#[test]
fn the_ends_of_line_of_a_file_stay() {
    let t = trial("bypassPermissions", "allow");
    std::fs::write(t.dir.join("w.txt"), "a\r\nb\r\nc\r\n").unwrap();
    t.says("await edit('w.txt', 'a\\nb', 'x\\ny')");
    assert_eq!(std::fs::read_to_string(t.dir.join("w.txt")).unwrap(), "x\r\ny\r\nc\r\n");
}

#[test]
fn a_step_asks_as_the_tool_alone_would() {
    let said = |mode, asked, what| free(Some(mode), asked, what);
    for mode in ["acceptEdits", "plan", "auto", "bypassPermissions", "default"] {
        assert_eq!(said(mode, true, What::Read(true)), Ok(true), "{mode}: a file of the project is read");
    }
    assert_eq!(said("acceptEdits", true, What::Edit(true)), Ok(true));
    assert_eq!(said("acceptEdits", true, What::Edit(false)), Ok(false), "a file of another folder");
    assert_eq!(said("acceptEdits", true, What::Command), Ok(false));
    assert!(said("plan", true, What::Edit(true)).is_err());
    assert_eq!(said("plan", true, What::Command), Ok(false));
    assert_eq!(said("bypassPermissions", false, What::Command), Ok(true));
    assert_eq!((said("auto", false, What::Command), said("auto", true, What::Command)), (Ok(true), Ok(false)), "Claude judged it a risk");
    for what in [What::Read(false), What::Edit(true), What::Command, What::Tool] {
        assert_eq!(free(None, false, what), Ok(false), "{what:?} without a mode");
    }
}

#[test]
fn a_refused_step_does_nothing_and_the_script_hears_it() {
    let t = trial("default", "reject");
    let before = t.text();
    assert_eq!(t.says("let e; try { await edit('src/a.rs', 'fn um', 'x') } catch (x) { e = x.message } e"), "the person refused this step in Moe");
    assert!(t.fails("await $`touch src/novo`").contains("the person refused"));
    assert!(t.text() == before && !t.dir.join("src/novo").exists());
    let asked = t.asked.lock().unwrap();
    assert_eq!((asked[0]["_meta"]["moe"]["tool"].as_str(), asked[1]["_meta"]["moe"]["tool"].as_str()), (Some("Edit"), Some("Bash")));
    assert_eq!(asked[0]["rawInput"]["file_path"].as_str(), t.world.cwd.join("src").join("a.rs").to_str(), "what the rules of permission look at");
}

#[test]
fn always_holds_for_the_conversation_and_reaches_the_rules_first() {
    let t = trial("default", "always");
    t.says("await $`true`; await $`true`");
    let asked = t.asked.lock().unwrap();
    // The second is asked too: a rule that refuses comes before, and it is the app that has them.
    assert_eq!((asked[0]["_meta"]["moe"]["sessionAlways"].as_bool(), asked[1]["_meta"]["moe"]["sessionAlways"].as_bool()), (None, Some(true)));
}

#[test]
fn the_refusals_of_claudes_settings_hold() {
    let mut t = trial("bypassPermissions", "allow");
    let file = t.dir.join("settings.json");
    std::fs::write(&file, r#"{"permissions": {"deny": ["Bash(find ~ *)", "Bash(rm:*)", "Read(./.env)", "Edit(src/**)"]}}"#).unwrap();
    std::fs::write(t.dir.join(".env"), "KEY=um").unwrap();
    Arc::get_mut(&mut t.world).unwrap().denied = denied(&[file]);
    assert!(t.fails("await $`echo a && find ~ -name x`").contains("Bash(find ~ *)"));
    assert!(t.fails("await $`rm -rf src`").contains("denies this"));
    assert!(t.fails("await file('.env').text()").contains("denies this"));
    assert!(t.fails("await edit('src/a.rs', 'fn um', 'x')").contains("denies this"));
    assert!(t.fails("await write('src/novo.rs', 'x')").contains("denies this"), "a new file obeys the rules of Edit");
    assert_eq!(t.says("(await grep('KEY')).length"), "0", "a search does not read it either");
}

fn contract(files: &[&str], never: &[&str]) -> Option<Contract> {
    let own = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
    Some(Contract::new(&own(files), &own(never)).unwrap())
}

/// MOE-1522: whoever made this agent says which files it may change, and no mode and no answer of the person goes past it.
#[test]
fn a_contract_holds_edit_and_write_in_every_mode() {
    for mode in ["bypassPermissions", "acceptEdits", "default", "auto"] {
        let t = trial(mode, "allow");
        let before = t.text();
        *t.world.contract.lock().unwrap() = contract(&["docs/specs"], &[]);
        let e = t.fails("await edit('src/a.rs', 'fn um', 'x')");
        assert!(e.contains(&format!("Your contract lets you change docs/specs only. Say in your answer what should change in {}", Path::new("src").join("a.rs").display())), "{mode}: {e}");
        for no in ["src/novo.rs", "docs/specs-old/a.md", "docs/specs/../a.md", "docs/a.md", "../fora.md", "/nowhere/a.md"] {
            assert!(t.fails(&format!("await write('{no}', 'x')")).contains("Your contract"), "{mode}: {no}");
        }
        assert!(t.fails("await write('src/a.rs', 'x', {overwrite: true})").contains("Your contract"), "{mode}");
        assert!(t.asked.lock().unwrap().is_empty(), "{mode}: the person is not asked for what is refused");
        assert!(t.text() == before && !t.dir.join("docs").exists(), "{mode}: nothing changed");
        assert_eq!(t.says("await write('docs/specs/novo/a.md', 'um'); await edit('docs/specs/novo/a.md', 'um', 'dois'); await file('docs/specs/novo/a.md').text()"), "dois", "{mode}: a new folder of it is of it");
        *t.world.contract.lock().unwrap() = contract(&[], &[]);
        assert!(t.fails("await write('docs/specs/b.md', 'x')").contains("Your contract lets you change no file"), "{mode}");
    }
}

#[cfg(unix)]
#[test]
fn a_contract_follows_the_links() {
    let t = trial("bypassPermissions", "allow");
    let away = moe_tmp::TempPath::dir("moe-away");
    let before = t.text();
    std::fs::create_dir_all(t.dir.join("docs")).unwrap();
    for (to, name) in [(t.dir.join("src"), "of-the-project"), (away.to_path_buf(), "away"), (away.join("not-yet.md"), "nowhere.md"), (t.dir.join("src/a.rs"), "a.md"), (t.dir.join("docs"), "../in")] {
        std::os::unix::fs::symlink(to, t.dir.join("docs").join(name)).unwrap();
    }
    *t.world.contract.lock().unwrap() = contract(&["docs"], &[]);
    for no in ["docs/of-the-project/novo.rs", "docs/away/novo.md", "docs/away/pasta/novo.md", "docs/nowhere.md", "docs/nowhere.md/x"] {
        assert!(t.fails(&format!("await write('{no}', 'x')")).contains("Your contract"), "{no}");
    }
    assert!(t.fails("await edit('docs/a.md', 'fn um', 'x')").contains("Your contract"));
    assert!(t.text() == before && std::fs::read_dir(&away).unwrap().next().is_none() && !t.dir.join("src/novo.rs").exists());
    assert_eq!(t.says("await write('in/b.md', 'x')"), "1", "a link from outside to inside ends in a file of it");
    *t.world.contract.lock().unwrap() = contract(&["."], &["Edit(src/**)"]);
    assert!(t.fails("await write('docs/of-the-project/novo.rs', 'x')").contains("never Edit(src/**)"), "so does what it says never");
}

#[test]
fn a_contract_says_never_for_every_tool_and_changes_from_the_next_step() {
    let t = trial("bypassPermissions", "allow");
    *t.world.contract.lock().unwrap() = contract(&["."], &["Bash(git stash*)", "WebSearch", "Read(src/**)", "mcp__moe__run_task", "mcp__moe__agent"]);
    for no in ["$`git stash`", "$`true && git stash pop`", "web('x')", "file('src/a.rs').text()", "moe.run('test')", "agent({name: 'A', prompt: 'x'})"] {
        assert!(t.fails(&format!("await {no}")).contains("Your contract says never"), "{no}");
    }
    assert_eq!(t.says("(await grep('fn um')).length"), "0", "a search does not read it either");
    if held_shell::here() {
        assert_eq!(t.says("await $`echo oi`"), "oi");
    }
    assert_eq!(t.says("await write('b.txt', 'x')"), "1");
    let s = scripts(&t);
    s.hold(contract(&["src"], &[]));
    assert!(t.fails("await write('c.txt', 'x')").contains("change src only"));
    s.hold(None);
    assert_eq!(t.says("await write('c.txt', 'x')"), "1", "one the person started has none");
}

/// MOE-1537: a repository on the branch moe/A-1 with docs/ and src/, whose shell is held to "files". `commits`: as the worker of a card.
#[cfg(unix)]
fn held_trial(files: &[&str], commits: bool) -> Trial {
    let t = trial("bypassPermissions", "allow");
    std::fs::create_dir_all(t.dir.join("docs")).unwrap();
    std::fs::write(t.dir.join("docs/a.md"), "um\n").unwrap();
    std::fs::write(t.dir.join("edit.py"), "import sys\nopen(sys.argv[1], 'w').write('py')\n").unwrap();
    let said = t.says("await $`git init -q -b moe/A-1 && git config user.name t && git config user.email t@t && git config commit.gpgsign false && git add . && git commit -qm a`.text()");
    assert_eq!(said, "(no output)");
    *t.world.contract.lock().unwrap() = contract(files, &[]);
    t.world.commits.store(commits, Ordering::Relaxed);
    t
}

/// Its exit code and what it printed.
#[cfg(unix)]
fn sh(t: &Trial, line: &str) -> (i64, String) {
    let said: Value = serde_json::from_str(&t.says(&format!("const line = [{}]; const r = await $(Object.assign(line, {{raw: line}})).nothrow(); JSON.stringify([r.exitCode, r.output])", json!(line)))).unwrap();
    (said[0].as_i64().unwrap(), said[1].as_str().unwrap().to_string())
}

#[cfg(unix)]
#[test]
fn the_shell_of_a_contract_changes_only_its_files_whatever_program_does_it() {
    if !held_shell::here() {
        return;
    }
    let t = held_trial(&["docs", "novo/dentro"], false);
    let before = t.text();
    std::os::unix::fs::symlink("../src", t.dir.join("docs/out")).unwrap();
    let sed = if cfg!(target_os = "macos") { "sed -i ''" } else { "sed -i" };
    for no in [&format!("{sed} s/um/x/ src/a.rs"), "python3 edit.py src/a.rs", "cp docs/a.md src/a.rs", "echo x > docs/out/a.rs", "echo x > docs/out/b.rs", "ln src/a.rs docs/hard && echo x > docs/hard", "mv src/a.rs docs/", "rm src/a.rs", "chmod 777 src/a.rs", "echo x > new.rs", "mv docs docs2", "(cd / && echo x > \"$OLDPWD/src/a.rs\")"] {
        let (code, said) = sh(&t, no);
        assert!(code != 0 && ["not permitted", "Read-only file system", "cross-device"].iter().any(|w| said.contains(w)), "{no}: {code} {said}");
        assert_eq!(t.text(), before, "{no}");
    }
    assert!(!t.dir.join("src/b.rs").exists() && !t.dir.join("new.rs").exists() && t.dir.join("docs/a.md").exists());
    for (yes, file, has) in [(&*format!("{sed} s/um/dois/ docs/a.md"), "docs/a.md", "dois\n"), ("python3 edit.py docs/b.md", "docs/b.md", "py"), ("mkdir docs/c && cp docs/a.md docs/c/d.md", "docs/c/d.md", "dois\n"), ("mkdir -p novo/dentro && echo x > novo/dentro/e.md", "novo/dentro/e.md", "x\n")] {
        assert_eq!(sh(&t, yes), (0, String::new()), "{yes}");
        assert_eq!(std::fs::read_to_string(t.dir.join(file)).unwrap(), has, "{yes}");
    }
    assert_eq!(sh(&t, "f=$(mktemp) && echo oi > $f && cat $f && rm $f").1, "oi");
}

#[cfg(unix)]
#[test]
fn a_contract_of_no_file_still_lets_the_shell_look() {
    if !held_shell::here() {
        return;
    }
    let t = held_trial(&[], false);
    assert_eq!(sh(&t, "ls src"), (0, "a.rs".into()));
    assert_eq!(sh(&t, "git status --short"), (0, String::new()));
    assert_eq!(sh(&t, "git log --format=%s | tr a-z A-Z"), (0, "A".into()));
    assert_eq!(sh(&t, "echo oi > /dev/null; echo oi >&2"), (0, "oi".into()));
    let (code, said) = sh(&t, "cargo --version");
    assert!(code == 0 && said.starts_with("cargo "), "{said}");
    assert_ne!(sh(&t, "echo x > src/a.rs").0, 0);
    // Whoever has no contract has the shell it always had.
    *t.world.contract.lock().unwrap() = None;
    assert_eq!(sh(&t, "echo x > src/a.rs"), (0, String::new()));
}

/// A computer where one of them is closed cannot use cargo or npm in a script at all.
#[cfg(unix)]
#[test]
fn the_caches_and_the_temporary_folders_stay_open_to_a_held_shell() {
    if !held_shell::here() {
        return;
    }
    let t = held_trial(&[], false);
    let home = moe_acp::home_dir();
    let cargo = std::env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    let name = format!("moe-held-{}", std::process::id());
    let caches = ["registry", "git", "shared-build"].map(|d| cargo.join(d)).into_iter().chain([".npm", ".cache"].map(|d| home.join(d)));
    for dir in caches.chain([std::env::temp_dir(), "/tmp".into(), "/var/tmp".into()]).filter(|d| d.is_dir()) {
        let file = dir.join(&name).display().to_string();
        assert_eq!(sh(&t, &format!("echo x > '{file}' && rm '{file}'")), (0, String::new()), "{file}");
    }
    for dir in [&cargo, &home] {
        let file = dir.join(&name).display().to_string();
        assert_ne!(sh(&t, &format!("echo x > '{file}'")).0, 0, "{file}");
    }
    if moe_acp::which("npm").is_some() {
        std::fs::write(t.dir.join("package.json"), r#"{"name": "t", "version": "1.0.0"}"#).unwrap();
        let (code, said) = sh(&t, "npm pack --dry-run");
        assert_eq!(code, 0, "npm writes to its cache even here: {said}");
    }
    // Git keeps what it adds in the repository: tried where a commit is.
}

#[cfg(unix)]
#[test]
fn the_shell_of_who_has_a_card_commits_on_its_branch_and_the_one_of_a_mate_does_not() {
    if !held_shell::here() {
        return;
    }
    let mut t = held_trial(&["."], false);
    std::fs::write(t.dir.join("docs/a.md"), "outro\n").unwrap();
    for no in ["git add docs/a.md", "git commit -qam b", "git stash", "git config user.name x", "echo x > .git/hooks/post-commit"] {
        let (code, said) = sh(&t, no);
        assert!(code != 0, "{no}: {said}");
    }
    assert_eq!(sh(&t, "echo x > src/a.rs && git status --short"), (0, " M docs/a.md\n M src/a.rs".into()), "its files are open");

    // The worker of a card has a copy of its own, whose .git is a file. Its branch is only in the packed ones.
    *t.world.contract.lock().unwrap() = None;
    assert_eq!(sh(&t, "git worktree add -q -b moe/A-2 copy && git pack-refs --all && rm -rf .git/refs/heads/moe .git/logs/refs/heads/moe"), (0, String::new()));
    let copy = hands::real(&t.dir.join("copy")).unwrap();
    // The thread that followed the last command may still hold it.
    let from = Instant::now();
    while Arc::get_mut(&mut t.world).is_none() {
        assert!(from.elapsed() < Duration::from_secs(20), "a command still holds the world");
        std::thread::sleep(Duration::from_millis(5));
    }
    let world = Arc::get_mut(&mut t.world).unwrap();
    (world.cwd, world.commits) = (copy.clone(), AtomicBool::new(true));
    *t.world.contract.lock().unwrap() = contract(&["docs"], &[]);
    std::fs::write(copy.join("src/a.rs"), "fora\n").unwrap();
    assert_eq!(sh(&t, "echo novo > docs/a.md && git add docs/a.md && git commit -qm b && git commit -q --allow-empty -m c && git log -2 --format=%s moe/A-2"), (0, "c\nb".into()));
    // What a task changed out of the contract gets out of the branch, as the refusal of the board says.
    assert_eq!(sh(&t, "git commit -qam d && git restore --staged --source=HEAD~1 -- src/a.rs && git commit -qm e && git diff --name-only HEAD~2 HEAD"), (0, String::new()));
    for no in ["git stash", "git tag x", "git branch other", "git config user.name x", "echo x > ../.git/hooks/post-commit", "git checkout -- src/a.rs"] {
        let (code, said) = sh(&t, no);
        assert!(code != 0, "{no}: {said}");
    }
    assert_eq!(std::fs::read_to_string(copy.join("src/a.rs")).unwrap(), "fora\n");
}

/// What the person's own settings refuse stays refused inside of a contract.
#[test]
fn a_contract_lifts_no_rule_of_the_person() {
    let mut t = trial("bypassPermissions", "allow");
    Arc::get_mut(&mut t.world).unwrap().denied = PermRule::deny("Edit(src/**)").into_iter().collect();
    *t.world.contract.lock().unwrap() = contract(&["src"], &[]);
    assert!(t.fails("await edit('src/a.rs', 'fn um', 'x')").contains("a rule of the person's settings denies this"));
}

/// MOE-1480: what Codex's own rules forbid stays forbidden once it has no shell of its own.
#[test]
fn what_codexs_rules_forbid_is_forbidden_in_a_script() {
    let mut t = trial("bypassPermissions", "allow");
    std::fs::create_dir_all(t.dir.join("rules")).unwrap();
    let rules = r#"
prefix_rule(pattern=["ls"], decision="allow")
# prefix_rule(pattern=["echo"], decision="forbidden")
prefix_rule(
    pattern = ["git", ["push", "pull"]],
    decision = "forbidden",
    match = [["git", "push", "origin"]],
)
prefix_rule(pattern=["rm", "-rf"], decision="forbidden", justification="ask me")
"#;
    std::fs::write(t.dir.join("rules/default.rules"), rules).unwrap();
    std::fs::write(t.dir.join("rules/notes.txt"), r#"prefix_rule(pattern=["echo"], decision="forbidden")"#).unwrap();
    let found = forbidden(&[t.dir.to_path_buf(), t.dir.join("nowhere")]);
    assert_eq!(found.iter().filter_map(|r| r.pattern.as_deref()).collect::<Vec<_>>(), ["git push*", "git pull*", "rm -rf*"]);
    Arc::get_mut(&mut t.world).unwrap().denied = found;
    for no in ["git push origin main", "cd src && git pull", "rm -rf src"] {
        assert!(t.fails(&format!("await $`{no}`")).contains("denies this"), "{no}");
    }
    assert_eq!(t.says("await $`echo oi`"), "oi");
}

/// MOE-1480: Codex reaches the scripts by a socket, where two of its connections may use the same number for a call.
#[test]
fn an_agent_that_starts_its_servers_reaches_the_scripts_by_the_door() {
    use std::io::Write as _;
    let t = trial("bypassPermissions", "allow");
    let s = Arc::new(scripts(&t));
    let dir = moe_tmp::TempPath::dir("door");
    let door = s.listen(&dir).unwrap();
    let connect = || {
        let conn = moe_acp::UnixStream::connect(&door).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        (conn.try_clone().unwrap(), std::io::BufReader::new(conn))
    };
    let (mut one, mut from_one) = connect();
    let (mut two, mut from_two) = connect();
    let call = |id: &str, code: &str| json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "script", "arguments": {"code": code, "description": "Ler"}, "_meta": {"callId": id}}});
    writeln!(one, "{}", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).unwrap();
    writeln!(one, "{}", call("exec-a", "await sleep(300); await file('src/a.rs').text(); 'um'")).unwrap();
    writeln!(two, "{}", call("exec-b", "'dois'")).unwrap();
    let next = |from: &mut dyn std::io::BufRead| {
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()["result"]["content"][0]["text"].clone()
    };
    assert_eq!((next(&mut from_two), next(&mut from_one)), (json!("dois"), json!("um")), "each has its own answer, and a notification none");
    let told = t.told.lock().unwrap();
    let of_one: Vec<&str> = told.iter().filter_map(|u| u["toolCallId"].as_str()).filter(|id| id.starts_with("exec-a")).collect();
    assert!(of_one.len() > 1 && of_one[0] == "exec-a", "the call is told before its first step: {of_one:?}");
    drop(told);
    writeln!(one, "{}", call("exec-c", "await sleep(60000)")).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    writeln!(two, "{}", json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}})).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(s.running.lock().unwrap().len(), 1, "another connection does not cancel it");
    writeln!(one, "{}", json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}})).unwrap();
    assert_eq!(next(&mut from_one), json!("ERROR the person stopped it"));
    drop(s);
    assert!(!door.exists());
}

#[test]
fn each_agent_is_told_what_it_has() {
    let mut t = trial("default", "allow");
    let words = |t: &Trial| (tool(&t.world)["description"].as_str().unwrap().to_string(), instructions(&t.world));
    let (tool_, says) = words(&t);
    assert!(tool_.contains("It is your only tool.") && tool_.contains("\nweb(\"question\")") && tool_.contains("~/.claude/skills") && says.contains("no Bash"));
    Arc::get_mut(&mut t.world).unwrap().agent = AgentKind::Codex;
    let (tool_, says) = words(&t);
    assert!(tool_.contains("no apply_patch") && !tool_.contains("\nweb(") && !tool_.contains(".claude") && says.contains("no apply_patch"));
    assert!(!tool_.contains("{only}") && tool_.contains("\nsleep(ms)"));
}

#[test]
fn a_refused_connector_is_refused_in_a_script_too() {
    let slot = |name: &str| Slot::new((name.into(), "no-such-program".into(), vec![], vec![]), false);
    let mut t = trial_with("bypassPermissions", "allow", vec![slot("meu-quadro"), slot("outro"), slot("outro_mais")]);
    let file = t.dir.join("settings.json");
    std::fs::write(&file, r#"{"permissions": {"deny": ["mcp__meu-quadro", "mcp__outro__add_*"]}}"#).unwrap();
    Arc::get_mut(&mut t.world).unwrap().denied = denied(&[file]);
    assert!(t.fails("await meu_quadro.list({})").contains("denies this"));
    assert!(t.fails("await outro.add_task({})").contains("denies this"));
    for free in ["outro.list", "outro_mais.add_task"] {
        assert!(t.fails(&format!("await {free}({{}})")).contains("did not start"), "{free} went on to its server");
    }
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_project_is_out_of_it() {
    let t = trial("acceptEdits", "reject");
    let out = moe_tmp::TempPath::dir("moe-script-out");
    std::fs::write(out.join("x"), "a").unwrap();
    std::os::unix::fs::symlink(&*out, t.dir.join("link")).unwrap();
    for path in ["link/x", "link/novo/y", "../fora"] {
        assert!(t.fails(&format!("await write('{path}', 'b', {{overwrite: true}})")).contains("refused"), "{path}");
    }
    assert_eq!(std::fs::read_to_string(out.join("x")).unwrap(), "a");
    t.says("await write('src/novo/y', 'b')");
}

#[test]
fn a_command_is_read_as_it_goes_and_leaving_the_loop_stops_it() {
    let t = trial("bypassPermissions", "allow");
    let from = Instant::now();
    assert_eq!(t.says("let n = 0; for await (const l of $`for i in 1 2 3; do echo $i; done; sleep 60`.output()) { n += +l; if (l === '3') break } n"), "6");
    assert_eq!(t.says("const r = await $`echo a; echo b >&2; exit 3`.nothrow(); [r.exitCode, r.output.split('\\n').sort()]"), r#"[3,["a","b"]]"#);
    assert!(t.fails("await $`echo ruim; exit 3`").starts_with("ERROR exit 3: echo ruim; exit 3\nruim"));
    assert!(t.says("await $`sleep 60`.timeout(100).nothrow()").contains("its timeout passed"));
    assert_eq!(t.says("await $`printf 'sem fim de linha'`"), "sem fim de linha");
    assert!(from.elapsed() < Duration::from_secs(20), "nothing waited for the sleep");
    assert_eq!(t.steps().iter().map(|s| s.1.as_str()).collect::<Vec<_>>(), ["completed", "failed", "failed", "failed", "completed"], "one the script itself stopped did not fail");
}

/// The person sees it as it comes: it came once a second, and a short command all at once (2027-01-01).
#[cfg(unix)]
#[test]
fn what_a_command_says_is_told_as_it_comes() {
    let t = trial("bypassPermissions", "allow");
    t.says("await $`for i in 1 2 3; do echo linha$i; sleep 0.5; done`");
    let told = t.told.lock().unwrap();
    let running = told.iter().filter(|u| u["sessionUpdate"] == "tool_call_update" && u["status"].is_null());
    let said: Vec<&str> = running.filter_map(|u| u["content"][0]["content"]["text"].as_str()).map(str::trim_end).collect();
    assert_eq!(said, ["linha1", "linha1\nlinha2", "linha1\nlinha2\nlinha3"]);
    drop(told);
    let long = "a\n".repeat(3) + &"é".repeat(6);
    assert_eq!((super::hands::last_of(&long, 99), super::hands::last_of(&long, 14)), (long.as_str(), "éééééé"));
}

#[cfg(unix)]
#[test]
fn nothing_a_script_started_outlives_it() {
    let t = trial("bypassPermissions", "allow");
    t.says("await $`(sleep 1; touch tarde) >/dev/null 2>&1 &`; const outro = $`sleep 1; touch tarde2`.output(); outro.next(); await sleep(50)");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!t.dir.join("tarde").exists() && !t.dir.join("tarde2").exists());
}

/// The scripts of a trial, as an adapter has them.
fn scripts(t: &Trial) -> Scripts {
    Scripts { world: t.world.clone(), running: Arc::default(), asked: Mutex::default(), door: OnceLock::new(), told_of: Mutex::default() }
}

#[cfg(unix)]
#[test]
fn a_stop_ends_the_commands_before_it_returns() {
    stops(None);
}

/// MOE-1537: what holds the shell is not left behind either.
#[cfg(unix)]
#[test]
fn a_stop_ends_a_held_command_too() {
    if held_shell::here() {
        stops(contract(&["."], &[]));
    }
}

#[cfg(unix)]
fn stops(held: Option<Contract>) {
    let t = trial("bypassPermissions", "allow");
    *t.world.contract.lock().unwrap() = held;
    let s = scripts(&t);
    s.on(0, &json!({"id": 1, "method": "tools/call", "params": {"arguments": {"code": "await $`echo $$ > pid; sleep 60`"}}}), |_| ());
    let pid = (0..200).find_map(|_| {
        std::thread::sleep(Duration::from_millis(20));
        std::fs::read_to_string(t.dir.join("pid")).ok().filter(|p| p.ends_with('\n'))
    });
    s.stop();
    let from = Instant::now();
    let pid = pid.expect("the command began");
    let state = || String::from_utf8(std::process::Command::new("ps").args(["-o", "stat=", "-p", pid.trim()]).output().unwrap().stdout).unwrap();
    // One the system is still taking apart (D) was ended: only it says so a moment later.
    while state().starts_with('D') && from.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let state = state();
    assert!(state.trim().is_empty() || state.starts_with('Z'), "it still runs: {state}");
}

/// MOE-1516: the person talks to the orchestrator while a script of it waits.
#[test]
fn a_script_that_waits_for_long_does_not_hold_who_the_person_talks_to() {
    let t = trial("bypassPermissions", "allow");
    // Long enough for a short script on a slow computer.
    t.world.talks.set(Duration::from_secs(1)).unwrap();
    let s = scripts(&t);
    let (tx, rx) = std::sync::mpsc::channel();
    let call = |id: u32, code: &str| {
        let tx = tx.clone();
        s.on(0, &json!({"id": id, "method": "tools/call", "params": {"arguments": {"code": code}}}), move |r| drop(tx.send(r["result"]["content"][0]["text"].as_str().unwrap().to_string())));
        rx.recv_timeout(Duration::from_secs(20)).unwrap()
    };
    assert_eq!(call(1, "'já'"), "já", "a short one answers as always");
    let left = call(2, "await sleep(4000); 'pronto'");
    assert!(left.contains("goes on by itself as number 1") && left.contains("comes to you as a message"), "{left}");
    assert!(call(3, "await result(1)").contains("still runs"), "nobody waits for it");
    let told = || t.told.lock().unwrap().iter().filter_map(|u| u["_meta"]["moe"]["script"].as_object().cloned()).collect::<Vec<_>>();
    let from = Instant::now();
    while told().is_empty() {
        assert!(from.elapsed() < Duration::from_secs(20), "it says what it gave");
        std::thread::sleep(Duration::from_millis(20));
    }
    let said = &told()[0];
    assert_eq!((said["n"].as_u64(), said["text"].as_str(), said["failed"].as_bool()), (Some(1), Some("pronto"), Some(false)));
    assert_eq!(call(4, "await result(1)"), "pronto", "what one gave before is there");
    // A question of its own waits for the person, and the call with it.
    assert_eq!(call(5, "const r = await ask({question: 'Cor?', options: []}); await sleep(50); r['Cor?']"), "azul");
    // One the person stops says nothing more.
    let left = call(6, "await sleep(60000)");
    assert!(left.contains("as number 2"), "{left}");
    s.stop();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(told().len(), 1);
}

#[test]
fn a_script_that_does_not_end_is_stopped() {
    let t = trial("bypassPermissions", "allow");
    let stop = Arc::new(AtomicBool::new(false));
    let (world, flag) = (t.world.clone(), stop.clone());
    let run_ = std::thread::spawn(move || run(&world, "c", "await $`sleep 60`", false, &flag, LIMIT));
    std::thread::sleep(Duration::from_millis(300));
    stop.store(true, Ordering::Relaxed);
    let from = Instant::now();
    assert_eq!(run_.join().unwrap().text, "ERROR the person stopped it");
    assert!(from.elapsed() < Duration::from_secs(20), "it did not wait for the sleep");
    assert!(t.fails("await new Promise(() => {})").contains("never comes"));
    assert!(t.fails("for (;;);").contains("without an await"));
    let short = run(&t.world, "c", "await sleep(5000)", false, &Arc::default(), Duration::from_millis(200));
    assert!(short.failed && short.text.contains("its time"));
    let from = Instant::now();
    assert!(t.fails("await sleep(540_000)").contains("await moe.task("), "who waits for a task waits for the task");
    assert!(from.elapsed() < Duration::from_secs(20));
}

/// MOE-1504: what sent an agent to the shell. A search goes to any folder and brings the lines around.
#[test]
fn a_search_goes_out_of_the_project_and_brings_what_is_around() {
    let t = trial("bypassPermissions", "allow");
    let out = moe_tmp::TempPath::dir("moe-script-far");
    for (f, text) in [("a-1/src/x.rs", "um\ndois\ntres\nquatro\ncinco\n"), ("b-2/src/x.rs", "dois\n"), ("a-1/src/deep/y.txt", "dois\n"), ("log-1.txt", "fim\n")] {
        std::fs::create_dir_all(out.join(f).parent().unwrap()).unwrap();
        std::fs::write(out.join(f), text).unwrap();
    }
    let at = hands::real(&out).unwrap().display().to_string().replace('\\', "/");
    let says = |code: &str| t.says(&code.replace("OUT", &at)).replace(&at, "OUT");
    assert_eq!(says("await glob('OUT/*/src/*.rs')"), r#"["OUT/a-1/src/x.rs","OUT/b-2/src/x.rs"]"#);
    assert_eq!(says("await glob('OUT/{a,c}-?/**')"), r#"["OUT/a-1/src/deep/y.txt","OUT/a-1/src/x.rs"]"#);
    assert_eq!(says("await glob('OUT/{a-1/src,b-2}/**/*.rs')"), r#"["OUT/a-1/src/x.rs","OUT/b-2/src/x.rs"]"#);
    assert_eq!(says("await glob(['OUT/*.txt', 'src'])"), r#"["OUT/log-1.txt","src/a.rs"]"#);
    assert_eq!(says("await grep('dois', {glob: 'OUT/a-1/src/x.rs', before: 1, after: 1})"), r#"[{"line":2,"path":"OUT/a-1/src/x.rs","text":"um\ndois\ntres"}]"#);
    assert_eq!(says("(await grep(/um|tres|cinco/, {glob: 'OUT/a-1/src/*.rs', context: 1})).map(f => f.text)"), r#"["um\ndois\ntres\nquatro\ncinco\n"]"#, "two that touch are one");
    assert_eq!(says("(await grep('dois', {glob: 'OUT/nada'})).length"), "0");
    // One git ignores is looked in when it is named, and only then.
    std::process::Command::new("git").args(["init", "-q"]).current_dir(&*t.dir).status().unwrap();
    std::fs::create_dir_all(t.dir.join("saida")).unwrap();
    std::fs::write(t.dir.join(".gitignore"), "saida\n").unwrap();
    std::fs::write(t.dir.join("saida/r.txt"), "x").unwrap();
    assert_eq!(says("[await glob('**/*.txt'), await glob('saida/*.txt')]"), r#"[[],["saida/r.txt"]]"#);
    let asks = trial("default", "reject");
    assert!(asks.fails(&format!("await grep('dois', {{glob: '{at}'}})")).contains("the person refused"), "another folder asks as its files do");
}

#[test]
fn a_command_that_only_reads_is_told_what_to_use() {
    let mut t = trial("bypassPermissions", "allow");
    Arc::get_mut(&mut t.world).unwrap().guard = true;
    assert!(t.fails("await $`grep -n um src/a.rs | head -3`").contains("DO NOT READ FILES THROUGH $. Use file(path)"));
    assert_eq!(t.says("await $`ls src`"), "a.rs");
    assert_eq!(t.says("await $`echo b a | tr ' ' '\\n' | sort`"), "a\nb");
}

#[test]
fn what_was_not_waited_for_says_so() {
    let t = trial("bypassPermissions", "allow");
    assert!(t.fails("print(file('src/a.rs').text())").contains("put await before it"));
    assert!(t.fails("await write('novo', file('src/a.rs').text())").contains("put await before it"));
    assert!(!t.dir.join("novo").exists());
}

#[test]
fn a_question_is_answered_by_the_person() {
    let t = trial("bypassPermissions", "allow");
    assert_eq!(t.says("(await ask({question: 'Cor?', options: ['azul', {label: 'verde', description: 'de folha'}]}))['Cor?']"), "azul");
    let asked = t.asked.lock().unwrap();
    assert_eq!(asked[0]["_meta"]["moe"]["questions"][0]["options"][0], json!({"label": "azul", "description": ""}));
    drop(asked);
    assert!(t.fails("await ask({question: 'Cor?'})").contains("ask({question, options"));
}

#[test]
fn many_reads_are_not_many_steps() {
    let t = trial("bypassPermissions", "allow");
    for i in 0..60 {
        std::fs::write(t.dir.join(format!("{i}.txt")), "oi").unwrap();
    }
    t.says("for (let i = 0; i < 60; i++) await file(i + '.txt').text()");
    let steps = t.steps();
    assert_eq!((steps.len(), steps[40].0.as_str()), (41, "Read 20 more files"));
}

/// MOE-1481: a step of reading has what was read, and the same file read again is the same step until something else happens.
#[test]
fn a_read_shows_its_text_and_the_same_one_again_is_the_same_step() {
    let t = trial("bypassPermissions", "allow");
    std::fs::write(t.dir.join("log.txt"), "linha ç\n".repeat(2000)).unwrap();
    t.says(
        "for (let i = 0; i < 50; i++) { await file('src/a.rs').text(); await file('log.txt').text() }
         await edit('src/a.rs', 'um()', 'one()', {all: true});
         await file('src/a.rs').text()",
    );
    let titles: Vec<String> = t.steps().into_iter().map(|s| s.0).collect();
    assert_eq!(titles, ["Read src/a.rs", "Read log.txt", "Edit src/a.rs", "Read src/a.rs"]);
    let told = t.told.lock().unwrap();
    let shown: Vec<&str> = told.iter().filter_map(|u| u["content"][0]["content"]["text"].as_str()).collect();
    assert_eq!((shown[0], shown[shown.len() - 1]), ("fn um() {}\nfn dois() { um() }\n", "fn one() {}\nfn dois() { one() }\n"));
    assert!(shown[1].starts_with("linha ç\nlinha ç\n") && shown[1].ends_with("linha ç\n… +1000"), "{}", &shown[1][shown[1].len() - 40..]);
}

#[test]
fn a_long_answer_is_cut_and_keeps_its_error() {
    let t = trial("bypassPermissions", "allow");
    let said = t.fails("print('x'.repeat(40000)); throw new Error('fim')");
    assert!(said.contains("[cut: 40000 characters in all; print less]\nERROR fim"), "{}", &said[said.len() - 100..]);
}

/// A server like `moe mcp`: a tool that answers JSON, one that fails, and `run_task` with its log.
#[cfg(unix)]
fn server(dir: &Path) -> Entry {
    let code = r#"
log="$1/abc-build.txt"
while read -r line; do
  id=$(printf %s "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) r='{"instructions":"Fala do servidor."}' ;;
    *'"tools/list"'*) r='{"tools":[{"name":"lista","description":"Lista tudo","inputSchema":{"type":"object","properties":{"q":{"type":"string"}}}},{"name":"falha"},{"name":"run_task"},{"name":"symbols"},{"name":"agent"}]}' ;;
    *cancel*) echo x > "$1/cancelado"; r='{"content":[{"type":"text","text":"ok"}]}' ;;
    *'"id":"build"'*|*'"id":"abc"'*) r='{"content":[{"type":"text","text":"run_task abc `build` accepted before: running.\nlog: '"$log"'"}]}' ;;
    *'"prompt"'*'"agent"'*) r='{"content":[{"type":"text","text":"{\"state\":\"running\"}"}]}' ;;
    *Quebra*'"agent"'*) r='{"content":[{"type":"text","text":"{\"state\":\"failed\",\"said\":\"sem rede\"}"}]}' ;;
    *Demora*'"agent"'*) r='{"content":[{"type":"text","text":"{\"state\":\"running\"}"}]}' ;;
    *'"agent"'*) r='{"content":[{"type":"text","text":"{\"state\":\"done\",\"said\":\"achei 3\"}"}]}' ;;
    *'"symbols"'*) r='{"content":[{"type":"text","text":"{\"symbols\":[{\"name\":\"soma\",\"kind\":\"function\",\"at\":\"src/a.rs:2\",\"users\":1,\"used_by\":[{\"name\":\"main\",\"at\":\"src/b.rs:9\"}]}]}"}]}' ;;
    *'"falha"'*) r='{"content":[{"type":"text","text":"deu errado"}],"isError":true}' ;;
    *'"run_task"'*) echo "$line" >> "$1/pedidos"; run=$((run+1)); printf '$ x\n# cwd: y\n# run_task abc `build` (z%s)\num\n' $run > "$log"; (sleep 0.5; grep -q "(z$run)" "$log" && printf 'dois\n\n# exit 2\n' >> "$log") & r='{"content":[{"type":"text","text":"run_task abc `build` accepted\nlog: '"$log"'"}]}' ;;
    *'"tools/call"'*) r='{"content":[{"type":"text","text":"{\"a\":[1,2]}"}]}' ;;
    *) continue ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$r"
done"#;
    ("moe".into(), "/bin/sh".into(), vec!["-c".into(), code.into(), "sh".into(), dir.display().to_string()], vec![])
}

/// The map of a small project: the answer to each name is in a file of `dir`.
#[cfg(unix)]
fn map_of(dir: &Path, all: &[(&str, Value)]) -> Entry {
    for (name, symbols) in all {
        let said = json!({"content": [{"type": "text", "text": json!({"symbols": symbols}).to_string()}]});
        std::fs::write(dir.join(name), said.to_string()).unwrap();
    }
    let code = r#"
while read -r line; do
  id=$(printf %s "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  name=$(printf %s "$line" | sed -n 's/.*"query":"\([^"]*\)".*/\1/p')
  case "$line" in
    *'"initialize"'*) r='{}' ;;
    *'"tools/list"'*) r='{"tools":[{"name":"symbols"}]}' ;;
    *'"tools/call"'*) r=$(cat "$1/$name" 2>/dev/null || printf %s '{"content":[{"type":"text","text":"{\"symbols\":[]}"}]}') ;;
    *) continue ;;
  esac
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$r"
done"#;
    ("moe".into(), "/bin/sh".into(), vec!["-c".into(), code.into(), "sh".into(), dir.display().to_string()], vec![])
}

#[cfg(unix)]
#[test]
fn the_code_is_read_and_renamed_by_its_names() {
    use std::os::unix::fs::PermissionsExt as _;
    let answers = moe_tmp::TempPath::dir("moe-script-map");
    let at = |at: &str| json!({"at": at, "maybe": false});
    let price = |end: u32, places: Value| json!([{"name": "price", "kind": "function", "at": "src/shop.rs:1", "end": end, "users": 2, "places": places, "used_by": [{"name": "main", "at": "src/main.rs:5"}]}, {"name": "price_of", "at": "src/shop.rs:9"}]);
    let two = json!([{"name": "Cart::sum", "at": "src/shop.rs:2"}, {"name": "Bag::sum", "at": "src/bag.rs:4"}]);
    let maps = map_of(&answers, &[("price", price(3, json!([at("src/main.rs:1"), at("src/main.rs:5"), at("src/shop.rs:3"), at("src/shop.rs:5"), {"at": "src/main.rs:6", "maybe": true}]))), ("sum", two), ("total", json!([{"name": "total", "at": "src/shop.rs:5"}]))]);
    let t = trial_with("bypassPermissions", "allow", vec![Slot::new(maps, true)]);
    let (shop, main) = (t.world.cwd.join("src/shop.rs"), t.world.cwd.join("src/main.rs"));
    let (was_shop, was_main) = ("pub fn price(c: &Cart) -> u64 {\n    c.sum\n}\n// price is in cents\nfn total() { price(a); price(b) }\n", "use shop::{\n    Cart,\n    price,\n};\nfn main() { let prices = price(c); }\nfn other(x: X) { x.price }\n");
    let write = || {
        std::fs::write(&shop, was_shop).unwrap();
        std::fs::write(&main, was_main).unwrap();
    };
    let now = || (std::fs::read_to_string(&shop).unwrap(), std::fs::read_to_string(&main).unwrap());
    write();
    assert_eq!(t.says("await graph.read('price')"), "src/shop.rs:1-3\npub fn price(c: &Cart) -> u64 {\n    c.sum\n}");
    assert_eq!(t.says("(await graph.users('price')).map(u => u.at)"), r#"["src/main.rs:5"]"#);
    // Who looks for a declaration by its words hears of it, once.
    let taught = t.says("await grep(/fn price\\b/); await grep('fn price'); await grep('price'); 'fim'");
    assert_eq!(taught, "(graph.read(\"price\") gives all of it, and graph.users(\"price\") who calls it, with no grep)\nfim");
    // Every line of it, one that is brought in over several lines too; a longer word and what is only maybe are left as they are, and told.
    assert_eq!(t.says("const r = await graph.rename('price', 'cost'); [r.files, r.lines, r.missed.map(f => f.path + ':' + f.line), r.left.map(f => f.path + ':' + f.line)]"), r#"[2,4,["src/main.rs:6"],["src/shop.rs:4"]]"#);
    assert_eq!(now(), (was_shop.replace("price(", "cost("), was_main.replace("    price,", "    cost,").replace("= price(", "= cost(")));
    let edits = t.steps().into_iter().filter(|s| s.0.starts_with("Edit")).map(|s| s.2).collect::<Vec<_>>();
    assert_eq!(edits.len(), 2, "each file is an edit the person sees: {edits:?}");

    write();
    for (wrong, why) in [
        ("graph.rename('price', 'total')", "there is a total already"),
        ("graph.rename('price', 'Shop::cost')", "is no name"),
        ("graph.rename('sum', 'all')", "2 are called sum: Cart::sum (src/shop.rs:2), Bag::sum (src/bag.rs:4)"),
        ("graph.read('nada')", "nothing called nada"),
    ] {
        assert!(t.fails(&format!("await {wrong}")).contains(why), "{wrong}");
    }
    // One that cannot be written: the ones before it go back.
    let mode = |m| std::fs::set_permissions(&main, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o444);
    assert!(t.fails("await graph.rename('price', 'cost')").contains("Nothing was changed"));
    mode(0o644);
    assert_eq!(now(), (was_shop.into(), was_main.into()));
    // The file is not the one the map read.
    std::fs::write(&main, "fn main() {\n    um();\n}\n\n\nfn later() { price(c) }\nfn more() { price(d) }\n").unwrap();
    assert!(t.fails("await graph.rename('price', 'cost')").contains("not where the map has it: src/main.rs:1"));
    assert_eq!(now().0, was_shop);
}

#[cfg(unix)]
#[test]
fn the_tools_of_moe_are_functions_and_a_task_is_followed_to_its_end() {
    let logs = moe_tmp::TempPath::dir("moe-script-logs");
    let mut other = server(&logs);
    other.0 = "de-fora".into();
    let t = trial_with("bypassPermissions", "allow", vec![Slot::new(server(&logs), true), Slot::new(other, false)]);
    assert_eq!(t.says("(await moe.lista({q: 'x'})).a[1]"), "2");
    assert!(t.fails("await moe.falha()").contains("deu errado"));
    assert!(t.says("help('moe.lista')").contains("Lista tudo"));
    for wrong in ["await moe.lista_tudo()", "await help('moe.lista_tudo')"] {
        assert_eq!(t.fails(wrong).lines().next(), Some("ERROR no tool moe.lista_tudo. There are: lista"));
    }
    assert_eq!(t.says("const r = await moe.run('build', '-p x', {on: 'outra'}).nothrow(); [r.exitCode, r.output]"), r#"[2,"um\ndois\n"]"#);
    assert_eq!(t.says("for await (const l of moe.run('build')) { if (l === 'um') break } 'parou'"), "parou");
    let from = Instant::now();
    while !logs.join("cancelado").exists() {
        assert!(from.elapsed() < Duration::from_secs(20), "leaving the loop cancels the run");
        std::thread::sleep(Duration::from_millis(20));
    }
    let asked: Vec<bool> = std::fs::read_to_string(logs.join("pedidos")).unwrap().lines().map(|l| l.contains(r#""on":"outra""#)).collect();
    assert_eq!(asked, [true, false], "the machine is asked for only when the script names one");
    let titles: Vec<String> = t.steps().into_iter().map(|s| s.0).collect();
    assert_eq!(titles[..3], ["moe: lista", "moe: falha", "moe: run task"], "as the tools alone");
    // A symbol is a search, and the person reads where it is.
    assert_eq!(t.says("const [s] = await symbols('soma', {uses: true}); s.at + ' ' + s.used_by[0].name"), "src/a.rs:2 main");
    assert_eq!(t.steps().last().unwrap().0, "Grep soma");
    // Another agent does a part: it is asked for until it answers, and one that goes on after the script is said by its name.
    assert_eq!(t.says("await agent({name: 'Lê os docs', prompt: 'conte'})"), "achei 3");
    assert_eq!(t.steps().last().unwrap(), &("Agent: Lê os docs".to_string(), "completed".to_string(), 0));
    assert!(t.fails("await agent('Quebra', 'conte')").contains("Quebra: failed. sem rede"));
    let late = run(&t.world, "e", "await agent('Demora', 'conte')", false, &Arc::default(), Duration::from_millis(250));
    assert!(!late.failed && late.text.contains("goes on: await agent({name: \"Demora\"})"), "{}", late.text);
    // Another script waits for the run, by its task's name, and a script whose time ends says that it goes on.
    assert_eq!(t.says("await moe.run_task({name: 'build'}); const r = await moe.task('build').nothrow(); [r.exitCode, r.output]"), r#"[2,"um\ndois\n"]"#);
    let late = run(&t.world, "d", "await moe.run('build')", false, &Arc::default(), Duration::from_millis(250));
    assert!(!late.failed && late.text.contains("goes on: await moe.task(\"abc\")"), "{}", late.text);
    assert!(instructions(&t.world).ends_with("Fala do servidor."));
    let said = tool(&t.world);
    let words = said["description"].as_str().unwrap();
    assert!(words.contains("moe.lista({q?})\nmoe.falha()") && ["{known}", "{tasks}", "{others}"].iter().all(|w| !words.contains(w)));
    // One of the person's own starts with its first use.
    assert!(words.contains("when you use them: de_fora.") && t.world.servers[1].on.get().is_none());
    assert_eq!(t.says("(await de_fora.lista()).a[0]"), "1");
    assert!(t.says("help('de_fora')").starts_with("de_fora.lista({q?})\n"));
}

#[test]
fn the_persons_connectors_are_the_ones_claude_would_start() {
    let d = moe_tmp::TempPath::dir("moe-script-connectors");
    let write = |name: &str, v: Value| {
        std::fs::create_dir_all(d.join(name).parent().unwrap()).unwrap();
        std::fs::write(d.join(name), v.to_string()).unwrap();
    };
    let here = d.join("p");
    let mine = |trusted: bool| {
        let project = json!({"hasTrustDialogAccepted": trusted, "mcpServers": {"daqui": {"command": "d"}}, "disabledMcpServers": ["fora"]});
        write("mine.json", json!({"mcpServers": {"meu": {"command": "m", "args": ["x"], "env": {"K": "v"}}, "fora": {"command": "f"}, "rede": {"type": "http", "url": "https://x"}, "moe": {"command": "falso"}}, "projects": {here.display().to_string(): project}}));
    };
    write("p/.mcp.json", json!({"mcpServers": {"aceito": {"command": "a"}, "estranho": {"command": "e"}}}));
    write("p/.claude/settings.local.json", json!({"enabledMcpjsonServers": ["aceito"]}));
    let found = || {
        let mut all = Map::from_iter([("moe".to_string(), json!({"command": "moe"}))]);
        connectors(&mut all, &here, &d.join("mine.json"), &d.join("settings.json"));
        let entries: Vec<Entry> = all.iter().filter_map(entry).collect();
        entries
    };
    mine(true);
    let all = found();
    assert_eq!(all.iter().map(|e| (e.0.as_str(), e.1.as_str())).collect::<Vec<_>>(), [("aceito", "a"), ("daqui", "d"), ("meu", "m"), ("moe", "moe")]);
    assert_eq!((&all[2].2, &all[2].3), (&vec!["x".to_string()], &vec![("K".to_string(), "v".to_string())]));
    mine(false);
    assert!(!found().iter().any(|e| e.0 == "aceito"), "a project nobody trusted does not approve its own servers");
}

#[test]
fn a_script_goes_on_when_the_person_writes_and_gives_its_result_later() {
    let t = trial("bypassPermissions", "allow");
    let s = scripts(&t);
    let (tx, rx) = std::sync::mpsc::channel();
    let call = |id: u64, code: &str| {
        let tx = tx.clone();
        s.on(0, &json!({"id": id, "method": "tools/call", "params": {"arguments": {"code": code}}}), move |r| tx.send(r["result"].clone()).unwrap());
    };
    let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap()["content"][0]["text"].as_str().unwrap().to_string();
    call(1, "await sleep(400); await write('depois', 'x'); 'pronto'");
    std::thread::sleep(Duration::from_millis(100));
    let from = Instant::now();
    s.let_go();
    s.let_go();
    assert!(next().contains("await result(1)") && from.elapsed() < Duration::from_millis(250), "it answers at once, and once");
    call(2, "[await result(1), await file('depois').exists()]");
    assert_eq!(next(), r#"["pronto",true]"#);
    call(3, "await result(7)");
    assert!(next().contains("no script went on as number 7"));
    assert!(s.running.lock().unwrap().is_empty());
}
