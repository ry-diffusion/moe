//! Port forwarding, the daemon's half (ADR 0049 section 6, ADR 0078, card #607).
//!
//! * **Detection.** [`Ports::refresh`] looks at the listening TCP sockets of the processes in the tree of a root Moe started (a session's
//!   holder or a terminal's shell): [`Roots`] names the roots, [`crate::platform::listeners`] answers for the tree's pids and nobody else's.
//!   A port owned by a process outside those trees is never seen, so it is never offered.
//! * **Allow.** [`Ports::allow`] is the explicit, per-device, per-port permission (the `ForwardPort` command, scope control, audited by
//!   the connection). It lasts until the process that owns the port goes ([`Dropped`] says so), the device is revoked or downgraded
//!   ([`Ports::drop_device`]) or `UnforwardPort` ([`Ports::unallow`]). Without it, opening the port's stream is `forbidden`.
//! * **Stream.** With the allow, [`Ports::open`] connects to `127.0.0.1:<port>` on this machine and returns the stream's [`Backend`], which
//!   ends as soon as the allow does. The daemon never opens a listener for a forwarded port: the listening half is the client's.
//!
//! Off unless the daemon was started with `--forward-ports` (debug builds only until the security review of card #607 passes): a
//! [`Ports::off`] sees no process, offers nothing, and so allows nothing.
//!
//! The local channel has a third kind, [`Ports::announced`] (card MOE-1221): the user's own app is told what listens, because it opens
//! `localhost` by itself, and still nothing can be allowed or forwarded.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{ErrorKind, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use moe_proto::{ErrorCode, ProtoError};

use crate::ask::Ask as _;
use crate::streams::{Backend, Read};

/// How long a connection to the forwarded port may take; it is on this machine, so a slow answer is a dead one.
const CONNECT_WITHIN: Duration = Duration::from_secs(2);
/// How often the process table is read again, at most, however many connections ask.
pub const DEFAULT_INTERVAL: Duration = Duration::from_secs(1);
/// The same for the local channel, which is open all day.
const ANNOUNCED_INTERVAL: Duration = Duration::from_secs(3);
/// Bytes a forward holds for the local server that it could not write yet (the client's credit already bounds it; this is the backstop).
const MAX_PENDING: usize = 256 * 1024;

/// A process of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub argv: Vec<String>,
}

/// A process Moe started whose tree may offer ports: the session's holder, a terminal's shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    pub pid: u32,
    pub session: Option<String>,
}

/// Which processes of the table are roots.
pub type Roots = Arc<dyn Fn(&[Proc]) -> Vec<Root> + Send + Sync>;

/// The holder of each session (`moe hold --key K`; the agent and everything it runs are below it).
pub fn holders() -> Roots {
    Arc::new(|table| table.iter().filter_map(|p| Some(Root { pid: p.pid, session: Some(moe_host::resources::holder_key(&p.argv)?.to_string()) })).collect())
}

/// The shell of each terminal stream open now ([`crate::term_stream::shell_pids`]); a terminal's ports have no session.
pub fn shells() -> Roots {
    Arc::new(|_| crate::term_stream::shell_pids().into_iter().map(|pid| Root { pid, session: None }).collect())
}

/// The roots of a real daemon: [`holders`] and [`shells`] (a process under a holder belongs to its session, listed first).
pub fn moe_started() -> Roots {
    let (h, s) = (holders(), shells());
    Arc::new(move |table| h(table).into_iter().chain(s(table)).collect())
}

/// What Claude Code puts in the environment of all it runs: the conversation, by its own id.
const TALK: &str = "CLAUDE_CODE_SESSION_ID=";

/// The processes under nobody, and all that is under them but for the trees of `known`. A server that an agent left running (`nohup`, `&`) is
/// there when the shell that started it ends. Its own parent may say nothing: `npm` writes its title over its environment.
fn under_nobody<'a>(table: &'a [Proc], known: &[Root]) -> Vec<&'a Proc> {
    let known: HashSet<u32> = known.iter().map(|r| r.pid).collect();
    let mut kids: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for p in table.iter().filter(|p| p.pid > 1 && p.pid != p.ppid && !known.contains(&p.pid)) {
        kids.entry(p.ppid).or_default().push(p);
    }
    let (mut all, mut next) = (Vec::new(), vec![0, 1]);
    while let Some(pid) = next.pop() {
        for p in kids.remove(&pid).unwrap_or_default() {
            next.push(p.pid);
            all.push(p);
        }
    }
    all
}

