//! The writes of the browser client (card #724, ADR 0049 sections 2 and 9, ADR 0064): send and steer from the composer, pictures by
//! `UploadBlob`, pictures out by `GetBlob`, card moves. Every one is a protocol command, never a path of the host: what the user picks or
//! pastes is bytes in the page, and what the daemon keeps is named by its SHA-256.
//!
//! The device's scope decides what is enabled ([`Scope`]); it is a hint for the screen, since the daemon refuses a `read` device's write
//! itself (`moe-daemon/src/policy.rs`). The clipboard is read only from the handler of the user's own paste ([`moe_ui::platform::Gesture`]).

use base64::Engine as _;
use gpui::{ClipboardEntry, Context};
use moe_core::Img;
use moe_proto::{Command, ErrorCode, ImageRef, Lane, ProtoError, Reply, RequestId};
use moe_ui::platform::{Gesture, PickedFile, platform};

use crate::WebShell;

/// Most pictures one message may carry: what the host's stash holds (`moe-host` `STASH_MAX`) leaves room for other clients.
pub const MAX_ATTACHMENTS: usize = 8;
/// Largest picture the page uploads, the host's own cap (`moe-host` `BLOB_MAX_BYTES`): refused here before the bytes are encoded.
pub const MAX_BLOB_BYTES: usize = 8 * 1024 * 1024;
/// A file above this goes up in pieces (card #730, ADR 0104): one frame holds 1 MiB, and base64 makes 700 KiB of bytes about 930 KiB of text.
pub const CHUNK_FROM_BYTES: usize = 700 * 1024;
/// The size of each piece: well inside the frame cap.
pub const CHUNK_BYTES: usize = 512 * 1024;
/// What a message may carry in files in all (ADR 0103, `moe-host` `MESSAGE_FILES_MAX_BYTES`): the host judges it again.
pub const MAX_FILES_BYTES: usize = 16 * 1024 * 1024;

/// What the daemon said this device may do (ADR 0064).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Not told yet, or an older daemon: treated as `read`, so nothing is offered that may be refused.
    #[default]
    Unknown,
    Read,
    Control,
}

impl Scope {
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("control") => Self::Control,
            Some("read") => Self::Read,
            _ => Self::Unknown,
        }
    }

    /// Sends, steers, moves and uploads.
    pub fn writes(self) -> bool {
        self == Self::Control
    }
}

/// A picture in the composer: its bytes, and the hash the daemon gave once it was uploaded.
pub struct Attached {
    pub id: u64,
    pub img: Img,
    pub sha256: Option<String>,
    pub failed: bool,
    /// Set for a file that is not a picture (card #728): its name for the chip. It goes up by `UploadFile` and `Send.uploads`.
    pub file_name: Option<String>,
    /// Pieces of a chunked upload (card #730): how many, and how many the daemon took. 0 pieces: it goes up in one frame.
    pub parts: u32,
    pub parts_done: u32,
}

impl Attached {
    /// How far its upload is, for the chip (card #749): bytes and the piece in flight, or sent once the daemon named it.
    pub fn progress(&self) -> moe_ui::composer::FileUpload {
        let total = self.img.bytes.len() as u64;
        if self.sha256.is_some() {
            return moe_ui::composer::FileUpload::Sent;
        }
        let parts = self.parts.max(1);
        let sent = if self.parts == 0 { 0 } else { (u64::from(self.parts_done) * CHUNK_BYTES as u64).min(total) };
        moe_ui::composer::FileUpload::Sending { sent, total, part: (self.parts_done + 1).min(parts), parts }
    }
}

/// What a command in flight was for, so its answer lands in the right place.
pub enum Pending {
    Upload(u64),
    /// A piece of a chunked upload of that attachment: only a failure matters.
    Chunk(u64),
    Send,
    Move { card: i64, guessed: Lane, before: Lane },
    Download { name: String },
}

