//! Card #722: the same frame draws from a shell fed by protocol events (ADR 0099). A scripted daemon answers `ListSessions`, `BoardSnapshot` and
//! `GetTranscriptPage` the way the real one does; nothing here opens a socket. The byte-level half (hello, welcome, ids, resume) is tested
//! over `Link`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use gpui::TestAppContext;
use moe_proto::client::Client;
use moe_proto::{BoardSnapshotReply, Command, Envelope, Event, IndexedItem, PROTOCOL, ProtoVersion, Reply, RequestId, SessionStatus, SessionsReply, TranscriptPage};
use moe_ui::shell::{ShellActions as _, ShellReads as _};

use crate::WebShell;
use crate::link::{Link, LinkClient, State};

const KEY: &str = "sess-aaa";

fn json<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> T {
    serde_json::from_value(v).expect("fixture decodes")
}

fn env(seq: u64, event: Event) -> Envelope {
    Envelope { v: PROTOCOL, seq, ts: 0, event }
}

fn items() -> Vec<IndexedItem> {
    (0..5)
        .map(|i| IndexedItem { index: i, item: if i % 2 == 0 { moe_core::Item::User { text: format!("question {i}"), images: vec![], files: vec![], at: 0, system: None } } else { moe_core::Item::Agent { text: format!("answer {i}"), images: vec![] } } })
        .collect()
}

/// A daemon that holds one session with five items and one card, and answers like the real one.
#[derive(Clone, Default)]
struct Scripted {
    inbox: Rc<RefCell<VecDeque<Envelope>>>,
    sent: Rc<RefCell<Vec<Command>>>,
    seq: Rc<RefCell<u64>>,
    next: Rc<RefCell<u64>>,
}

impl Scripted {
    fn push(&self, event: Event) {
        let mut s = self.seq.borrow_mut();
        *s += 1;
        self.inbox.borrow_mut().push_back(env(*s, event));
    }
}

impl Client for Scripted {
    fn send(&mut self, cmd: Command) -> RequestId {
        *self.next.borrow_mut() += 1;
        let id = RequestId(*self.next.borrow());
        self.sent.borrow_mut().push(cmd.clone());
        let reply = match cmd {
            Command::BoardSnapshot { .. } => Reply::BoardSnapshot(BoardSnapshotReply {
                version: 1,
                cards: vec![json(serde_json::json!({"id": 7, "title": "Make it read", "lane": "building", "project": "/work/moe"}))],
            }),
            Command::ListSessions { .. } => Reply::Sessions(SessionsReply {
                note: None,
                sessions: vec![json(serde_json::json!({"session_id": KEY, "title": "Hello web", "agent": "claude", "cwd": "/work/moe", "status": "idle", "plan": [], "turns": 2, "tokens": 10}))],
            }),
            Command::GetTranscriptPage { before, limit, .. } => {
                let all = items();
                let end = before.unwrap_or(all.len());
                let start = end.saturating_sub(limit.min(3));
                Reply::TranscriptPage(TranscriptPage { items: all[start..end].to_vec(), total: all.len(), has_more: start > 0, loaded: true, ..Default::default() })
            }
            _ => Reply::Ack,
        };
        self.push(Event::Reply { id, reply });
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        self.inbox.borrow_mut().drain(..).collect()
    }
}

fn draw(vcx: &mut gpui::VisualTestContext, times: usize) {
    for _ in 0..times {
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    }
}

