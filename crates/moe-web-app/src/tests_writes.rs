//! Card #724: the browser client's writes and its single-window screens, headless. A scripted daemon answers like the real one for a device of
//! scope `control` and for one of scope `read` (the real refusal is `moe-daemon/src/policy.rs`, tested there; here the daemon says `forbidden`
//! and the page must cope). A fake [`Platform`] stands in for the browser's clipboard, picker and download.

#![allow(clippy::redundant_closure_for_method_calls)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use gpui::{ClipboardItem, Task, TestAppContext};
use moe_proto::client::Client;
use moe_proto::{BlobData, BlobStored, BoardSnapshotReply, Command, Envelope, ErrorCode, Event, PROTOCOL, ProtoError, Reply, RequestId, SessionsReply};
use moe_ui::platform::{Gesture, PickedFile, PickPaths, Platform};
use moe_ui::shell::ShellActions as _;

use crate::{Scope, Screen, WebShell};

const KEY: &str = "sess-aaa";
const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 1, 2, 3];

#[derive(Clone)]
struct Daemon {
    inbox: Rc<RefCell<VecDeque<Envelope>>>,
    sent: Rc<RefCell<Vec<Command>>>,
    next: Rc<Cell<u64>>,
    scope: &'static str,
    running: bool,
}

impl Daemon {
    fn new(scope: &'static str, running: bool) -> Self {
        Self { inbox: Rc::default(), sent: Rc::default(), next: Rc::default(), scope, running }
    }

    fn writes(&self) -> Vec<Command> {
        self.sent.borrow().iter().filter(|c| matches!(c, Command::Send { .. } | Command::Steer { .. } | Command::MoveCard { .. } | Command::UploadBlob { .. } | Command::UploadFile { .. } | Command::UploadChunk { .. } | Command::UploadFinish { .. } | Command::GetBlob { .. })).cloned().collect()
    }
}

impl Client for Daemon {
    fn send(&mut self, cmd: Command) -> RequestId {
        self.next.set(self.next.get() + 1);
        let id = RequestId(self.next.get());
        self.sent.borrow_mut().push(cmd.clone());
        let read_only = self.scope == "read";
        let forbidden = || Err(ProtoError::new(ErrorCode::Forbidden, format!("{} needs the control scope; this device is read-only", cmd.kind())));
        let answer: Result<Reply, ProtoError> = match &cmd {
            Command::BoardSnapshot { .. } => Ok(Reply::BoardSnapshot(BoardSnapshotReply { version: 1, cards: vec![serde_json::from_value(serde_json::json!({"id": 7, "title": "Make it read", "lane": "building", "project": "/work/moe"})).unwrap()] })),
            Command::ListSessions { .. } => Ok(Reply::Sessions(SessionsReply {
                note: None,
                sessions: vec![serde_json::from_value(serde_json::json!({"session_id": KEY, "title": "Hello web", "agent": "claude", "cwd": "/work/moe", "status": if self.running { "running" } else { "idle" }, "plan": [], "turns": 2, "tokens": 10})).unwrap()],
            })),
            Command::GetTranscriptPage { .. } => Ok(Reply::TranscriptPage(moe_proto::TranscriptPage { items: vec![], total: 0, has_more: false, loaded: true, ..Default::default() })),
            Command::UploadBlob { .. } | Command::UploadFile { .. } | Command::UploadChunk { .. } | Command::UploadFinish { .. } | Command::GetBlob { .. } | Command::Send { .. } | Command::Steer { .. } | Command::MoveCard { .. } if read_only => forbidden(),
            Command::UploadBlob { .. } | Command::UploadFile { .. } | Command::UploadFinish { .. } => Ok(Reply::BlobStored(BlobStored { sha256: SHA.into() })),
            Command::GetBlob { .. } => Ok(Reply::Blob(BlobData { mime: "image/png".into(), data: "iVBORw0BAgM=".into() })),
            _ => Ok(Reply::Ack),
        };
        let event = match answer {
            Ok(reply) => Event::Reply { id, reply },
            Err(error) => Event::Error { id: Some(id), error },
        };
        self.inbox.borrow_mut().push_back(Envelope { v: PROTOCOL, seq: id.0, ts: 0, event });
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        self.inbox.borrow_mut().drain(..).collect()
    }

