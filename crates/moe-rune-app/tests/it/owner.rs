//! This app as the owner of the store (ADR 0177). The first test has the owner in its own process, on the store in memory. The other is the
//! real binary on a temporary HOME, with no window; it needs one built apart from the tests, or it says so and stops.

use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_daemon::owner::{App, As, start};
use moe_daemon::remote::{LocalAuth, LocalAuthResult};
use moe_host::actor::HostHandle;
use moe_host::ownership::{Owner, acquire};
use moe_host::ws_client::{WsClient, WsConfig};
use moe_i18n::Lang;
use moe_proto::client::{Client, Link};
use moe_proto::{Command as Ask, ErrorCode, Event, ProtoError, Reply, RequestId};
use serde_json::{Value, json};

use crate::common::alone;

const LONG: Duration = Duration::from_secs(90);

fn until<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + LONG;
    loop {
        if let Some(t) = done() {
            return t;
        }
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn answer(c: &mut dyn Client, id: RequestId) -> Result<Reply, ProtoError> {
    until("an answer", || {
        c.poll().into_iter().find_map(|env| match env.event {
            Event::Reply { id: of, reply } if of == id => Some(Ok(reply)),
            Event::Error {
                id: Some(of),
                error,
            } if of == id => Some(Err(error)),
            _ => None,
        })
    })
}

fn ask(c: &mut dyn Client, cmd: Ask) -> Result<Reply, ProtoError> {
    let id = c.send(cmd);
    answer(c, id)
}

fn new_session(cwd: &Path, prompt: Option<&str>) -> Ask {
    Ask::NewSession {
        title: Some("Uma conversa".into()),
        prompt: prompt.map(str::to_string),
        agent: Some("claude".into()),
        cwd: cwd.display().to_string(),
        model: None,
        effort: None,
        perm_mode: None,
    }
}

/// An agent's tool call, as `moe mcp` sends it.
fn tool(sock: &Path, who: (&str, &str), name: &str, args: Value) -> Result<String, String> {
    let mut conn = UnixStream::connect(sock).map_err(|e| e.to_string())?;
    let call = json!({"tool": name, "args": args, "from": who.0, "token": who.1});
    writeln!(conn, "{call}").unwrap();
    let mut line = String::new();
    BufReader::new(conn).read_line(&mut line).unwrap();
    let said: Value = serde_json::from_str(&line).unwrap();
    match said["ok"].as_str() {
        Some(text) => Ok(text.into()),
        None => Err(said["err"].to_string()),
    }
}

/// Tells of the restarts it is asked for.
struct Restarts(Mutex<Sender<()>>);

impl App for Restarts {
    fn effect(&self, _: &HostHandle, _: moe_host::agent_event::UiEffect) {}
    fn sleep(&self, _: &HostHandle, _: moe_host::sleep_host::SleepEffect) {}
    fn plugin(&self, _: moe_plugins::Command) {}
    fn lid(&self) {}
    fn restart(&self) {
        self.0.lock().unwrap().send(()).unwrap();
    }
}

struct Never;

impl LocalAuth for Never {
    fn confirm(&self, _: &str) -> LocalAuthResult {
        LocalAuthResult::Cancelled
    }
}

#[test]
fn a_window_in_the_owner_has_the_host_and_what_the_local_channel_answers() {
    alone(
        "owner::a_window_in_the_owner_has_the_host_and_what_the_local_channel_answers",
        in_process,
    );
}

fn in_process() {
    const { assert!(moe_host::IN_MEMORY_STORE, "never on moe.db") };
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let data = moe_db::data_dir();
    assert!(data.starts_with(&home));
    let (tx, restarts) = channel();
    let who = As::App {
        app: Arc::new(Restarts(Mutex::new(tx))),
        auth: Arc::new(Never),
        lang: Lang::PtBr,
    };
    let moe = start(acquire(&data, Owner::Desktop).unwrap(), who).unwrap();
    let (woke, wakes) = channel();
    let woke = Mutex::new(woke);
    let mut window = moe.clients()(Arc::new(move || {
        let _ = woke.lock().unwrap().send(());
    }));
    let w = window.as_mut();

    // The Host itself: a session is born, and the window is woken for the answer.
    let id = w.send(new_session(&home, None));
    wakes.recv_timeout(LONG).unwrap();
    let Reply::SessionStarted(born) = answer(w, id).unwrap() else {
        panic!("not a session")
    };
    let gone = ask(w, new_session(&home.join("nowhere"), None)).unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound);

    // What the Host knows nothing of.
    assert!(matches!(ask(w, Ask::ListDevices), Ok(Reply::Devices(_))));
    ask(w, Ask::GetRemoteAccess).unwrap();
    let stream = Ask::OpenStream {
        port: 1,
        kind: Some("term".into()),
    };
    let refused = ask(w, stream).unwrap_err();
    assert_eq!(refused.code, ErrorCode::NotAvailable);

    // An agent's tools that a daemon refuses. The session proves itself with its token.
    let (key, fresh) = (born.session_id.clone(), moe_mcp::new_token());
    let token = moe_host::store::with("test: token", move |db| {
        db.ensure_session_token(&key, &fresh)
    });
    let token = token.unwrap();
    let call = |name: &str, args| tool(moe.socket(), (&born.session_id, &token), name, args);
    let said = call(
        "run_in_terminal",
        json!({"command": "echo feito-$((40+2))"}),
    );
    assert!(said.clone().unwrap().contains("tab_id"), "{said:?}");
    until("the terminal's words", || {
        let text = call("read_terminal", json!({"wait_for_output_ms": 200}));
        text.ok().filter(|t| t.contains("feito-42"))
    });
    let said = call("restart_app", json!({})).unwrap();
    assert!(said.contains("restarts"), "{said}");
    restarts.recv_timeout(LONG).unwrap();

    // One owner until this one ends, and then the store is free at once.
    assert!(acquire(&data, Owner::Desktop).is_err());
    moe.stop();
    assert!(acquire(&data, Owner::Desktop).is_ok());
}