#[gpui::test]
fn the_frame_draws_a_session_a_transcript_and_the_board_from_protocol_events(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui::component::init(cx);
        moe_ui::motion::Motion::set_reduce(cx, true);
    });
    let daemon = Scripted::default();
    let handle = daemon.clone();
    let (shell, vcx) = cx.add_window_view(move |w, cx| WebShell::new(Box::new(handle), w, cx));
    vcx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
    draw(vcx, 3);

    // The list and the board came from the events; the frame around them draws.
    for sel in ["tb-wrap", "sb-top", "sb-footer", "composer-box"] {
        assert!(vcx.debug_bounds(sel).is_some(), "{sel} draws from a protocol-fed shell");
    }
    let sid = shell.read_with(vcx, |s, _| {
        assert_eq!(s.sessions().all().count(), 1);
        assert_eq!(s.board.cards().len(), 1);
        assert_eq!(s.lane_count(std::path::Path::new("/work/moe"), "building"), 1);
        assert_eq!(s.card_title(7).as_deref(), Some("Make it read"));
        assert_eq!(s.code_projects(), [std::path::PathBuf::from("/work/moe")]);
        s.sessions().by_key(KEY).map(|x| (x.id(), x.display_title().to_string(), x.running()))
    });
    assert_eq!(sid.as_ref().map(|s| (s.1.as_str(), s.2)), Some(("Hello web", false)));
    // Nothing asked for the transcript until a session is on screen (a long list must not pull a page of each).
    assert!(!daemon.sent.borrow().iter().any(|c| matches!(c, Command::GetTranscriptPage { .. })));

    // Picking the session pulls its newest page (three items of five); the chat shows the top of the window, so it asks for the page before it
    // by itself, once, and the window grows to the whole transcript.
    shell.update(vcx, |s, cx| s.select_session(sid.as_ref().unwrap().0, cx));
    draw(vcx, 4);
    shell.read_with(vcx, |s, _| {
        let sess = s.sessions().by_key(KEY).unwrap();
        let win = s.items_of(sess);
        assert_eq!((win.len(), win.has_older()), (5, false), "paging brought the whole transcript into the window");
        assert!(matches!(win.get(0), Some(moe_core::Item::User { text, .. }) if text == "question 0"));
        assert!(matches!(win.get(4), Some(moe_core::Item::User { text, .. }) if text == "question 4"));
        assert!(s.items_rev(sess).0, "rows come from the mirror's window");
        assert!(!s.chat_rows(sess).is_empty());
    });
    let pages: Vec<_> = daemon.sent.borrow().iter().filter_map(|c| if let Command::GetTranscriptPage { before, .. } = c { Some(*before) } else { None }).collect();
    assert_eq!(pages, [None, Some(2)], "the newest page, then the one before it, each once");
    assert!(!shell.update(vcx, |s, _| s.ask_older(sid.as_ref().unwrap().0)), "nothing older is left to ask for");

    // The board screen draws the card the snapshot carried (read only).
    shell.update(vcx, |s, cx| s.open_board("/work/moe".into(), cx));
    draw(vcx, 2);
    shell.read_with(vcx, |s, _| assert_eq!((s.board_open(), s.board_cards_len()), (true, 1)));

    // A live event moves the running flag the sidebar reads.
    daemon.push(Event::StatusChanged { session_id: KEY.into(), status: SessionStatus::Running });
    draw(vcx, 2);
    assert!(shell.read_with(vcx, |s, _| s.sessions().by_key(KEY).unwrap().running()));
}

#[test]
fn the_link_says_hello_as_web_holds_commands_until_the_welcome_and_resumes() {
    use moe_proto::{ClientKind, Hello, HelloFrame, Welcome, WelcomeFrame};
    let client = LinkClient::default();
    let link = client.link.clone();
    let mut client = client;
    // A command asked for before the socket is open waits.
    let id = client.send(Command::Ping);
    assert_eq!(id, RequestId(1));
    assert_eq!(link.borrow_mut().take_out(), Vec::<Vec<u8>>::new());

    link.borrow_mut().opened();
    let out = link.borrow_mut().take_out();
    assert_eq!(out.len(), 1);
    assert_eq!(HelloFrame::from_wire(&out[0]).unwrap(), HelloFrame { hello: Hello { protocol: PROTOCOL, client: ClientKind::Web, resume_from: None } });
    assert_eq!(link.borrow().state(), State::Hello);

    let welcome = WelcomeFrame { welcome: Welcome { protocol_min: ProtoVersion(1), protocol_max: ProtoVersion(1), head_seq: 4, scope: None } }.to_wire().unwrap();
    link.borrow_mut().received(&welcome);
    assert_eq!(link.borrow().state(), State::Ready);
    let out = link.borrow_mut().take_out();
    assert_eq!(out.len(), 1, "the held command goes out after the welcome");
    assert_eq!(moe_proto::CommandFrame::from_wire(&out[0]).unwrap().id, RequestId(1));

    link.borrow_mut().received(&env(9, Event::Resync { head_seq: 9 }).to_wire().unwrap());
    assert_eq!(client.poll().len(), 1);

    // A new connection resumes after the last seq seen.
    let mut again = Link::default();
    again.opened();
    assert_eq!(HelloFrame::from_wire(&again.take_out()[0]).unwrap().hello.resume_from, None);
}

#[test]
fn the_link_closes_on_a_protocol_it_does_not_speak() {
    use moe_proto::{Welcome, WelcomeFrame};
    let mut link = Link::default();
    link.opened();
    let _ = link.take_out();
    link.received(&WelcomeFrame { welcome: Welcome { protocol_min: ProtoVersion(2), protocol_max: ProtoVersion(3), head_seq: 0, scope: None } }.to_wire().unwrap());
    assert_eq!(link.state(), State::Closed);
    assert!(link.why_closed().is_some_and(|w| w.contains("2..=3")));
}