    fn scope(&self) -> Option<String> {
        Some(self.scope.to_string())
    }
}

/// What the page's browser APIs were asked.
#[derive(Default)]
struct Browser {
    clipboard: RefCell<Option<ClipboardItem>>,
    reads: Cell<u32>,
    picks: Cell<u32>,
    to_pick: RefCell<Vec<PickedFile>>,
    saved: RefCell<Vec<(String, String, Vec<u8>)>>,
}

struct FakeBrowser(Rc<Browser>);

impl Platform for FakeBrowser {
    fn pick_paths(&self, cx: &mut gpui::App, _: PickPaths) -> Task<Option<Vec<std::path::PathBuf>>> {
        cx.spawn(async move |_| None)
    }
    fn pick_new_path(&self, cx: &mut gpui::App, _: &std::path::Path, _: Option<&str>) -> Task<Option<std::path::PathBuf>> {
        cx.spawn(async move |_| None)
    }
    fn read_clipboard(&self, _: &gpui::App) -> Option<ClipboardItem> {
        None // the web has no synchronous read
    }
    fn read_clipboard_in(&self, cx: &mut gpui::App, _: &Gesture) -> Task<Option<ClipboardItem>> {
        self.0.reads.set(self.0.reads.get() + 1);
        let item = self.0.clipboard.borrow().clone();
        cx.spawn(async move |_| item)
    }
    fn pick_files(&self, cx: &mut gpui::App, _: &Gesture, _images_only: bool) -> Task<Vec<PickedFile>> {
        self.0.picks.set(self.0.picks.get() + 1);
        let files = std::mem::take(&mut *self.0.to_pick.borrow_mut());
        cx.spawn(async move |_| files)
    }
    fn save_bytes(&self, cx: &mut gpui::App, name: &str, mime: &str, bytes: Vec<u8>) -> Task<bool> {
        self.0.saved.borrow_mut().push((name.into(), mime.into(), bytes));
        cx.spawn(async move |_| true)
    }
    fn open_path(&self, _: &std::ffi::OsStr) -> std::io::Result<()> {
        Err(std::io::Error::other("a page opens no host path"))
    }
    fn open_in_app(&self, _: &std::path::Path, _: Option<&str>) -> std::io::Result<()> {
        Err(std::io::Error::other("a page opens no app"))
    }
    fn installed_editors(&self) -> Vec<&'static str> {
        vec![]
    }
}

fn draw(vcx: &mut gpui::VisualTestContext, times: usize) {
    for _ in 0..times {
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx.run_until_parked();
    }
}

type Rig<'a> = (Daemon, Rc<Browser>, gpui::Entity<WebShell>, &'a mut gpui::VisualTestContext);

fn rig<'a>(cx: &'a mut TestAppContext, scope: &'static str, running: bool) -> Rig<'a> {
    let browser = Rc::new(Browser::default());
    let b = browser.clone();
    cx.update(|cx| {
        gpui::component::init(cx);
        moe_ui::motion::Motion::set_reduce(cx, true);
        moe_ui::platform::install(cx, FakeBrowser(b));
    });
    let daemon = Daemon::new(scope, running);
    let handle = daemon.clone();
    let (shell, vcx) = cx.add_window_view(move |w, cx| WebShell::new(Box::new(handle), w, cx));
    vcx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
    draw(vcx, 3);
    let sid = shell.read_with(vcx, |s, _| {
        use moe_ui::shell::ShellReads as _;
        s.sessions().by_key(KEY).map(|x| x.id()).expect("the session is listed")
    });
    shell.update(vcx, |s, cx| s.select_session(sid, cx));
    draw(vcx, 3);
    (daemon, browser, shell, vcx)
}

fn type_in(shell: &gpui::Entity<WebShell>, vcx: &mut gpui::VisualTestContext, text: &str) {
    shell.update_in(vcx, |s, w, cx| s.textarea.update(cx, |t, cx| t.set_value(text, w, cx)));
}

fn typed(shell: &gpui::Entity<WebShell>, vcx: &mut gpui::VisualTestContext) -> String {
    shell.read_with(vcx, |s, cx| s.textarea.read(cx).value().to_string())
}