/// Names a `moe-rune` built apart from the tests.
const REAL: &str = "MOE_TEST_RUNE_BIN";

/// A test build has the store in memory, and such a binary refuses to own one. For real: the `build` task with `-p moe-rune-app` and a target
/// folder of its own, then these tests with `--config 'env.MOE_TEST_RUNE_BIN="<path from this crate>"'`.
fn real() -> Option<PathBuf> {
    let bin = std::env::var_os(REAL).map(PathBuf::from);
    if bin.is_none() {
        eprintln!("SKIPPED: set {REAL} to a real build of moe-rune for the process tests");
    }
    bin
}

/// An agent that speaks ACP: it writes down its pid and every prompt.
const AGENT: &str = r#"echo $$ >> "$HOME/agent.pid"
while read -r l; do
  case "$l" in
    *'"session/prompt"'*) printf '%s\n' "$l" >> "$HOME/prompts.txt"; r='{"stopReason":"end_turn"}';;
    *'"initialize"'*) r='{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}';;
    *'"method"'*) r='{"sessionId":"s1"}';;
    *) continue;;
  esac
  id=$(printf '%s' "$l" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$id" "$r"
done
"#;

/// A HOME of its own. Whatever still runs there at the end is ended.
struct Home(moe_tmp::TempPath);

impl Home {
    fn new() -> Self {
        let home = Self(moe_tmp::TempPath::dir("ro"));
        assert!(!home.data().starts_with(moe_db::data_dir()));
        std::fs::write(home.0.join("agent.sh"), AGENT).unwrap();
        home
    }

    fn data(&self) -> PathBuf {
        self.0.join(if cfg!(target_os = "macos") {
            "Library/Application Support/Moe"
        } else {
            ".local/share/moe"
        })
    }

    fn start(&self, bin: &Path) -> Moe {
        let agent = format!("/bin/sh {}", self.0.join("agent.sh").display());
        let mut c = Command::new(bin);
        c.args(["--owner", "--no-window"])
            .env("HOME", &*self.0)
            .env("SHELL", "/bin/sh")
            .env("MOE_SOCK", self.sock())
            .env("MOE_ACP_CLAUDE", agent);
        for var in [
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "MOE_SESSION",
            "MOE_TOKEN",
        ] {
            c.env_remove(var);
        }
        // Not the test's own output: whoever reads that waits for all who hold it.
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.0.join("log.txt"));
        c.stdin(Stdio::null()).stdout(Stdio::null());
        c.stderr(log.unwrap());
        Moe(c.spawn().unwrap())
    }

    fn sock(&self) -> PathBuf {
        self.0.join("mcp.sock")
    }

    /// The process that says it owns the store.
    fn owner(&self) -> Option<u32> {
        let text = std::fs::read_to_string(self.data().join("moe.owner")).ok()?;
        text.split_whitespace().nth(1)?.parse().ok()
    }

    fn window(&self) -> WsClient {
        let socket = moe_host::local::socket_path(&self.data());
        let window = WsClient::connect(WsConfig::local(socket), None);
        until("the window is connected", || {
            matches!(window.link(), Link::Connected { .. }).then_some(())
        });
        window
    }

    fn lines(&self, file: &str) -> Vec<String> {
        let text = std::fs::read_to_string(self.0.join(file)).unwrap_or_default();
        text.lines().map(str::to_string).collect()
    }

    fn agent_got(&self, words: &str) {
        until(words, || {
            let got = self.lines("prompts.txt");
            got.iter().any(|l| l.contains(words)).then_some(())
        });
    }
}