/// The conversation each of these was started from. An environment has secrets: this one word is taken from it, and the rest is let go.
fn talks_of(pids: &[u32]) -> HashMap<u32, String> {
    let pids: Vec<_> = pids.iter().map(|p| sysinfo::Pid::from_u32(*p)).collect();
    let mut sys = sysinfo::System::new();
    let what = sysinfo::ProcessRefreshKind::new().with_environ(sysinfo::UpdateKind::Always);
    sys.refresh_processes_specifics(sysinfo::ProcessesToUpdate::Some(&pids), what);
    let talk = |p: &sysinfo::Process| p.environ().iter().find_map(|v| v.to_str()?.strip_prefix(TALK).map(String::from));
    pids.iter().filter_map(|pid| Some((pid.as_u32(), talk(sys.process(*pid)?)?))).collect()
}

/// What was read of the processes under nobody, once for each: one does not change where it came from.
#[derive(Default)]
struct Left(HashMap<(u32, String), Option<String>>);

impl Left {
    fn turn(&mut self, table: &[Proc], known: &[Root], talks_of: impl Fn(&[u32]) -> HashMap<u32, String>) -> Vec<(u32, String)> {
        let now: HashSet<(u32, String)> = under_nobody(table, known).into_iter().map(|p| (p.pid, p.name.clone())).collect();
        self.0.retain(|k, _| now.contains(k));
        let new: Vec<_> = now.into_iter().filter(|k| !self.0.contains_key(k)).collect();
        if !new.is_empty() {
            let mut talks = talks_of(&new.iter().map(|k| k.0).collect::<Vec<_>>());
            self.0.extend(new.into_iter().map(|k| (k.clone(), talks.remove(&k.0))));
        }
        self.0.iter().filter_map(|((pid, _), talk)| Some((*pid, talk.clone()?))).collect()
    }
}

/// What the Moe with this Host started: the holders of its own sessions, its terminal tabs, [`shells`], and what the agents of its sessions
/// left running. It waits for the Host's thread.
pub fn of_host(handle: &moe_host::actor::HostHandle) -> Roots {
    let (h, holders, streams, left) = (handle.clone(), holders(), shells(), Mutex::new(Left::default()));
    Arc::new(move |table| {
        let known = h.read("port_roots", |host| {
            let sessions: HashMap<u64, String> = host.sessions.iter().map(|s| (s.id, s.key.clone())).collect();
            // The agent's own id of the conversation is the one it is resumed by: `acp_id` is a number of the adapter's.
            let talks: HashMap<String, String> = host.sessions.iter().filter_map(|s| Some((s.t.resume.clone()?, s.key.clone()))).collect();
            (sessions, talks, host.terminals.lock().shells())
        });
        let Some((sessions, talks, tabs)) = known else { return Vec::new() };
        // Another Moe on this computer has holders too.
        let ours = holders(table).into_iter().filter(|r| sessions.values().any(|key| r.session.as_ref() == Some(key)));
        let tabs = tabs.into_iter().map(|(owner, pid, _)| {
            let session = if let moe_host::resources::Owner::Term(sid, _) = owner { sessions.get(&sid).cloned() } else { None };
            Root { pid, session }
        });
        // A run of `run_task` is a process of its own, under nobody.
        let runs = moe_host::run_task::tracked().into_iter().filter(|r| !r.state.ended());
        let runs = runs.filter_map(|r| Some(Root { pid: r.pid?, session: r.session }));
        let mut all: Vec<Root> = ours.chain(tabs).chain(runs).chain(streams(table)).collect();
        let left = left.lock().unwrap_or_else(PoisonError::into_inner).turn(table, &all, talks_of);
        all.extend(left.into_iter().filter_map(|(pid, talk)| Some(Root { pid, session: Some(talks.get(&talk)?.clone()) })));
        all
    })
}