fn image_item() -> ClipboardItem {
    ClipboardItem { entries: vec![gpui::ClipboardEntry::Image(gpui::Image::from_bytes(gpui::ImageFormat::Png, PNG.to_vec()))] }
}

#[gpui::test]
fn settings_and_the_task_manager_are_screens_of_the_one_window_and_the_switch_turns_them_off(cx: &mut TestAppContext) {
    let (_daemon, _browser, shell, vcx) = rig(cx, "control", false);
    for sel in ["screen-settings", "screen-taskmgr"] {
        assert!(vcx.debug_bounds(sel).is_none(), "{sel} is closed at first");
    }
    // Settings opens over the frame, in this window, and the same call (⌘,) closes it.
    shell.update_in(vcx, |s, w, cx| s.open_settings(w, cx));
    draw(vcx, 3);
    assert_eq!(shell.read_with(vcx, |s, _| s.screen()), Screen::Settings);
    assert!(vcx.debug_bounds("screen-settings").is_some() && vcx.debug_bounds("screen-close").is_some());
    shell.update_in(vcx, |s, w, cx| s.open_settings(w, cx));
    draw(vcx, 2);
    assert!(vcx.debug_bounds("screen-settings").is_none() && shell.read_with(vcx, |s, _| s.screen()) == Screen::Chat);

    // The Task Manager is the Resources pane of the desktop, as a screen here; one screen at a time; the close control goes back.
    shell.update_in(vcx, |s, w, cx| s.toggle_pane(moe_ui::tiles::Pane::Resources, w, cx));
    draw(vcx, 3);
    assert!(vcx.debug_bounds("screen-taskmgr").is_some());
    shell.update_in(vcx, |s, w, cx| s.open_settings(w, cx));
    draw(vcx, 3);
    assert!(vcx.debug_bounds("screen-settings").is_some() && vcx.debug_bounds("screen-taskmgr").is_none(), "opening one replaces the other");
    shell.update(vcx, |s, cx| s.close_screen(cx));
    draw(vcx, 2);
    assert!(vcx.debug_bounds("screen-settings").is_none() && vcx.debug_bounds("composer-box").is_some(), "back to the conversation");

    // The switch off: both stay unavailable, as before the card.
    shell.update(vcx, |s, cx| s.set_single_window(false, cx));
    shell.update_in(vcx, |s, w, cx| s.open_settings(w, cx));
    shell.update_in(vcx, |s, w, cx| s.toggle_pane(moe_ui::tiles::Pane::Resources, w, cx));
    draw(vcx, 2);
    assert_eq!(shell.read_with(vcx, |s, _| s.screen()), Screen::Chat);
    assert!(vcx.debug_bounds("screen-settings").is_none() && vcx.debug_bounds("screen-taskmgr").is_none());
}

#[gpui::test]
fn the_clipboard_is_read_only_inside_a_paste_and_a_picture_becomes_an_upload(cx: &mut TestAppContext) {
    let (daemon, browser, shell, vcx) = rig(cx, "control", false);
    *browser.clipboard.borrow_mut() = Some(ClipboardItem::new_string("pasted words".into()));
    // Drawing, pumping and the daemon's own events never touch the clipboard.
    draw(vcx, 4);
    shell.update(vcx, |s, cx| {
        s.pump(cx);
    });
    assert_eq!((browser.reads.get(), shell.read_with(vcx, |s, _| s.clipboard_reads)), (0, 0));

    // The user's paste reads it once; text lands in the box on the next frame.
    assert!(shell.update(vcx, |s, cx| s.composer_paste(cx)), "the page handles the paste itself: the sync path would find nothing");
    vcx.run_until_parked();
    draw(vcx, 2);
    assert_eq!(browser.reads.get(), 1);
    assert_eq!(typed(&shell, vcx), "pasted words");

    // A picture on the clipboard goes up by UploadBlob and is shown in the composer.
    *browser.clipboard.borrow_mut() = Some(image_item());
    shell.update(vcx, |s, cx| s.composer_paste(cx));
    vcx.run_until_parked();
    draw(vcx, 3);
    assert_eq!(browser.reads.get(), 2);
    let up: Vec<_> = daemon.writes();
    assert!(matches!(up.as_slice(), [Command::UploadBlob { mime, data }] if mime == "image/png" && data == "iVBORw0BAgM="), "{up:?}");
    assert_eq!(shell.read_with(vcx, |s, _| (s.attachments.len(), s.attachments[0].sha256.clone())), (1, Some(SHA.to_string())));
    assert!(vcx.debug_bounds("att-rm-0").is_some(), "the picture shows in the composer");
}

