//! Card #561 (series of #541, ADR 0067, 0068, 0053): the board and admin tools and `start_session` are one handler for the app and the daemon.
//!
//! "The app" is what its `handle_mcp_step` does for a shared tool: `Host::mcp_prepare`, then `serve_prepared` on the Host handle. "The daemon" is
//! `moe_daemon::mcp::handle`. Each test builds two identical sides (a Host, a temporary git project with a fake gate script, a coordinator
//! session), runs the same calls through each door and compares what the caller was told and what the database and the project hold after.
//! Only the in-memory store and temporary directories; no agent starts (the engine is put to sleep, so a prompt only queues), no clock.

use std::path::Path;

use futures::StreamExt as _;
use moe_acp::AgentKind;
use moe_core::Level;
use moe_daemon::mcp::handle;
use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::{Change, Host};
use moe_host::mcp_serve::serve_prepared;
use moe_host::orchestra::project_key;
use serde_json::{Value, json};

fn git(d: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").current_dir(d).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[derive(Clone, Copy, Debug)]
enum Door {
    App,
    Daemon,
}

struct Side {
    door: Door,
    dir: moe_tmp::TempPath,
    h: HostHandle,
    _actor: HostActor,
    boss: String,
    worker: String,
    hub: moe_host::hub::Hub,
}

impl Side {
    /// A repo on `main` whose gate is a script that appends to `ran.txt`, known to Moe with `main` as its base branch.
    fn new(door: Door, tag: &str) -> Self {
        let dir = moe_tmp::TempPath::new(&format!("moe-561-{tag}-{door:?}"), "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".moe")).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        // The merge commit is made by the code under test, not by `git()` above: a runner without a global identity (CI) needs it in the repo.
        for kv in [["user.name", "t"], ["user.email", "t@t"], ["commit.gpgsign", "false"]] {
            git(&dir, &["config", kv[0], kv[1]]);
        }
        std::fs::write(dir.join(".moe/worktree.toml"), "gates = 'sh gate.sh'\nmin_free_gb = 0\n").unwrap();
        std::fs::write(dir.join("gate.sh"), "echo ran >> ran.txt\n").unwrap();
        std::fs::write(dir.join(".gitignore"), "ran.txt\n").unwrap();
        std::fs::write(dir.join("a"), "a").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-qm", "a"]);
        moe_host::orchestra::set_base_branch(&dir, "main");
        // Card numbers above 100 never collide with an epoch, a count or a thread number in the answers.
        moe_host::store::with("test: burn ids", |db| {
            for _ in 0..100 {
                db.add_card(&moe_db::NewCard { project: "/tmp/p-561-burn".into(), title: "burn".into(), ..Default::default() })?;
            }
            Ok(())
        });
        let (boss, worker) = (format!("boss-{tag}-{door:?}"), format!("kid-{tag}-{door:?}"));
        let mut host = Host::new();
        for (key, role) in [(&boss, "coordinator"), (&worker, "worker")] {
            let id = host.insert_session(AgentKind::Claude, dir.to_path_buf(), None, None, Level::Off, "default");
            let s = host.session_mut(id).unwrap();
            s.key.clone_from(key);
            s.role = role.into();
        }
        // The fake agent: the engine is asleep, so no process starts and a prompt only waits in the queue.
        host.sleeps.put(&moe_core::sleep::key("claude", None), i64::MAX / 2);
        let actor = HostActor::start(host);
        let h = actor.handle();
        moe_host::store::flush();
        Self { door, dir, h, _actor: actor, boss, worker, hub: moe_host::hub::Hub::default() }
    }

    fn call(&self, from: &str, tool: &str, args: Value) -> Result<String, String> {
        match self.door {
            Door::App => {
                let (t, a, f) = (tool.to_string(), args.clone(), from.to_string());
                let prep = self.h.test_call("prepare", move |host| host.mcp_prepare(&t, &a, Some(&f), None)).expect("the actor answers");
                futures::executor::block_on(serve_prepared(self.h.clone(), tool.into(), args, prep)).map_or_else(|| Err("not served".into()), |s| s.text)
            }
            Door::Daemon => handle(&self.h, &self.hub, &moe_mcp::Request { tool: tool.into(), args, from: Some(from.into()), token: None }),
        }
    }

    fn boss(&self, tool: &str, args: Value) -> Result<String, String> {
        self.call(&self.boss.clone(), tool, args)
    }

    fn cache(&self, id: i64) {
        let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
        self.h.test_call("cache", move |host| host.put_card_in_cache(&card)).unwrap();
    }

    /// What a caller reads or the database holds, with this side's folder, card numbers and commit ids taken out so the two sides compare.
    fn norm(&self, text: &str, _ids: &[i64]) -> String {
        let dir = self.dir.display().to_string();
        let mut t = text.replace(&dir, "<P>").replace(&dir.replace("/private", ""), "<P>");
        if let Some(name) = self.dir.file_name() {
            t = t.replace(&*name.to_string_lossy(), "<P>");
        }
        // The project's code, which comes from this side's folder.
        if let Some(code) = self.cards().first().and_then(|c| c.project_code.clone()) {
            t = t.replace(&format!("{code}-"), "<C>-");
        }
        // Card numbers: every run of digits that is one of this side's ids (they all start above 100, so no other number collides).
        let ids = self.ids();
        // The worktree folder carries the project's name and a hash of its path.
        let t = t.replace("<P>-", "<P>\u{1}").split('\u{1}').enumerate().map(|(n, part)| if n == 0 { part.to_string() } else { part.trim_start_matches(|c: char| c.is_ascii_hexdigit()).to_string() }).collect::<String>();
        let chars: Vec<char> = t.chars().collect();
        let (mut swapped, mut i) = (String::new(), 0);
        while i < chars.len() {
            let run = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            let word = i > 0 && chars[i - 1].is_ascii_alphanumeric();
            if run > 0 && !word && !chars.get(i + run).is_some_and(char::is_ascii_alphanumeric) && chars[i..i + run].iter().collect::<String>().parse::<i64>().is_ok_and(|n| ids.contains(&n)) {
                swapped.push('N');
                i += run;
            } else if run > 0 {
                swapped.extend(&chars[i..i + run]);
                i += run;
            } else {
                swapped.push(chars[i]);
                i += 1;
            }
        }
        let t = swapped;
        // The new worker's session key, in the lease's note.
        let t = t.split("leased to ").enumerate().map(|(n, part)| if n == 0 { part.to_string() } else { format!("leased to <key>{}", part.trim_start_matches(|c: char| c.is_ascii_hexdigit())) }).collect::<String>();
        // Card #824: a gate's log file is named after a fresh run id (`<id>-gate-...txt`).
        let t = t.replace(r"\\<P>\\", "/<P>/").split("/<P>/").enumerate().map(|(n, part)| if n == 0 { part.to_string() } else { format!("/<P>/{}", part.split_once("-gate-").map_or_else(|| part.to_string(), |(_, rest)| format!("<run>-gate-{rest}"))) }).collect::<String>();
        // 40-hex commit ids.
        let bytes: Vec<char> = t.chars().collect();
        let (mut out, mut i) = (String::new(), 0);
        while i < bytes.len() {
            let run = bytes[i..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
            if run >= 40 && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
                out.push_str("<sha>");
                i += run;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        out
    }

    fn cards(&self) -> Vec<moe_db::Card> {
        moe_host::store::flush();
        let key = project_key(&self.dir);
        moe_host::store::with("test: cards", move |db| db.cards(Some(&key))).unwrap()
    }

    /// The project's cards and their logs, ids and folder taken out.
    fn db_state(&self) -> Vec<String> {
        let cards = self.cards();
        let ids: Vec<i64> = cards.iter().map(|c| c.id).collect();
        let mut out = vec![];
        for c in &cards {
            let deps = moe_host::store::with("test: deps", |db| db.card_deps(c.id)).unwrap().len();
            let events = moe_host::store::with("test: events", |db| db.events(c.id)).unwrap().into_iter().map(|e| format!("{}:{}", e.kind, e.text)).collect::<Vec<_>>();
            let line = format!("{} | {} | {} | urgent={} | deps={deps} | epoch={} | branch={:?} | {events:?}", c.title, c.lane, c.spec, c.urgent, c.lease_epoch, c.branch.as_deref().map(|b| b.replace(&c.id.to_string(), "N")));
            out.push(self.norm(&line, &ids));
        }
        out.push(format!("base={:?}", moe_host::orchestra::base_branch(&self.dir)));
        out
    }

    fn ids(&self) -> Vec<i64> {
        self.cards().iter().map(|c| c.id).collect()
    }
}

fn both(tag: &str) -> (Side, Side) {
    (Side::new(Door::App, tag), Side::new(Door::Daemon, tag))
}

fn compare(app: &[String], daemon: &[String]) {
    assert_eq!(app.len(), daemon.len());
    for (a, d) in app.iter().zip(daemon) {
        assert_eq!(a, d);
    }
}

/// The inbox card with its consequences report on file (so the gate does not need the claude CLI).
fn inbox_card(s: &Side, title: &str) -> i64 {
    let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project_key(&s.dir), title: title.into(), spec: "do it".into(), ..Default::default() })).expect("card added");
    let card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
    let (rev, json) = (moe_host::orchestra::consequences::spec_key(&card), serde_json::to_string(&moe_core::consequences::Report::default()).unwrap());
    moe_host::store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &json)).expect("report stored");
    s.cache(id);
    id
}