/// A listening port of a process in a root's tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub port: u16,
    pub pid: u32,
    pub process: String,
    pub session: Option<String>,
}

/// An allow that ended, for the audit log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    pub device: String,
    pub port: u16,
    pub process: String,
    pub why: &'static str,
}

struct Allow {
    pid: u32,
    process: String,
    live: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    scanned: Option<Instant>,
    offers: BTreeMap<u16, Offer>,
    allows: HashMap<(String, u16), Allow>,
    sys: Option<sysinfo::System>,
    /// A thread is reading the table ([`Ports::announced`]).
    reading: bool,
    /// What its last reading found.
    found: Vec<Offer>,
}

/// What a daemon knows about forwarded ports; one per server, shared by its connections.
pub struct Ports {
    roots: Option<Roots>,
    /// Whether a device may be allowed one.
    forwards: bool,
    interval: Duration,
    state: Mutex<State>,
}

impl Ports {
    /// Nothing is offered or allowed.
    pub fn off() -> Arc<Self> {
        Arc::new(Self {
            roots: None,
            forwards: false,
            interval: DEFAULT_INTERVAL,
            state: Mutex::default(),
        })
    }

    pub fn new(roots: Roots, interval: Duration) -> Arc<Self> {
        Arc::new(Self {
            roots: Some(roots),
            forwards: true,
            interval,
            state: Mutex::default(),
        })
    }

    /// What listens is told, and nothing can be allowed.
    pub fn announced(roots: Roots) -> Arc<Self> {
        Arc::new(Self {
            roots: Some(roots),
            forwards: false,
            interval: ANNOUNCED_INTERVAL,
            state: Mutex::default(),
        })
    }