#[gpui::test]
fn a_control_device_uploads_sends_steers_moves_and_downloads_by_blob(cx: &mut TestAppContext) {
    let (daemon, browser, shell, vcx) = rig(cx, "control", false);
    assert_eq!(shell.read_with(vcx, |s, _| s.scope()), Scope::Control);

    // The attach button opens the picker inside the click; the bytes go up, never a path.
    browser.to_pick.borrow_mut().push(PickedFile { name: "shot.png".into(), mime: "image/png".into(), bytes: PNG.to_vec() });
    shell.update(vcx, |s, cx| s.composer_pick_images(cx));
    vcx.run_until_parked();
    draw(vcx, 2);
    assert_eq!(browser.picks.get(), 1);
    // A file the host would not take is refused in the page, before it is encoded.
    shell.update(vcx, |s, cx| s.attach_image("text/html", b"<script>".to_vec(), cx));
    shell.update(vcx, |s, cx| s.attach_image("image/png", vec![0; crate::compose::MAX_BLOB_BYTES + 1], cx));
    for n in 0..crate::compose::MAX_ATTACHMENTS + 2 {
        shell.update(vcx, |s, cx| s.attach_image("image/png", vec![n as u8], cx));
    }
    draw(vcx, 2);
    assert_eq!(shell.read_with(vcx, |s, _| s.attachments.len()), crate::compose::MAX_ATTACHMENTS, "the count is limited");
    assert_eq!(daemon.writes().iter().filter(|c| matches!(c, Command::UploadBlob { .. })).count(), crate::compose::MAX_ATTACHMENTS);
    shell.update(vcx, |s, cx| {
        for n in (1..crate::compose::MAX_ATTACHMENTS).rev() {
            s.composer_remove_image(n, cx);
        }
    });

    // Send names the uploaded picture by hash.
    type_in(&shell, vcx, "look at this");
    shell.update_in(vcx, |s, w, cx| s.composer_submit(w, cx));
    draw(vcx, 2);
    let sent = daemon.writes();
    let Some(Command::Send { session_id, message, images, files, .. }) = sent.last() else { panic!("a send: {sent:?}") };
    assert_eq!((session_id.as_str(), message.as_str(), files.len()), (KEY, "look at this", 0));
    assert_eq!(images.iter().map(|i| (i.mime.as_str(), i.sha256.as_str())).collect::<Vec<_>>(), [("image/png", SHA)]);
    assert_eq!((typed(&shell, vcx).as_str(), shell.read_with(vcx, |s, _| s.attachments.len())), ("", 0), "the composer is clear after a send");

    // A card moves through MoveCard, shown at once.
    shell.update(vcx, |s, cx| s.board_move_card(7, "needs_you", cx)).expect("a control device may move a card");
    let moved = daemon.writes();
    assert!(matches!(moved.last(), Some(Command::MoveCard { card: 7, lane: moe_proto::Lane::NeedsYou, .. })));

    // A picture comes down by GetBlob and goes to the page's save, as bytes.
    shell.update(vcx, |s, cx| s.download_blob(SHA, "shot.png", cx));
    vcx.run_until_parked();
    draw(vcx, 2);
    assert_eq!(browser.saved.borrow().clone(), vec![("shot.png".to_string(), "image/png".to_string(), PNG.to_vec())]);
}

#[gpui::test]
fn a_running_turn_is_steered_not_sent(cx: &mut TestAppContext) {
    let (daemon, _browser, shell, vcx) = rig(cx, "control", true);
    type_in(&shell, vcx, "mid-turn words");
    shell.update_in(vcx, |s, w, cx| s.composer_submit(w, cx));
    assert!(matches!(daemon.writes().as_slice(), [Command::Steer { session_id, message }] if session_id == KEY && message == "mid-turn words"), "{:?}", daemon.writes());
}