fn kill(args: &[&str]) -> bool {
    let kill = Command::new("kill")
        .args(args)
        .stderr(Stdio::null())
        .status();
    kill.unwrap().success()
}

impl Drop for Home {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("{}", self.lines("log.txt").join("\n"));
        }
        let owner = self.owner().map(|p| p.to_string());
        for pid in owner.into_iter().chain(self.lines("agent.pid")) {
            kill(&[&pid]);
        }
    }
}

/// One start of the app. It does not outlive the test.
struct Moe(Child);

impl Moe {
    fn ended_well(&mut self) -> bool {
        until("the process ends", || self.0.try_wait().unwrap()).success()
    }
}

impl Drop for Moe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_restart_keeps_the_agent_and_a_second_owner_leaves() {
    let Some(bin) = real() else { return };
    let home = Home::new();
    let mut first = home.start(&bin);
    let mut w = home.window();
    let born = ask(&mut w, new_session(&home.0, Some("primeiro pedido")));
    let Reply::SessionStarted(born) = born.unwrap() else {
        panic!("not a session")
    };
    let key = born.session_id;
    home.agent_got("primeiro pedido");
    let agent = home.lines("agent.pid");
    assert_eq!(agent.len(), 1);

    // A second one waits for a while, then leaves with nothing opened.
    let mut second = home.start(&bin);
    assert!(second.ended_well());
    assert_eq!(home.owner(), Some(first.0.id()));

    // The restart, as an agent asks for it.
    let db = moe_db::Db::open(&home.data().join("moe.db")).unwrap();
    let token = db.ensure_session_token(&key, &moe_mcp::new_token());
    let token = token.unwrap();
    drop(db);
    let said = tool(&home.sock(), (&key, &token), "restart_app", json!({}));
    assert!(said.clone().unwrap().contains("restarts"), "{said:?}");
    assert!(first.ended_well());
    until("the new one owns the store", || {
        home.owner().filter(|p| *p != first.0.id())
    });

    // The same agent, never ended, gets the next message.
    let mut w = home.window();
    let send = Ask::Send {
        session_id: key,
        message: "segundo pedido".into(),
        priority: None,
        images: vec![],
        files: vec![],
        uploads: vec![],
    };
    ask(&mut w, send).unwrap();
    home.agent_got("segundo pedido");
    assert_eq!(home.lines("agent.pid"), agent);
    assert!(kill(&["-0", &agent[0]]));
}