    /// Whether ports can be forwarded.
    pub fn is_on(&self) -> bool {
        self.forwards
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The offers as they are now (read again when the last reading is older than the interval, or `force`), and the allows that this
    /// reading ended because their process is gone.
    pub fn refresh(self: &Arc<Self>, force: bool) -> (Vec<Offer>, Vec<Dropped>) {
        let Some(roots) = &self.roots else {
            return (Vec::new(), Vec::new());
        };
        let mut st = self.state();
        if !force && st.scanned.is_some_and(|t| t.elapsed() < self.interval) {
            return (st.offers.values().cloned().collect(), Vec::new());
        }
        if !self.forwards {
            // The connection that asks also carries the person's commands: it does not wait for the process table.
            if !st.reading {
                st.reading = true;
                let me = self.clone();
                let started = std::thread::Builder::new().name("moe-ports".into()).spawn(move || me.read_aside());
                if let Err(e) = started {
                    tracing::warn!("no thread to look for listening ports on: {e}");
                    (st.reading, st.scanned) = (false, Some(Instant::now()));
                }
            }
            return (st.offers.values().cloned().collect(), Vec::new());
        }
        let offers = look(st.sys.get_or_insert_with(sysinfo::System::new), roots);
        st.scanned = Some(Instant::now());
        st.offers = offers.into_iter().map(|o| (o.port, o)).collect();
        let State { offers, allows, .. } = &mut *st;
        let mut dropped = Vec::new();
        allows.retain(|(device, port), a| {
            let kept = offers.get(port).is_some_and(|o| o.pid == a.pid);
            if !kept {
                a.live.store(false, Ordering::Release);
                dropped.push(Dropped {
                    device: device.clone(),
                    port: *port,
                    process: a.process.clone(),
                    why: "process_exited",
                });
            }
            kept
        });
        (offers.values().cloned().collect(), dropped)
    }

    /// The table read again, with nothing held meanwhile. What listens in two readings in a row is a server: the listener of a test that an
    /// agent runs is gone by then, and nobody wants to be told of it.
    fn read_aside(&self) {
        let mut sys = self.state().sys.take().unwrap_or_default();
        let offers = self.roots.as_ref().map_or_else(Vec::new, |roots| look(&mut sys, roots));
        let mut st = self.state();
        st.offers = offers.iter().filter(|o| st.found.contains(o)).map(|o| (o.port, o.clone())).collect();
        st.found = offers;
        (st.sys, st.scanned, st.reading) = (Some(sys), Some(Instant::now()), false);
    }

    /// Allows `device` to forward `port`, which must be offered right now (it is looked at again for this).
    pub fn allow(self: &Arc<Self>, device: &str, port: u16) -> Result<Offer, ProtoError> {
        let _ = self.refresh(true);
        let mut st = self.state();
        let offer = st.offers.get(&port).filter(|_| self.forwards).cloned();
        let Some(offer) = offer else {
            return Err(ProtoError::new(
                ErrorCode::NotFound,
                format!("nothing a session or terminal started is listening on port {port}"),
            ));
        };
        let old = st.allows.insert(
            (device.to_string(), port),
            Allow {
                pid: offer.pid,
                process: offer.process.clone(),
                live: Arc::new(AtomicBool::new(true)),
            },
        );
        if let Some(old) = old {
            old.live.store(false, Ordering::Release);
        }
        Ok(offer)
    }

    /// The explicit "stop forwarding".
    pub fn unallow(&self, device: &str, port: u16) -> Option<Dropped> {
        let a = self.state().allows.remove(&(device.to_string(), port))?;
        a.live.store(false, Ordering::Release);
        Some(Dropped {
            device: device.to_string(),
            port,
            process: a.process,
            why: "stopped",
        })
    }

    /// Ends every allow of `device` (revoked or downgraded).
    pub fn drop_device(&self, device: &str, why: &'static str) -> Vec<Dropped> {
        let mut st = self.state();
        let ports: Vec<u16> = st
            .allows
            .keys()
            .filter(|(d, _)| d == device)
            .map(|(_, p)| *p)
            .collect();
        ports
            .into_iter()
            .filter_map(|port| {
                st.allows
                    .remove(&(device.to_string(), port))
                    .map(|a| (port, a))
            })
            .map(|(port, a)| {
                a.live.store(false, Ordering::Release);
                Dropped {
                    device: device.to_string(),
                    port,
                    process: a.process,
                    why,
                }
            })
            .collect()
    }

    /// Whether `device` may open `port` right now.
    pub fn is_allowed(&self, device: &str, port: u16) -> bool {
        self.state()
            .allows
            .get(&(device.to_string(), port))
            .is_some_and(|a| a.live.load(Ordering::Acquire))
    }

    /// The stream of an allowed port: `forbidden` without the allow, `not_available` when nothing answers.
    pub fn open(&self, device: &str, port: u16) -> Result<Box<dyn Backend>, ProtoError> {
        let live = self
            .state()
            .allows
            .get(&(device.to_string(), port))
            .map(|a| a.live.clone())
            .filter(|l| l.load(Ordering::Acquire))
            .ok_or_else(|| {
                ProtoError::new(
                    ErrorCode::Forbidden,
                    format!(
                        "port {port} is not allowed for this device; allow it first (forward_port)"
                    ),
                )
            })?;
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let tcp = TcpStream::connect_timeout(&addr, CONNECT_WITHIN).map_err(|e| {
            ProtoError::new(
                ErrorCode::NotAvailable,
                format!("nothing answers on 127.0.0.1:{port}: {e}"),
            )
        })?;
        tcp.set_nonblocking(true)
            .and_then(|()| tcp.set_nodelay(true))
            .map_err(|e| ProtoError::new(ErrorCode::Internal, format!("port {port}: {e}")))?;
        Ok(Box::new(Forward {
            tcp,
            live,
            pending: std::collections::VecDeque::new(),
            written: 0,
            eof: false,
        }))
    }
}

/// The process table as it is now, and what listens in the trees of `roots`.
fn look(sys: &mut sysinfo::System, roots: &Roots) -> Vec<Offer> {
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        sysinfo::ProcessRefreshKind::new().with_cmd(sysinfo::UpdateKind::OnlyIfNotSet),
    );
    let table: Vec<Proc> = sys
        .processes()
        .values()
        .map(|p| Proc {
            pid: p.pid().as_u32(),
            ppid: p.parent().map_or(0, sysinfo::Pid::as_u32),
            name: p.name().to_string_lossy().into_owned(),
            argv: p
                .cmd()
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect(),
        })
        .collect();
    offers_of(&table, &roots(&table), crate::platform::listeners)
}