impl WebShell {
    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// Tells the user something in the toast stack, as the app itself ("Moe").
    pub(crate) fn say(&mut self, id: &str, title: String, red: bool, cx: &mut Context<Self>) {
        let n = moe_core::notice::Notification {
            title,
            body: None,
            color: if red { moe_core::notice::Color::Red } else { moe_core::notice::Color::Muted },
            progress: moe_core::notice::Progress::None,
            sticky: false,
            buttons: vec![],
        };
        self.toasts.set("Moe", id, n, self.now_ms.get());
        cx.notify();
    }

    fn refuse_read(&mut self, cx: &mut Context<Self>) -> bool {
        if self.scope.writes() {
            return false;
        }
        let why = self.i18n.t("web-read-only");
        self.say("web-read-only", why, false, cx);
        true
    }

    /// Sends the bytes of attachment `id`: one frame up to [`CHUNK_FROM_BYTES`], otherwise `UploadChunk`s and a closing `UploadFinish` that
    /// declares the size and SHA-256 (the daemon checks both). The answer that fills in the hash is the one to `UploadBlob`, `UploadFile` or
    /// `UploadFinish`; a failed piece removes the attachment.
    /// Returns how many pieces it went in (0: one frame).
    fn upload(&mut self, id: u64, name: &str, mime: &str, bytes: &[u8], image: bool) -> u32 {
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        if bytes.len() <= CHUNK_FROM_BYTES {
            let rid = self.client.send(if image { Command::UploadBlob { mime: mime.to_string(), data: b64(bytes) } } else { Command::UploadFile { name: name.to_string(), mime: mime.to_string(), data: b64(bytes) } });
            self.pending.insert(rid, Pending::Upload(id));
            return 0;
        }
        let sha256 = Img::new(mime, bytes.to_vec()).sha256().to_string();
        // The same file sent again after a reload restarts its own upload (piece 0 replaces), so the id needs no clock.
        let upload_id = format!("w{id}-{}", &sha256[..16]);
        let chunks = bytes.chunks(CHUNK_BYTES);
        let count = chunks.len() as u32;
        for (index, piece) in chunks.enumerate() {
            let rid = self.client.send(Command::UploadChunk { upload_id: upload_id.clone(), index: index as u32, data: b64(piece) });
            self.pending.insert(rid, Pending::Chunk(id));
        }
        let rid = self.client.send(Command::UploadFinish { upload_id, name: name.to_string(), mime: mime.to_string(), chunks: count, size: bytes.len() as u64, sha256, image });
        self.pending.insert(rid, Pending::Upload(id));
        count
    }