#[gpui::test]
fn a_read_device_sees_everything_and_can_write_nothing(cx: &mut TestAppContext) {
    let (daemon, browser, shell, vcx) = rig(cx, "read", false);
    assert_eq!(shell.read_with(vcx, |s, _| s.scope()), Scope::Read);
    *browser.clipboard.borrow_mut() = Some(image_item());
    browser.to_pick.borrow_mut().push(PickedFile { name: "a.png".into(), mime: "image/png".into(), bytes: PNG.to_vec() });

    // The page does not even ask: no upload, no send, no move, no download, and the user is told why.
    shell.update(vcx, |s, cx| s.composer_pick_images(cx));
    shell.update(vcx, |s, cx| s.composer_paste(cx));
    vcx.run_until_parked();
    type_in(&shell, vcx, "hello");
    shell.update_in(vcx, |s, w, cx| s.composer_submit(w, cx));
    assert!(shell.update(vcx, |s, cx| s.board_move_card(7, "needs_you", cx)).is_err());
    shell.update(vcx, |s, cx| s.download_blob(SHA, "a.png", cx));
    draw(vcx, 3);
    assert_eq!(daemon.writes(), vec![], "nothing was sent for a read device");
    assert!(browser.saved.borrow().is_empty());
    assert_eq!(shell.read_with(vcx, |s, _| s.attachments.len()), 0);
    assert_eq!(browser.picks.get(), 0, "the picker was not opened for a device that cannot upload");

    // If the daemon is asked anyway (an older page, another client) it says forbidden, and a card shown moved goes back.
    shell.update(vcx, |s, cx| {
        let id = s.client.send(Command::UploadBlob { mime: "image/png".into(), data: "aGk=".into() });
        s.pending.insert(id, crate::compose::Pending::Upload(99));
        s.pump(cx);
    });
    draw(vcx, 2);
    let err = shell.read_with(vcx, |s, _| s.pending.is_empty());
    assert!(err, "the refusal was taken as the answer");
    let lane_before = shell.read_with(vcx, |s, _| s.board.cards()[0].lane);
    shell.update(vcx, |s, cx| {
        let before = s.board.show_lane(7, moe_proto::Lane::NeedsYou).unwrap();
        let id = s.client.send(Command::MoveCard { card: 7, lane: moe_proto::Lane::NeedsYou, note: None, depends_on: None, project: None });
        s.pending.insert(id, crate::compose::Pending::Move { card: 7, guessed: moe_proto::Lane::NeedsYou, before });
        s.pump(cx);
    });
    draw(vcx, 2);
    assert_eq!(shell.read_with(vcx, |s, _| s.board.cards()[0].lane), lane_before, "a refused move is taken back");
}

#[test]
fn the_welcome_tells_the_page_its_scope_and_an_older_daemon_tells_nothing() {
    use moe_proto::{ProtoVersion, Welcome, WelcomeFrame};
    for (said, want) in [(Some("control"), Scope::Control), (Some("read"), Scope::Read), (None, Scope::Unknown), (Some("root"), Scope::Unknown)] {
        let client = crate::link::LinkClient::default();
        assert_eq!(client.scope(), None, "nothing before the welcome");
        client.link.borrow_mut().opened();
        let welcome = WelcomeFrame { welcome: Welcome { protocol_min: ProtoVersion(1), protocol_max: PROTOCOL, head_seq: 0, scope: said.map(str::to_string) } };
        client.link.borrow_mut().received(&welcome.to_wire().unwrap());
        assert_eq!(Scope::parse(client.scope().as_deref()), want, "{said:?}");
    }
    assert!(!Scope::Unknown.writes() && !Scope::Read.writes() && Scope::Control.writes(), "only control enables a write");
}

