//! The client of a window in the owner's own process (ADR 0177): the Host's hub with nothing in between, and beside it what the local channel
//! answers before the Host does (devices, connections, uploads in pieces, the servers an agent started). A window sees the same Moe whether it
//! runs in the owner or beside it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use moe_engine::wire::VIEW_KIND;
use moe_host::actor::HostHandle;
use moe_host::host::Change;
use moe_host::hub::{Hub, InProcess};
use moe_proto::client::{Client, Link};
use moe_proto::wire::StreamFrame;
use moe_proto::{Command, Envelope, ErrorCode, Event, ProtoError, Reply, RequestId};

use crate::ask::Ask as _;
use crate::audit::AuditResult;
use crate::auth::{Auth, Session};
use crate::net::{Asked, administer, device_admin, port_command, upload_command};
use crate::policy::{self, Scope};
use crate::streams::{Mux, StreamsConfig};
use crate::views::Views;
use crate::ports::{Ports, unannounced};
use crate::remote::{Remote, RemoteRef};
use crate::uploads::Uploads;

pub use moe_host::ws_client::Waker;

/// How often it looks for a server an agent started.
const LOOK: Duration = Duration::from_secs(1);

/// The devices' side of it. Without a device store the window still has its Host.
struct Doors {
    auth: Arc<Auth>,
    session: Session,
    remote: RemoteRef,
}

pub struct WindowClient {
    hub: Hub,
    client: InProcess,
    head_seq: u64,
    doors: Option<Doors>,
    uploads: Uploads,
    ports: Arc<Ports>,
    /// Writes the Host has not answered: kind and target, for the audit.
    asked: HashMap<RequestId, (&'static str, Option<String>)>,
    waker: Waker,
    views: Arc<Views>,
    seen_views: u64,
    /// The window's `view` streams: the same ones a device has, with no socket between.
    mux: Mux,
    /// Its thread ends when this goes.
    _open: Arc<()>,
}

fn now_ms() -> u64 {
    u64::try_from(moe_db::now()).unwrap_or(0) * 1000
}

impl WindowClient {
    pub(crate) fn open(host: &HostHandle, hub: &Hub, remote: Option<&Arc<Remote>>, views: Arc<Views>, ports: Arc<Ports>, waker: Waker) -> Self {
        let mut client = hub.connect_in_process().named(moe_host::hub::LOCAL);
        let (head_seq, _) = client.attach(None, now_ms());
        let open = Arc::new(());
        let doors = remote.map(|r| Doors { auth: r.auth().clone(), session: r.auth().local_session(), remote: Arc::downgrade(r) });
        listen(host.clone(), hub.clone(), client.client_id(), ports.clone(), waker.clone(), Arc::downgrade(&open));
        let (wake, alive) = (waker.clone(), Arc::downgrade(&open));
        views.on_change(Box::new(move || {
            wake();
            alive.strong_count() > 0
        }));
        let mux = Mux::new("window", StreamsConfig::default(), Arc::default()).with_views(Some(views.clone()));
        Self { hub: hub.clone(), client, head_seq, doors, uploads: Uploads::default(), ports, asked: HashMap::new(), waker, views, seen_views: 0, mux, _open: open }
    }

    fn tell(&self, id: RequestId, answer: Result<Reply, ProtoError>) {
        let event = match answer {
            Ok(reply) => Event::Reply { id, reply },
            Err(error) => Event::Error { id: Some(id), error },
        };
        self.hub.tell(self.client.client_id(), event, now_ms());
        (self.waker)();
    }

    fn audit(&self, kind: &str, result: AuditResult, target: Option<String>) {
        if let Some(d) = &self.doors {
            d.auth.audit_for(&d.session, kind, result, target, None);
        }
    }

    /// An answer given here, with its line in the history.
    fn answer(&self, kind: &str, target: Option<String>, answer: Result<Reply, ProtoError>) -> RequestId {
        let id = self.client.spare_id();
        self.audit(kind, if answer.is_ok() { AuditResult::Ok } else { AuditResult::Denied }, target);
        self.tell(id, answer);
        id
    }