/// The name a person knows a program by: of a script it is the script's, or the package's it is in, and not the one of what runs it.
fn program_of(p: &Proc) -> String {
    let runs = ["node", "bun", "deno", "python", "python3", "ruby"].contains(&p.name.to_ascii_lowercase().as_str());
    let script = p.argv.iter().skip(1).find(|a| !a.starts_with('-')).filter(|_| runs);
    let Some(script) = script else { return p.name.clone() };
    let mut parts = script.rsplit("node_modules/").next().unwrap_or_default().split('/').filter(|s| *s != ".bin");
    let packaged = script.contains("node_modules/");
    let one = if packaged { parts.next() } else { parts.next_back() };
    // Of a package with an owner, its own name.
    let one = one.filter(|s| !s.starts_with('@')).or_else(|| parts.next()).unwrap_or_default();
    let name = one.rsplit_once('.').map_or(one, |(name, _)| name);
    if name.is_empty() { p.name.clone() } else { name.to_string() }
}

/// The offers: listening ports of the processes in the trees of `roots`. `listeners` is asked about those processes' pids only.
pub fn offers_of(
    table: &[Proc],
    roots: &[Root],
    listeners: impl Fn(&[u32]) -> Vec<crate::platform::Listener>,
) -> Vec<Offer> {
    let by_pid: HashMap<u32, &Proc> = table.iter().map(|p| (p.pid, p)).collect();
    let mut kids: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in table.iter().filter(|p| p.ppid != p.pid) {
        kids.entry(p.ppid).or_default().push(p.pid);
    }
    // pid -> the session of the root above it; the first root to reach a process claims it.
    let mut tree: HashMap<u32, Option<String>> = HashMap::new();
    for root in roots.iter().filter(|r| by_pid.contains_key(&r.pid)) {
        let mut stack = vec![root.pid];
        while let Some(pid) = stack.pop() {
            if tree.contains_key(&pid) {
                continue;
            }
            tree.insert(pid, root.session.clone());
            stack.extend(kids.get(&pid).into_iter().flatten());
        }
    }
    let mut pids: Vec<u32> = tree.keys().copied().collect();
    pids.sort_unstable();
    let mut found = listeners(&pids);
    found.retain(|l| tree.contains_key(&l.pid));
    found.sort_by_key(|l| (l.port, l.pid));
    found.dedup_by_key(|l| l.port);
    found
        .into_iter()
        .map(|l| Offer {
            port: l.port,
            pid: l.pid,
            process: by_pid
                .get(&l.pid)
                .map_or_else(String::new, |p| program_of(p)),
            session: tree[&l.pid].clone(),
        })
        .collect()
}

/// The `PortDetected` a connection has not sent yet: what it has announced is `told`, which this updates (a port that went and came back
/// is announced again).
#[allow(clippy::implicit_hasher)]
pub fn unannounced(told: &mut HashSet<(u16, u32)>, offers: &[Offer]) -> Vec<Offer> {
    let now: HashSet<(u16, u32)> = offers.iter().map(|o| (o.port, o.pid)).collect();
    told.retain(|k| now.contains(k));
    offers
        .iter()
        .filter(|o| told.insert((o.port, o.pid)))
        .cloned()
        .collect()
}

/// The forwarded connection to the server on this machine.
struct Forward {
    tcp: TcpStream,
    live: Arc<AtomicBool>,
    /// From the client, not written to the server yet.
    pending: std::collections::VecDeque<u8>,
    /// Written to the server and not yet counted as consumed.
    written: usize,
    eof: bool,
}

impl Forward {
    fn flush(&mut self) {
        while !self.pending.is_empty() {
            let (head, _) = self.pending.as_slices();
            match self.tcp.write(head) {
                Ok(0) => break,
                Ok(n) => {
                    self.pending.drain(..n);
                    self.written += n;
                }
                Err(e)
                    if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted =>
                {
                    break;
                }
                Err(_) => {
                    // The server is gone; what cannot be written is dropped and the read side reports the end.
                    self.written += self.pending.len();
                    self.pending.clear();
                    self.eof = true;
                }
            }
        }
    }
}

