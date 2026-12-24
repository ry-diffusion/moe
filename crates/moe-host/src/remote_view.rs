//! What a screen of the native client holds to show a remote host (card #604): one [`Transport`] and the mirrors it feeds, plus the
//! answers to what the user did (send, steer). Plain data, no GPUI: the connection screen draws it and the end-to-end test drives it
//! the same way, so the screen and the test cannot disagree about when to fetch or how to fold an answer.
//!
//! It reads only through the [`Client`] trait and the mirrors, so the same code would serve a local host.

use std::collections::HashMap;

use moe_proto::{Command, Envelope, ErrorCode, Event, Lane, ProtoError, Reply, RequestId, SessionInfo};

use crate::hub::{BoardMirror, Client as _, FIRST_PAGE, SessionMirror, Transport};
use crate::ws_client::{Link, WsClient, WsConfig};

/// What the user asked for, so an answer can be told apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Send,
    Steer,
}

/// What came of an [`Action`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(Action),
    /// The host refused or could not be reached. `code` lets the screen word it; `detail` is the host's own text (for the log, not for the user).
    Failed { action: Action, code: ErrorCode, detail: String },
}

pub struct RemoteView {
    t: Transport,
    board: BoardMirror,
    sessions: SessionMirror,
    asked: HashMap<RequestId, Action>,
}

impl RemoteView {
    /// Starts connecting in the background (see [`WsClient::connect`]).
    pub fn connect(cfg: WsConfig, waker: Option<crate::ws_client::Waker>) -> Self {
        Self::over(Transport::WebSocket(WsClient::connect(cfg, waker)))
    }

    pub fn over(t: Transport) -> Self {
        Self { t, board: BoardMirror::default(), sessions: SessionMirror::default(), asked: HashMap::new() }
    }

    pub fn link(&self) -> Option<Link> {
        match &self.t {
            Transport::WebSocket(w) => Some(w.link()),
            Transport::InProcess(_) => None,
        }
    }

    fn ready(&self) -> bool {
        match &self.t {
            Transport::WebSocket(w) => w.is_connected(),
            Transport::InProcess(_) => true,
        }
    }

    /// One turn of what a view does: ask for what the mirrors lack (once connected), fold in what arrived. Returns what arrived and the
    /// outcomes of the user's actions among it.
    pub fn pump(&mut self) -> (Vec<Envelope>, Vec<Outcome>) {
        if self.ready() {
            if self.board.needs_fetch() {
                let id = self.t.send(Command::BoardSnapshot { project: None, card: None, lanes: vec![], all: Some(true) });
                self.board.fetch_sent(id);
            }
            if self.sessions.needs_list() {
                let id = self.t.send(SessionMirror::list_command());
                self.sessions.list_sent(id);
            }
            for (key, cmd) in self.sessions.wanted(FIRST_PAGE) {
                let id = self.t.send(cmd);
                self.sessions.sent(&key, id);
            }
        }
        let arrived = self.t.poll();
        let mut outcomes = Vec::new();
        for env in &arrived {
            match &env.event {
                Event::Reply { id, .. } => {
                    if let Some(a) = self.asked.remove(id) {
                        outcomes.push(Outcome::Done(a));
                    }
                }
                Event::Error { id: Some(id), error } => {
                    if let Some(action) = self.asked.remove(id) {
                        let ProtoError { code, message, .. } = error.clone();
                        outcomes.push(Outcome::Failed { action, code, detail: message });
                    }
                }
                _ => {}
            }
            self.board.apply(env.clone());
            self.sessions.apply(env.clone());
        }
        (arrived, outcomes)
    }

    /// The sessions the host has, newest activity unknown: in the order of their keys, so the list does not jump.
    pub fn sessions(&self) -> Vec<&SessionInfo> {
        let mut v: Vec<&SessionInfo> = self.sessions.keys().filter_map(|k| self.sessions.session(k)).map(|s| &s.info).collect();
        v.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        v
    }

    /// The transcript of `key` as plain lines (who said it, then the text). Asks the host for the newest page the first time.
    pub fn transcript(&mut self, key: &str) -> Vec<String> {
        self.sessions.want(key);
        let Some(s) = self.sessions.session(key) else { return Vec::new() };
        s.window()
            .iter()
            .filter_map(|i| match i {
                moe_proto::Item::User { text, .. } => Some(format!("> {text}")),
                moe_proto::Item::Agent { text, .. } => Some(text.clone()),
                moe_proto::Item::Error { text } => Some(format!("! {text}")),
                _ => None,
            })
            .collect()
    }

    /// How many cards each lane holds on the remote board, in lane order.
    pub fn lane_counts(&self) -> Vec<(Lane, usize)> {
        Lane::ALL.iter().map(|l| (*l, self.board.cards().iter().filter(|c| c.lane == *l).count())).collect()
    }

    /// The cards of `project` (a project key) in the board's order.
    pub fn board_cards(&mut self, project: &str) -> std::sync::Arc<Vec<moe_proto::CardView>> {
        self.board.project(project)
    }

    pub fn board(&self) -> &BoardMirror {
        &self.board
    }

    pub fn session_mirror(&self) -> &SessionMirror {
        &self.sessions
    }

    pub fn send_message(&mut self, key: &str, text: &str) -> RequestId {
        let id = self.t.send(Command::Send { session_id: key.to_string(), message: text.to_string(), priority: None, images: vec![], files: vec![], uploads: vec![] });
        self.asked.insert(id, Action::Send);
        id
    }

    pub fn steer(&mut self, key: &str, text: &str) -> RequestId {
        let id = self.t.send(Command::Steer { session_id: key.to_string(), message: text.to_string() });
        self.asked.insert(id, Action::Steer);
        id
    }

    /// For tests and tools that send other commands: the answer arrives in what [`Self::pump`] returns.
    pub fn send(&mut self, cmd: Command) -> RequestId {
        self.t.send(cmd)
    }

    pub fn transport(&self) -> &Transport {
        &self.t
    }

    /// The reply of an answered `Reply` of kind `Sessions` etc. is read by the mirrors; this is for a caller that wants the raw one.
    pub fn is_reply_to(env: &Envelope, id: RequestId) -> Option<Result<&Reply, &ProtoError>> {
        match &env.event {
            Event::Reply { id: i, reply } if *i == id => Some(Ok(reply)),
            Event::Error { id: Some(i), error } if *i == id => Some(Err(error)),
            _ => None,
        }
    }
}