// ---- the board tools ----

/// The board tools (add, decide, list, link a design, reply to a design thread) and the base branch: the same answers, the same cards, logs and settings.
#[test]
fn the_board_tools_answer_and_write_the_same_in_the_app_and_the_daemon() {
    let run = |s: &Side| -> Vec<String> {
        let mut said = vec![];
        let mut log = |s2: &Side, r: Result<String, String>, ids: &[i64]| said.push(format!("{:?}", r.map(|t| s2.norm(&t, ids)).map_err(|t| s2.norm(&t, ids))));
        let first = s.boss("board_add", json!({"title": "first", "spec": "the spec"}));
        log(s, first, &[]);
        let a = s.ids()[0];
        let second = s.boss("board_add", json!({"title": "second", "urgent": true, "depends_on": [a], "budget_tokens": 5}));
        log(s, second, &[a, a + 1]);
        let no_title = s.boss("board_add", json!({"spec": "x"}));
        log(s, no_title, &[]);
        let ids = s.ids();
        for id in &ids {
            s.cache(*id);
        }
        let decided = s.boss("board_decide", json!({"card": a, "text": "go with B"}));
        log(s, decided, &ids);
        let no_text = s.boss("board_decide", json!({"card": a}));
        log(s, no_text, &ids);
        let no_card = s.boss("board_decide", json!({"text": "x"}));
        log(s, no_card, &ids);
        let listed = s.boss("board_list", json!({}));
        log(s, listed, &ids);
        let wrong_state = s.boss("board_list", json!({"lane": "inbox"}));
        log(s, wrong_state, &ids);
        for bad in [json!({"card": a}), json!({"card": a, "design": []}), json!({"card": a, "design": [{"doc": "d"}]}), json!({"card": 99_999, "design": [{"doc": "d", "frame": 1}]})] {
            let r = s.boss("board_link_design", bad);
            log(s, r, &ids);
        }
        let linked = s.boss("board_link_design", json!({"card": a, "design": [{"doc": "no-such-doc", "frame": 1}]}));
        log(s, linked, &ids);
        for bad in [json!({"card": a}), json!({"card": a, "thread": 3}), json!({"card": 99_999, "thread": 3, "text": "hi"})] {
            let r = s.boss("board_design_reply", bad);
            log(s, r, &ids);
        }
        // A worker may only answer on its own card (it has none).
        let r = s.call(&s.worker.clone(), "board_design_reply", json!({"card": a, "thread": 3, "text": "hi"}));
        log(s, r, &ids);
        let unknown = s.boss("set_base_branch", json!({"branch": "nope"}));
        log(s, unknown, &ids);
        let missing = s.boss("set_base_branch", json!({}));
        log(s, missing, &ids);
        git(&s.dir, &["branch", "develop"]);
        let set = s.boss("set_base_branch", json!({"branch": " develop "}));
        log(s, set, &ids);
        let worker_add = s.call(&s.worker.clone(), "board_add", json!({"title": "from a worker"}));
        log(s, worker_add, &ids);
        said.extend(s.db_state());
        said
    };
    let (app, daemon) = both("board");
    compare(&run(&app), &run(&daemon));
}