impl Backend for Forward {
    fn write(&mut self, data: &[u8]) {
        if self.pending.len() + data.len() <= MAX_PENDING {
            self.pending.extend(data);
            self.flush();
        } else {
            self.eof = true;
        }
    }

    fn read(&mut self, max: usize) -> Read {
        if !self.live.load(Ordering::Acquire) {
            let _ = self.tcp.shutdown(std::net::Shutdown::Both);
            return Read::Done(Some("forward_stopped".into()));
        }
        self.flush();
        if self.eof {
            return Read::Done(None);
        }
        let mut buf = vec![0; max];
        match self.tcp.read(&mut buf) {
            Ok(0) => Read::Done(None),
            Ok(n) => {
                buf.truncate(n);
                Read::Data(buf)
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {
                Read::Idle
            }
            Err(e) => Read::Done(Some(e.to_string())),
        }
    }

    fn consumed(&mut self) -> usize {
        self.flush();
        std::mem::take(&mut self.written)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Listener;

    fn p(pid: u32, ppid: u32, name: &str) -> Proc {
        Proc {
            pid,
            ppid,
            name: name.into(),
            argv: vec![],
        }
    }

    #[test]
    fn a_script_has_its_own_name_and_not_the_one_of_what_runs_it() {
        let of = |name: &str, argv: &[&str]| program_of(&Proc { pid: 1, ppid: 0, name: name.into(), argv: argv.iter().map(ToString::to_string).collect() });
        assert_eq!(of("node", &["node", "./node_modules/.bin/vitest", "--ui"]), "vitest");
        assert_eq!(of("node", &["node", "--inspect", "/p/node_modules/vite/bin/vite.js"]), "vite");
        assert_eq!(of("node", &["node", "/p/node_modules/@storybook/cli/bin/index.js"]), "cli");
        assert_eq!(of("node", &["node", "src/server.js"]), "server");
        assert_eq!(of("python3", &["python3", "-m"]), "python3");
        assert_eq!(of("caddy", &["caddy", "run"]), "caddy");
    }

    #[test]
    fn only_ports_in_the_tree_of_a_root_are_offered_and_the_listener_query_names_only_those_pids() {
        // 1 holder -> 2 sh -> 3 vite; 9 is somebody else's (its parent 1000 is no root); 4 is a second holder with its own child 5.
        let table = [
            p(1, 100, "moe"),
            p(2, 1, "sh"),
            p(3, 2, "vite"),
            p(9, 1000, "postgres"),
            p(4, 100, "moe"),
            p(5, 4, "node"),
        ];
        let roots = [
            Root {
                pid: 1,
                session: Some("a".into()),
            },
            Root {
                pid: 4,
                session: None,
            },
        ];
        let asked = Mutex::new(Vec::new());
        let offers = offers_of(&table, &roots, |pids| {
            *asked.lock().unwrap() = pids.to_vec();
            vec![
                Listener { port: 5173, pid: 3 },
                Listener { port: 5432, pid: 9 },
                Listener { port: 3000, pid: 5 },
            ]
        });
        assert_eq!(
            *asked.lock().unwrap(),
            vec![1, 2, 3, 4, 5],
            "the outside process is never even asked about"
        );
        assert_eq!(
            offers,
            vec![
                Offer {
                    port: 3000,
                    pid: 5,
                    process: "node".into(),
                    session: None
                },
                Offer {
                    port: 5173,
                    pid: 3,
                    process: "vite".into(),
                    session: Some("a".into())
                },
            ]
        );
        // A listener the OS reports for a pid outside the tree is dropped anyway.
        assert!(offers_of(&table, &roots, |_| vec![Listener { port: 5432, pid: 9 }]).is_empty(), "expected nothing");
        // A root that is not running offers nothing.
        let stopped = [Root { pid: 77, session: None }];
        assert!(offers_of(&table, &stopped, |_| vec![Listener { port: 1, pid: 77 }]).is_empty(), "expected nothing");
    }

    #[test]
    fn a_connection_announces_each_offer_once_and_again_after_it_went_away() {
        let o = |port, pid| Offer {
            port,
            pid,
            process: "x".into(),
            session: None,
        };
        let mut told = HashSet::new();
        assert_eq!(unannounced(&mut told, &[o(1, 1)]).len(), 1);
        assert!(unannounced(&mut told, &[o(1, 1)]).is_empty(), "expected nothing");
        assert_eq!(unannounced(&mut told, &[o(1, 1), o(2, 1)]), vec![o(2, 1)]);
        assert!(unannounced(&mut told, &[]).is_empty(), "expected nothing");
        assert_eq!(unannounced(&mut told, &[o(1, 1)]).len(), 1, "back again");
        assert_eq!(
            unannounced(&mut told, &[o(1, 7)]).len(),
            1,
            "another process on the same port"
        );
    }

    #[test]
    fn an_off_daemon_offers_nothing_and_allows_nothing() {
        let ports = Ports::off();
        assert!(ports.refresh(true).0.is_empty(), "expected nothing");
        assert_eq!(ports.allow("d", 80).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(
            ports.open("d", 80).err().map(|e| e.code),
            Some(ErrorCode::Forbidden)
        );
    }

    /// Card MOE-1362: two servers an agent had started with `nohup` were in no list.
    #[test]
    fn what_an_agent_left_running_is_found_by_its_conversation_and_read_once() {
        let proc = |pid, ppid, name: &str| Proc { pid, ppid, name: name.into(), argv: Vec::new() };
        let mut table = vec![proc(1, 0, "launchd"), proc(20, 1, "npm"), proc(21, 20, "node"), proc(30, 1, "Finder"), proc(40, 1, "moe"), proc(41, 40, "claude")];
        // The holder of a session is under nobody too, and what is below it is known without this.
        let known = [Root { pid: 40, session: Some("s1".into()) }];
        let asked = std::cell::RefCell::new(Vec::new());
        let talks = |pids: &[u32]| {
            let mut pids = pids.to_vec();
            pids.sort_unstable();
            asked.borrow_mut().push(pids);
            // `npm` lost the mark, and what it runs has it.
            HashMap::from([(21, "talk-a".to_string())])
        };
        let mut left = Left::default();
        assert_eq!(left.turn(&table, &known, talks), [(21, "talk-a".to_string())]);
        assert_eq!(left.turn(&table, &known, talks), [(21, "talk-a".to_string())]);
        assert_eq!(*asked.borrow(), [[20, 21, 30]], "each is asked once");
        table.retain(|p| p.pid != 21);
        assert!(left.turn(&table, &known, talks).is_empty());
    }

    #[test]
    #[ignore = "it is what the next test starts"]
    fn waits() {
        std::thread::sleep(Duration::from_secs(20));
    }

    #[test]
    fn the_conversation_is_read_from_the_environment_of_a_process() {
        let start = |talk: Option<&str>| {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            c.args(["--ignored", "--exact", "ports::tests::waits"]).env_remove("CLAUDE_CODE_SESSION_ID").env("A_SECRET", "x");
            c.envs(talk.map(|t| ("CLAUDE_CODE_SESSION_ID", t))).stdout(std::process::Stdio::null()).spawn().unwrap()
        };
        let mut all = [start(Some("talk-a")), start(None)];
        let pids = all.each_ref().map(std::process::Child::id);
        let end = Instant::now() + Duration::from_secs(10);
        let mut read = talks_of(&pids);
        while read.is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
            read = talks_of(&pids);
        }
        for p in &mut all {
            let _ = p.kill();
            let _ = p.wait();
        }
        assert_eq!(read, HashMap::from([(pids[0], "talk-a".to_string())]));
    }

    #[cfg(unix)] // what listens is not read on Windows (`platform::listeners`)
    #[test]
    fn what_is_only_announced_cannot_be_allowed() {
        let l = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let me = std::process::id();
        let ports = Ports::announced(Arc::new(move |_| vec![Root { pid: me, session: None }]));
        assert!(ports.refresh(false).0.is_empty(), "it is read aside, so the first answer does not wait");
        let end = Instant::now() + Duration::from_secs(20);
        while !ports.refresh(false).0.iter().any(|o| o.port == port) {
            assert!(Instant::now() < end, "never seen");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!ports.is_on(), "nothing is forwarded");
        assert_eq!(ports.allow("d", port).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(ports.open("d", port).err().map(|e| e.code), Some(ErrorCode::Forbidden));
    }
}