#[gpui::test]
fn any_file_is_picked_uploaded_by_name_and_sent_by_hash(cx: &mut TestAppContext) {
    let (daemon, browser, shell, vcx) = rig(cx, "control", false);
    browser.to_pick.borrow_mut().push(PickedFile { name: "../../report.pdf".into(), mime: "application/pdf".into(), bytes: b"%PDF-1.7".to_vec() });
    shell.update(vcx, |s, cx| s.composer_pick_images(cx));
    vcx.run_until_parked();
    draw(vcx, 2);
    let up = daemon.writes();
    assert!(matches!(up.as_slice(), [Command::UploadFile { name, mime, .. }] if name == "../../report.pdf" && mime == "application/pdf"), "the host sanitises the name: {up:?}");
    // Too big or empty is refused in the page before it is encoded; the host judges again.
    shell.update(vcx, |s, cx| s.attach_file("big.bin", "application/octet-stream", vec![0; crate::compose::MAX_BLOB_BYTES + 1], cx));
    shell.update(vcx, |s, cx| s.attach_file("empty", "text/plain", vec![], cx));
    assert_eq!(daemon.writes().len(), 1);
    type_in(&shell, vcx, "see the file");
    shell.update_in(vcx, |s, w, cx| s.composer_submit(w, cx));
    draw(vcx, 2);
    let sent = daemon.writes();
    let Some(Command::Send { images, files, uploads, .. }) = sent.last() else { panic!("a send: {sent:?}") };
    assert_eq!((images.len(), files.len(), uploads.as_slice()), (0, 0, [SHA.to_string()].as_slice()), "the file travels by hash, never by path");
}

#[gpui::test]
fn a_read_device_cannot_attach_a_file(cx: &mut TestAppContext) {
    let (daemon, _browser, shell, vcx) = rig(cx, "read", false);
    shell.update(vcx, |s, cx| s.attach_file("a.txt", "text/plain", b"hi".to_vec(), cx));
    assert_eq!(daemon.writes(), vec![]);
    assert_eq!(shell.read_with(vcx, |s, _| s.attachments.len()), 0);
}

// Card #727: a presented file opens and downloads by GetBlob with the session and the path of the item, never a path read on the page.
#[gpui::test]
fn a_presented_file_card_fetches_by_blob_with_session_and_path(cx: &mut TestAppContext) {
    let (daemon, browser, shell, vcx) = rig(cx, "control", false);
    let sid = shell.read_with(vcx, |s, _| {
        use moe_ui::shell::ShellReads as _;
        assert!(!s.files_local() && s.files_by_blob(), "a browser holds no files and fetches by blob");
        s.sessions().by_key(KEY).map(|x| x.id()).unwrap()
    });
    shell.update(vcx, |s, cx| s.present_open(sid, "/work/moe/out/model.3mf".into(), cx));
    shell.update(vcx, |s, cx| s.present_download(sid, vec!["/work/moe/out/a.txt".into(), "/work/moe/out/b.txt".into()], cx));
    vcx.run_until_parked();
    draw(vcx, 2);
    let asked: Vec<_> = daemon.sent.borrow().iter().filter_map(|c| match c {
        Command::GetBlob { sha256, session_id: Some(s), path: Some(p) } => Some((sha256.clone(), s.clone(), p.clone())),
        _ => None,
    }).collect();
    assert_eq!(asked.len(), 3);
    assert!(asked.iter().all(|(h, s, _)| h.is_empty() && s == KEY), "{asked:?}");
    let saved: Vec<String> = browser.saved.borrow().iter().map(|(n, _, _)| n.clone()).collect();
    assert_eq!(saved, ["model.3mf", "a.txt", "b.txt"]);
}

#[gpui::test]
fn a_read_device_asks_for_no_presented_file(cx: &mut TestAppContext) {
    let (daemon, browser, shell, vcx) = rig(cx, "read", false);
    let sid = shell.read_with(vcx, |s, _| {
        use moe_ui::shell::ShellReads as _;
        s.sessions().by_key(KEY).map(|x| x.id()).unwrap()
    });
    shell.update(vcx, |s, cx| s.present_open(sid, "/work/moe/out/model.3mf".into(), cx));
    vcx.run_until_parked();
    assert!(daemon.sent.borrow().iter().all(|c| !matches!(c, Command::GetBlob { .. })));
    assert!(browser.saved.borrow().is_empty());
}