#[test]
fn adr_writes_the_same_file_and_reservation_in_the_app_and_the_daemon() {
    let run = |s: &Side| -> Vec<String> {
        let mut said = vec![];
        let missing = s.boss("adr", json!({"decision": "x"}));
        said.push(format!("{missing:?}"));
        let ok = s.boss("adr", json!({"title": "Use B", "decision": "We use B.", "context": "because"}));
        said.push(s.norm(&ok.clone().unwrap_or_else(|e| e), &[]));
        let docs: Vec<String> = std::fs::read_dir(s.dir.join("docs/adr")).map_or_else(|_| vec![], |d| d.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect());
        said.push(format!("{docs:?}"));
        let rel = s.boss("adr", json!({"release": 7}));
        said.push(format!("{rel:?}"));
        let worker = s.call(&s.worker.clone(), "adr", json!({"release": 1}));
        said.push(format!("{worker:?}"));
        let no_card = s.call(&s.worker.clone(), "adr", json!({"title": "w", "decision": "d"}));
        said.push(format!("{no_card:?}"));
        said
    };
    let (app, daemon) = both("adr");
    let (a, d) = (run(&app), run(&daemon));
    compare(&a, &d);
    assert!(a[1].starts_with("ADR 0001 written"), "{a:?}");
    assert!(a[3].contains("not reserved"), "{a:?}");
}