    #[allow(clippy::wrong_self_convention)] // it sends, and turns nothing into another thing
    fn to_host(&mut self, kind: &'static str, target: Option<String>, cmd: Command) -> RequestId {
        let read = policy::goes_on(&cmd) || policy::need(&cmd) == policy::Need::Read;
        let id = self.client.send(cmd);
        if !read {
            self.asked.insert(id, (kind, target));
        }
        id
    }
}

impl Client for WindowClient {
    fn send(&mut self, cmd: Command) -> RequestId {
        let (kind, target) = (cmd.kind(), policy::target_of(&cmd));
        self.uploads.sweep(Instant::now());
        match upload_command(&self.uploads, "window", &cmd) {
            Some(Ok(Some(whole))) => return self.to_host(kind, target, whole),
            Some(Ok(None)) => return self.answer(kind, target, Ok(Reply::Ack)),
            Some(Err(e)) => return self.answer(kind, target, Err(e)),
            None => {}
        }
        if let Some(answer) = port_command(&self.ports, "window", &cmd) {
            return self.answer(kind, target, answer.map(|(reply, _)| reply));
        }
        if let Some(answer) = self.views.command(&cmd, Scope::Control) {
            return self.answer(kind, target, answer);
        }
        match &cmd {
            Command::OpenStream { port, kind: Some(of) } if of == VIEW_KIND => {
                let answer = self.mux.open(Some(VIEW_KIND), *port, Scope::Control).map(|(opened, _)| Reply::StreamOpened(opened));
                return self.answer(kind, target, answer);
            }
            // Flow control has no answer and no line in the history.
            Command::StreamCredit { stream, bytes } => {
                let _ = self.mux.credit(Scope::Control, *stream, *bytes);
                return self.client.spare_id();
            }
            Command::CloseStream { stream } => {
                self.mux.close(*stream);
                return self.client.spare_id();
            }
            Command::OpenStream { .. } => {
                return self.answer(kind, target, Err(ProtoError::new(ErrorCode::NotAvailable, "streams are for another computer")));
            }
            _ => {}
        }
        let Some(doors) = &self.doors else { return self.to_host(kind, target, cmd) };
        if crate::admin::is_admin_command(&cmd) || matches!(cmd, Command::RevokeDevice { .. }) {
            let id = self.client.spare_id();
            let waker = self.waker.clone();
            administer(&doors.remote, &doors.session, &self.hub, Asked { cid: self.client.client_id(), id, command: cmd, target, digest: None }, move || waker());
            return id;
        }
        match device_admin(&doors.auth, &doors.session, &cmd) {
            Some(answer) => self.answer(kind, target, answer),
            None => self.to_host(kind, target, cmd),
        }
    }

    fn frames(&mut self) -> Vec<StreamFrame> {
        let pumped = self.mux.pump();
        for event in pumped.events {
            self.hub.tell(self.client.client_id(), event, now_ms());
        }
        if pumped.busy {
            (self.waker)();
        }
        pumped.frames
    }

    fn send_frame(&mut self, frame: StreamFrame) {
        let _ = self.mux.data(Scope::Control, frame);
    }

    fn poll(&mut self) -> Vec<Envelope> {
        if self.views.version() != self.seen_views {
            self.seen_views = self.views.version();
            let views = self.views.list();
            self.hub.tell(self.client.client_id(), Event::ViewsChanged { views }, now_ms());
        }
        let arrived = self.client.poll();
        for env in &arrived {
            let (id, result) = match &env.event {
                Event::Reply { id, .. } => (id, AuditResult::Ok),
                Event::Error { id: Some(id), .. } => (id, AuditResult::Error),
                _ => continue,
            };
            if let Some((kind, target)) = self.asked.remove(id) {
                self.audit(kind, result, target);
            }
        }
        arrived
    }

    /// Always there: nothing is between the window and the Host.
    fn link(&self) -> Option<Link> {
        Some(Link::Connected { head_seq: self.head_seq })
    }
}

/// Wakes the window after each turn of the Host's hub, and tells it of the servers its agents started.
fn listen(host: HostHandle, hub: Hub, cid: u64, ports: Arc<Ports>, waker: Waker, open: Weak<()>) {
    let work = move || {
        let Some(mut changes) = host.call("subscribe", |h| h.changes.subscribe()) else { return };
        // What the Host answered before the subscription.
        waker();
        let mut told = HashSet::new();
        let mut looked = Instant::now();
        while open.strong_count() > 0 {
            let next = smol::block_on(smol::future::or(async { Some(changes.next().await) }, async {
                smol::Timer::after(LOOK).await;
                None
            }));
            match next {
                Some(None) => break,
                Some(Some(Change::Hub)) => waker(),
                _ => {}
            }
            if looked.elapsed() < LOOK {
                continue;
            }
            looked = Instant::now();
            let offers = unannounced(&mut told, &ports.refresh(false).0);
            if offers.is_empty() {
                continue;
            }
            for o in offers {
                hub.tell(cid, Event::PortDetected { port: o.port, process: Some(o.process), session: o.session }, now_ms());
            }
            waker();
        }
    };
    if let Err(e) = std::thread::Builder::new().name("moe-window-client".into()).spawn(work) {
        tracing::error!(error = %e, "no thread to wake the window");
    }
}