#[gpui::test]
fn a_file_above_700_kib_goes_up_in_pieces_and_a_small_one_in_one_frame(cx: &mut TestAppContext) {
    let (daemon, _browser, shell, vcx) = rig(cx, "control", false);
    let small = vec![1u8; crate::compose::CHUNK_FROM_BYTES];
    shell.update(vcx, |s, cx| s.attach_file("small.bin", "application/zip", small, cx));
    assert!(matches!(daemon.writes().as_slice(), [Command::UploadFile { .. }]), "at the threshold it is still one frame");
    let big: Vec<u8> = (0..=crate::compose::CHUNK_FROM_BYTES as u32).map(|i| (i % 251) as u8).collect();
    shell.update(vcx, |s, cx| s.attach_file("big.bin", "application/zip", big.clone(), cx));
    vcx.run_until_parked();
    let sent = daemon.writes();
    let rest = &sent[1..];
    let Some((Command::UploadFinish { upload_id, chunks, size, sha256, image, name, .. }, pieces)) = rest.split_last() else { panic!("finish last: {rest:?}") };
    assert_eq!((*chunks as usize, *size, *image, name.as_str()), (2, big.len() as u64, false, "big.bin"));
    assert_eq!(sha256.len(), 64);
    for (i, p) in pieces.iter().enumerate() {
        let Command::UploadChunk { upload_id: u, index, data } = p else { panic!("piece: {p:?}") };
        assert_eq!((u, *index as usize), (upload_id, i));
        assert!(data.len() < 1024 * 1024, "every frame is under the cap");
    }
}

// ---- Card #749: the host pill, the read device's composer and the progress of a file in pieces ----

fn theme(vcx: &mut gpui::VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    draw(vcx, 2);
}

#[test]
fn the_pill_names_the_host_of_the_page_without_its_port() {
    assert_eq!(crate::host_of("ws://office-mac.example.com:7420/v1/ws").as_deref(), Some("office-mac.example.com"));
    assert_eq!(crate::host_of("wss://moe.example.com/v1/ws").as_deref(), Some("moe.example.com"));
    assert_eq!(crate::host_of("ws://192.0.2.10:7420/v1/ws").as_deref(), Some("192.0.2.10"));
    assert_eq!(crate::host_of("ws://[2001:db8::1]:7420/v1/ws").as_deref(), Some("[2001:db8::1]"));
    assert_eq!(crate::host_of("ws:///v1/ws"), None);
}

/// A read device never sees a control action: no attach, no send, no remove, in light and dark; the pill says Read. A control device sees them.
#[gpui::test]
fn a_read_device_is_shown_no_control_action_and_the_pill_says_read(cx: &mut TestAppContext) {
    let (_daemon, _browser, shell, vcx) = rig(cx, "read", false);
    shell.update(vcx, |s, _| s.set_host("moe.example.com"));
    // A picture that was somehow there (an older page) shows no ×.
    shell.update(vcx, |s, _| s.attachments.push(crate::compose::Attached { id: 99, img: moe_core::Img::new("image/png", PNG.to_vec()), sha256: Some(SHA.into()), failed: false, file_name: None, parts: 0, parts_done: 0 }));
    for dark in [false, true] {
        theme(vcx, dark);
        assert!(vcx.debug_bounds("composer-box").is_some(), "the conversation is shown (dark={dark})");
        for sel in ["composer-attach", "composer-send", "att-rm-0", "file-rm-0", "composer-machine"] {
            assert!(vcx.debug_bounds(sel).is_none(), "{sel} is never drawn for a read device (dark={dark})");
        }
        assert!(vcx.debug_bounds("tb-host").is_some() && vcx.debug_bounds("tb-host-scope").is_some(), "the pill is drawn (dark={dark})");
    }
    let props = shell.update(vcx, |s, cx| {
        use moe_ui::shell::ShellActions as _;
        let p = moe_ui::theme::Pal::of(cx);
        let props = s.composer_props(&p, gpui::px(0.), cx);
        (props.read_only, props.empty, props.machines.is_none())
    });
    assert_eq!(props, (true, true, true));
    let pill = shell.read_with(vcx, |s, cx| {
        use moe_ui::shell::ShellReads as _;
        s.title_bar_model(&moe_ui::theme::Pal::of(cx)).host_pill
    });
    assert_eq!(pill, Some(moe_ui::chrome::HostPill { host: "moe.example.com".into(), up: true, control: false }));
    assert_eq!(moe_i18n::I18n::new(moe_i18n::Lang::PtBr).t("web-scope-read"), "Leitura");
}