#[test]
fn spawn_worker_makes_the_same_worker_and_lease_in_the_app_and_the_daemon() {
    let run = |s: &Side| -> Vec<String> {
        let mut said = vec![];
        let id = inbox_card(s, "the card");
        let ids = [id];
        let norm = |r: Result<String, String>| -> String {
            let r = r.map(|t| {
                let mut v: Value = serde_json::from_str(&t).unwrap_or(Value::String(t.clone()));
                if let Some(o) = v.as_object_mut() {
                    o.remove("session_id");
                }
                v.to_string()
            });
            s.norm(&format!("{r:?}"), &ids)
        };
        said.push(norm(s.boss("spawn_worker", json!({"card": id}))));
        said.push(norm(s.call(&s.worker.clone(), "spawn_worker", json!({"card": id, "brief": "x"}))));
        said.push(norm(s.boss("spawn_worker", json!({"card": 99_999, "brief": "x"}))));
        said.push(norm(s.boss("spawn_worker", json!({"card": id, "brief": "make it so"}))));
        said.push(norm(s.boss("spawn_worker", json!({"card": id, "brief": "again"}))));
        s.h.test_read("barrier", |_| ()).unwrap();
        let workers = s.h.test_read("workers", move |host| host.sessions.iter().filter(|w| w.card_id == Some(id)).map(|w| (w.role.clone(), w.title.clone())).collect::<Vec<_>>()).unwrap();
        said.push(s.norm(&format!("{workers:?}"), &ids));
        said.extend(s.db_state());
        said
    };
    let (app, daemon) = both("spawn");
    let (a, d) = (run(&app), run(&daemon));
    compare(&a, &d);
    assert!(a[3].contains("epoch\\\":1"), "the first spawn leased the card: {a:?}");
    assert!(a[0].contains("brief is required"), "{a:?}");
}