    /// A picture arrives in the composer (pasted, picked or dropped): it goes up at once, by `UploadBlob`.
    pub fn attach_image(&mut self, mime: &str, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if self.refuse_read(cx) {
            return;
        }
        if self.attachments.len() >= MAX_ATTACHMENTS {
            let why = self.i18n.t("web-too-many");
            self.say("web-attach", why, true, cx);
            return;
        }
        if bytes.len() > MAX_BLOB_BYTES || !matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp") {
            let why = self.i18n.t("web-bad-picture");
            self.say("web-attach", why, true, cx);
            return;
        }
        self.next_attachment += 1;
        let id = self.next_attachment;
        let parts = self.upload(id, "", mime, &bytes, true);
        self.attachments.push(Attached { id, img: Img::new(mime, bytes), sha256: None, failed: false, file_name: None, parts, parts_done: 0 });
        cx.notify();
    }

    /// Any other file arrives in the composer (card #728): it goes up at once, by `UploadFile`, under its name. The daemon keeps only the
    /// basename and judges size again; the page refuses early what cannot pass.
    pub fn attach_file(&mut self, name: &str, mime: &str, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if self.refuse_read(cx) {
            return;
        }
        let held: usize = self.attachments.iter().filter(|a| a.file_name.is_some()).map(|a| a.img.bytes.len()).sum();
        if self.attachments.len() >= MAX_ATTACHMENTS {
            let why = self.i18n.t("web-too-many");
            self.say("web-attach", why, true, cx);
            return;
        }
        if bytes.is_empty() || bytes.len() > MAX_BLOB_BYTES || held + bytes.len() > MAX_FILES_BYTES {
            let why = self.i18n.t("web-bad-file");
            self.say("web-attach", why, true, cx);
            return;
        }
        self.next_attachment += 1;
        let id = self.next_attachment;
        let parts = self.upload(id, name, mime, &bytes, false);
        self.attachments.push(Attached { id, img: Img::new(mime, bytes), sha256: None, failed: false, file_name: Some(name.to_string()), parts, parts_done: 0 });
        cx.notify();
    }

    /// ⌘V / Ctrl+V: the one place that reads the clipboard, inside the paste handler. A picture becomes an upload, text goes into the box.
    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        let gesture = Gesture::in_handler();
        self.clipboard_reads += 1;
        let read = platform(cx).read_clipboard_in(cx, &gesture);
        cx.spawn(async move |this, cx| {
            let Some(item) = read.await else { return };
            this.update(cx, |this, cx| this.pasted(&item, cx)).ok();
        })
        .detach();
    }

    pub(crate) fn pasted(&mut self, item: &gpui::ClipboardItem, cx: &mut Context<Self>) {
        let mut text = String::new();
        for e in item.entries() {
            match e {
                ClipboardEntry::Image(img) => self.attach_image(img.format.mime_type(), img.bytes.clone(), cx),
                ClipboardEntry::String(s) => text.push_str(s.text()),
                ClipboardEntry::ExternalPaths(_) => {}
            }
        }
        if !text.is_empty() {
            self.paste_text.push_str(&text);
            cx.notify();
        }
    }

    /// The attach button: the browser's own picker, for any file. Bytes come back, never a path.
    pub(crate) fn pick_images(&mut self, cx: &mut Context<Self>) {
        if self.refuse_read(cx) {
            return;
        }
        let gesture = Gesture::in_handler();
        let picked = platform(cx).pick_files(cx, &gesture, false);
        cx.spawn(async move |this, cx| {
            let files: Vec<PickedFile> = picked.await;
            this.update(cx, |this, cx| {
                for f in files {
                    if matches!(f.mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp") {
                        this.attach_image(&f.mime, f.bytes, cx);
                    } else {
                        this.attach_file(&f.name, &f.mime, f.bytes, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn remove_attachment(&mut self, n: usize, cx: &mut Context<Self>) {
        if n < self.attachments.len() {
            self.attachments.remove(n);
        }
        cx.notify();
    }

    /// The send button and Enter: a running turn is steered (words only, the daemon's `Steer`), anything else is a `Send` with the uploaded
    /// pictures named by hash. Waits for an upload that is still going rather than sending without it.
    pub(crate) fn submit(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.refuse_read(cx) {
            return;
        }
        let Some(key) = self.current.and_then(|id| self.roster_key(id)) else { return };
        let text = self.textarea.read(cx).value().to_string();
        if text.trim().is_empty() && self.attachments.is_empty() {
            return;
        }
        if self.attachments.iter().any(|a| a.sha256.is_none() && !a.failed) {
            let why = self.i18n.t("web-uploading");
            self.say("web-uploading", why, false, cx);
            return;
        }
        let images: Vec<ImageRef> = self.attachments.iter().filter(|a| a.file_name.is_none()).filter_map(|a| a.sha256.clone().map(|sha256| ImageRef { mime: a.img.mime.clone(), sha256 })).collect();
        let uploads: Vec<String> = self.attachments.iter().filter(|a| a.file_name.is_some()).filter_map(|a| a.sha256.clone()).collect();
        let running = {
            use moe_proto::SessionsRead as _;
            self.roster.get(self.current.unwrap_or(0)).is_some_and(moe_proto::SessionRead::running)
        };
        let cmd = if running && images.is_empty() && uploads.is_empty() {
            Command::Steer { session_id: key, message: text }
        } else {
            Command::Send { session_id: key, message: text, priority: None, images, files: vec![], uploads }
        };
        let id = self.client.send(cmd);
        self.pending.insert(id, Pending::Send);
        self.attachments.clear();
        self.textarea.update(cx, |t, cx| t.set_value("", window, cx));
        cx.notify();
    }

    /// A card dragged to `lane`: shown at once, sent as `MoveCard`, taken back if the daemon refuses.
    pub(crate) fn move_card(&mut self, id: i64, lane: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if !self.scope.writes() {
            return Err(self.i18n.t("web-read-only"));
        }
        let lane = Lane::from_code(lane).ok_or_else(|| format!("unknown lane {lane}"))?;
        let Some(before) = self.board.show_lane(id, lane) else { return Ok(()) };
        let rid = self.client.send(Command::MoveCard { card: id, lane, note: None, depends_on: None, project: None });
        self.pending.insert(rid, Pending::Move { card: id, guessed: lane, before });
        cx.notify();
        Ok(())
    }

    /// Download of a picture by its hash: `GetBlob`, then the page's own save (`Platform::save_bytes`).
    pub fn download_blob(&mut self, sha256: &str, name: &str, cx: &mut Context<Self>) {
        if !self.scope.writes() {
            let why = self.i18n.t("web-read-only");
            self.say("web-read-only", why, false, cx);
            return;
        }
        let id = self.client.send(Command::GetBlob { sha256: sha256.to_string(), session_id: None, path: None });
        self.pending.insert(id, Pending::Download { name: name.to_string() });
    }

    /// Open and Download of a presented file (card #727, ADR 0102): `GetBlob` with the session and the path the item holds, then the page's own save.
    /// A browser has no host app to open a file with, so both save it. The host re-checks every path; a refusal shows as a toast. At most
    /// `moe_core::present::MAX_FILES` go out per press.
    pub(crate) fn fetch_presented(&mut self, sid: u64, paths: Vec<String>, cx: &mut Context<Self>) {
        if !self.scope.writes() {
            let why = self.i18n.t("web-read-only");
            self.say("web-read-only", why, false, cx);
            return;
        }
        let Some(key) = self.roster_key(sid) else { return };
        for path in paths.into_iter().take(moe_core::present::MAX_FILES) {
            let name = std::path::Path::new(&path).file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
            let id = self.client.send(Command::GetBlob { sha256: String::new(), session_id: Some(key.clone()), path: Some(path) });
            self.pending.insert(id, Pending::Download { name });
        }
    }

    /// An answer to a command this module sent. True when it was one of ours.
    pub(crate) fn answered(&mut self, id: RequestId, result: Result<Reply, ProtoError>, cx: &mut Context<Self>) -> bool {
        let Some(what) = self.pending.remove(&id) else { return false };
        match (what, result) {
            (Pending::Upload(n), Ok(Reply::BlobStored(b))) => {
                if let Some(a) = self.attachments.iter_mut().find(|a| a.id == n) {
                    a.sha256 = Some(b.sha256);
                }
            }
            // A piece the daemon took: the chip moves on (card #749).
            (Pending::Chunk(n), Ok(_)) => {
                if let Some(a) = self.attachments.iter_mut().find(|a| a.id == n) {
                    a.parts_done = (a.parts_done + 1).min(a.parts);
                }
            }
            (Pending::Upload(n) | Pending::Chunk(n), Err(e)) => {
                // One failed piece fails the rest and the finish: say it once, when the attachment is still there.
                if self.attachments.iter().any(|a| a.id == n) {
                    self.attachments.retain(|a| a.id != n);
                    self.say("web-attach", e.message, true, cx);
                }
            }
            (Pending::Move { card, guessed, before }, Err(e)) => {
                self.board.undo_lane(card, guessed, before);
                self.say("web-move", e.message, true, cx);
            }
            (Pending::Send, Err(e)) => {
                let msg = if e.code == ErrorCode::Forbidden { self.i18n.t("web-read-only") } else { e.message };
                self.say("web-send", msg, true, cx);
            }
            (Pending::Download { name }, Ok(Reply::Blob(b))) => {
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b.data.as_bytes()) {
                    let task = platform(cx).save_bytes(cx, &name, &b.mime, bytes);
                    cx.spawn(async move |_, _| {
                        task.await;
                    })
                    .detach();
                }
            }
            (Pending::Download { .. }, Err(e)) => self.say("web-download", e.message, true, cx),
            _ => {}
        }
        cx.notify();
        true
    }
}