#[gpui::test]
fn a_control_device_sees_its_actions_and_the_pill_says_control(cx: &mut TestAppContext) {
    let (_daemon, _browser, shell, vcx) = rig(cx, "control", false);
    shell.update(vcx, |s, _| s.set_host("moe.example.com"));
    type_in(&shell, vcx, "Segue o catálogo");
    draw(vcx, 2);
    for sel in ["composer-attach", "composer-send", "tb-host"] {
        assert!(vcx.debug_bounds(sel).is_some(), "{sel} is drawn for a control device");
    }
    let pill = shell.read_with(vcx, |s, cx| {
        use moe_ui::shell::ShellReads as _;
        s.title_bar_model(&moe_ui::theme::Pal::of(cx)).host_pill
    });
    assert_eq!(pill, Some(moe_ui::chrome::HostPill { host: "moe.example.com".into(), up: true, control: true }));
}

/// A file in pieces shows "x of y · part n of m" and a bar while it goes, "· sent" after; the cap per file is at the right. Light and dark.
#[gpui::test]
fn a_file_in_pieces_shows_its_progress_and_then_sent(cx: &mut TestAppContext) {
    use moe_ui::composer::FileUpload;
    let (_daemon, _browser, shell, vcx) = rig(cx, "control", false);
    // 13 pieces, as the frame shows.
    let big: Vec<u8> = (0..(12 * crate::compose::CHUNK_BYTES + 1000) as u32).map(|i| (i % 251) as u8).collect();
    let total = big.len() as u64;
    shell.update(vcx, |s, cx| s.attach_file("catalogo-loja.pdf", "application/pdf", big, cx));
    // Before any answer: piece 1 of 13, nothing counted yet.
    let fresh = crate::compose::Attached { id: 1, img: moe_core::Img::new("application/pdf", vec![0; total as usize]), sha256: None, failed: false, file_name: Some("x".into()), parts: 13, parts_done: 0 };
    assert_eq!(fresh.progress(), FileUpload::Sending { sent: 0, total, part: 1, parts: 13 });
    shell.update(vcx, |s, cx| {
        s.pump(cx);
    });
    draw(vcx, 2);
    // Every piece was taken and the finish named the file: sent.
    assert_eq!(shell.read_with(vcx, |s, _| (s.attachments[0].parts_done, s.attachments[0].progress())), (13, FileUpload::Sent));
    assert!(vcx.debug_bounds("file-upload-0").is_some() && vcx.debug_bounds("file-upload-bar-0").is_none(), "a sent file has no bar");

    // Midway (six pieces taken, the seventh in flight), as the daemon would leave it on a slow link.
    shell.update(vcx, |s, cx| {
        let a = &mut s.attachments[0];
        a.sha256 = None;
        a.parts_done = 6;
        cx.notify();
    });
    let mid = shell.read_with(vcx, |s, _| s.attachments[0].progress());
    assert_eq!(mid, FileUpload::Sending { sent: 6 * crate::compose::CHUNK_BYTES as u64, total, part: 7, parts: 13 });
    let mut seen = Vec::new();
    for dark in [false, true] {
        theme(vcx, dark);
        let chip = vcx.debug_bounds("file-upload-0").unwrap_or_else(|| panic!("the chip is drawn (dark={dark})"));
        let bar = vcx.debug_bounds("file-upload-bar-0").unwrap_or_else(|| panic!("the bar is drawn (dark={dark})"));
        let hint = vcx.debug_bounds("attach-hint").unwrap_or_else(|| panic!("the cap is drawn (dark={dark})"));
        seen.push((chip, bar, hint));
    }
    assert_eq!(seen[0], seen[1], "light and dark lay the chip out the same");
    let pt = moe_i18n::I18n::new(moe_i18n::Lang::PtBr);
    assert_eq!(pt.ta("upload-progress", &[("sent", "3.5 MB".into()), ("total", "6.2 MB".into()), ("part", 7.into()), ("parts", 13.into())]), "3.5 MB de 6.2 MB · parte 7 de 13");
    assert_eq!(pt.ta("upload-cap", &[("size", "8.0 MB".into())]), "até 8.0 MB por arquivo");
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        let i = moe_i18n::I18n::new(lang);
        for id in ["upload-progress", "upload-sent", "upload-cap", "web-scope-control", "web-scope-read", "web-host-up", "web-host-down", "machine-where", "machine-add", "machine-connected", "machine-connecting", "machine-disconnected"] {
            assert_ne!(i.t(id), id, "{id} missing in {}", lang.code());
        }
    }
}