/// A ready card with a branch, the revision its report was made on, and a fake gate script: the integrate merges, runs the gate once, and the card is done.
#[test]
fn integrate_merges_runs_the_fake_gate_and_ends_the_same_in_the_app_and_the_daemon() {
    let run = |s: &Side| -> Vec<String> {
        let mut said = vec![];
        git(&s.dir, &["checkout", "-q", "-b", "feat"]);
        std::fs::write(s.dir.join("b"), "b").unwrap();
        git(&s.dir, &["add", "b"]);
        git(&s.dir, &["commit", "-qm", "b"]);
        git(&s.dir, &["checkout", "-q", "main"]);
        let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: project_key(&s.dir), title: "ready".into(), ..Default::default() })).unwrap();
        let mut card = moe_host::store::with("test: card", |db| db.card(id)).unwrap();
        card.lane = "ready".into();
        card.branch = Some("feat".into());
        let revision = moe_host::orchestra::consequences::DiffRevision::for_branches(&s.dir, "main", "feat").unwrap();
        // A common report (card #618): no mark means sensitive, and a held card would never integrate here.
        let (key, json) = (revision.key(), serde_json::to_string(&moe_core::consequences::Report { sensitive: Some(false), ..Default::default() }).unwrap());
        moe_host::store::with("test: report", move |db| db.set_consequences(id, "diff", &key, &json)).unwrap();
        let ids = [id];
        said.push(s.norm(&format!("{:?}", s.boss("integrate", json!({}))), &ids));
        said.push(s.norm(&format!("{:?}", s.boss("integrate", json!({"card": 99_999}))), &ids));
        let mut changes = s.h.test_call("subscribe", |host| host.changes.subscribe()).unwrap();
        s.h.test_call("ready", move |host| {
            host.put_card_in_cache(&card);
            host.consequences.resolved.insert(id, revision);
        })
        .unwrap();
        said.push(s.norm(&format!("{:?}", s.boss("integrate", json!({"card": id}))), &ids));
        let done = loop {
            let Some(Change::Done) = futures::executor::block_on(changes.next()) else { continue };
            let done = s.h.test_read("take", Host::take_done).unwrap();
            if !done.integrated.is_empty() {
                break done;
            }
        };
        said.push(format!("{:?}", done.card_moves.iter().map(|m| m.card.lane.clone()).collect::<Vec<_>>()));
        said.push(format!("merged={} gate_runs={}", s.dir.join("b").exists(), std::fs::read_to_string(s.dir.join("ran.txt")).map_or(0, |t| t.lines().count())));
        said.extend(s.db_state());
        said
    };
    let (app, daemon) = both("integrate");
    let (a, d) = (run(&app), run(&daemon));
    compare(&a, &d);
    assert!(a[2].contains("integrating card"), "{a:?}");
    assert!(a.iter().any(|l| l == "merged=true gate_runs=1"), "{a:?}");
}

// ---- start_session ----

/// `start_session` with and without a prompt: one contract, the same session and the same saved row. Without a prompt no turn starts.
#[test]
fn start_session_with_and_without_a_prompt_reaches_the_same_state_in_the_app_and_the_daemon() {
    let run = |s: &Side| -> Vec<String> {
        let mut said = vec![];
        let sub = s.dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        for args in [json!({"prompt": "do the thing", "title": "T"}), json!({"title": "no prompt"}), json!({"prompt": "in a folder", "cwd": sub.display().to_string()}), json!({})] {
            let r = s.boss("start_session", args).map(|t| {
                let v: Value = serde_json::from_str(&t).unwrap();
                format!("status={} keys={}", v["status"], v.as_object().unwrap().len())
            });
            said.push(format!("{r:?}"));
        }
        let alias = s.boss("spawn_task", json!({"prompt": "alias"})).is_ok();
        said.push(format!("spawn_task={alias}"));
        s.h.test_read("barrier", |_| ()).unwrap();
        let (boss, worker) = (s.boss.clone(), s.worker.clone());
        let mut sessions = s.h.test_read("sessions", move |host| host.sessions.iter().filter(|x| x.key != boss && x.key != worker).map(|x| (x.title.clone(), x.parent, x.agent.code().to_string(), x.cwd.clone(), x.queued.iter().map(|q| q.text.clone()).collect::<Vec<_>>(), x.running, x.t.items.len(), x.key.clone())).collect::<Vec<_>>()).unwrap();
        sessions.sort();
        let keys: Vec<String> = sessions.iter().map(|x| x.7.clone()).collect();
        for x in &sessions {
            said.push(s.norm(&format!("{:?}", (&x.0, x.1, &x.2, &x.3, &x.4, x.5, x.6)), &[]));
        }
        // The saved rows: the database holds the same sessions.
        moe_host::store::flush();
        let mut rows = moe_host::store::with("test: sessions", |db| db.session_rows()).unwrap().into_iter().filter(|r| keys.contains(&r.key)).map(|r| s.norm(&format!("{:?}", (r.title, r.agent, r.cwd, r.parent.is_some(), r.role, r.archived)), &[])).collect::<Vec<_>>();
        rows.sort();
        said.extend(rows);
        said
    };
    let (app, daemon) = both("start");
    let (a, d) = (run(&app), run(&daemon));
    compare(&a, &d);
    assert!(a[0].contains("keys=2"), "{a:?}");
    assert!(a[1].contains("keys=2"), "a prompt is optional: {a:?}");
    // Without a prompt the session has nothing queued and no turn.
    assert!(a.iter().any(|l| l.contains("\"no prompt\"") && l.contains("[]") && l.contains("false, 0")), "{a:?}");
}

// ---- window only ----

/// The tools that need the app's window answer the daemon with a typed error, one per tool, never a panic.
#[test]
fn the_terminal_tools_and_restart_app_are_window_only_in_the_daemon() {
    let s = Side::new(Door::Daemon, "window");
    for tool in ["restart_app", "run_in_terminal", "read_terminal", "open_terminal_tab", "list_terminal_tabs", "stop_terminal_tab"] {
        let err = s.boss(tool, json!({})).unwrap_err();
        assert_eq!(err, format!("{tool} is window only: it needs the Moe app's window, which the daemon does not have"), "{tool}");
        let typed = moe_host::mcp_board::window_only(tool).unwrap_or_else(|| panic!("{tool} is not typed as window only"));
        assert_eq!(typed.tool, tool);
        assert_eq!(typed.to_string(), err);
    }
    assert!(moe_host::mcp_board::window_only("board_list").is_none());
    // A tool nobody serves keeps its own refusal.
    assert!(s.boss("no_such_tool", json!({})).unwrap_err().contains("not available in the daemon"));
}

/// The daemon never starts Autopilot by itself: a Host configured as the daemon does it stays off until a project's setting says `1`.
#[test]
fn autopilot_stays_off_in_a_daemon_host_even_after_the_board_tools_ran() {
    let mut host = Host::new();
    host.headless = true;
    let actor = HostActor::start(host);
    let h = actor.handle();
    let dir = moe_tmp::TempPath::new("moe-561-autopilot-off", "");
    std::fs::create_dir_all(&dir).unwrap();
    let key = project_key(&dir);
    let cwd = dir.to_path_buf();
    let boss = h.test_call("coordinator", move |host| host.insert_session(AgentKind::Claude, cwd, None, None, Level::Off, "default")).unwrap();
    h.test_call("role", move |host| host.session_mut(boss).unwrap().role = "coordinator".into()).unwrap();
    let hub = moe_host::hub::Hub::default();
    let key_s = h.test_read("key", move |host| host.session(boss).unwrap().key.clone()).unwrap();
    let call = |tool: &str, args: Value| handle(&h, &hub, &moe_mcp::Request { tool: tool.into(), args, from: Some(key_s.clone()), token: None });
    let k = key.clone();
    assert!(!h.test_read("off", move |host| host.autopilot_on(Path::new(&k))).unwrap());
    let _ = call("board_add", json!({"title": "x"}));
    let _ = call("board_list", json!({}));
    let k = key.clone();
    assert!(!h.test_read("still off", move |host| host.autopilot_on(Path::new(&k))).unwrap(), "no tool turns it on");
    moe_host::store::set_setting("test: autopilot", &format!("autopilot:{key}"), "1");
    let k = key.clone();
    assert!(h.test_read("on", move |host| host.autopilot_on(Path::new(&k))).unwrap(), "only the project's own setting does");
}
