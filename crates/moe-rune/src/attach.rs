//! What is attached to a message, from the disk or the clipboard to the Host. The bytes stay in this window until the message arrived: a Host
//! gives what was uploaded to one message only, so one that failed uploads everything again. Paths are read on a thread of their own, by the
//! rules of [`moe_core::attach`]. A browser has no paths: there a file is a handle, and it always goes as its bytes.

use std::path::PathBuf;

use moe_core::Img;
use moe_core::attach::{
    Attached, MESSAGE_FILES_MAX, MESSAGE_FILES_MAX_BYTES, MESSAGE_IMAGES_MAX, Refusal, bring,
    carried, fits,
};
use moe_proto::{Command, ImageRef};
use rune::machine::Effects;
use rune::{ClipboardContent, FileDialogOptions, FileHandle, Tx};

use crate::app::State;
use crate::model::{Effect, Event, Model, Read};
use crate::talk::Picture;
use crate::writes::ATTACH;

/// One frame of a connection holds 1 MiB (ADR 0104). What does not fit there, in base64 and with its command, goes in pieces.
const WHOLE: usize = 700 * 1024;
const PIECE: usize = 512 * 1024;

/// Something attached, held here for the Host.
#[derive(Debug)]
pub struct Held {
    /// The name of a file. A picture has none.
    pub name: Option<String>,
    pub bytes: Img,
}

/// One thing attached to a draft.
#[derive(Clone, Debug)]
pub(crate) enum Piece {
    Image(String),
    File(String),
    Upload(String),
    Reading(u64),
}

/// What is to be attached.
pub(crate) enum Source {
    Path(PathBuf),
    /// A file of a browser: a name and bytes to be asked for.
    Handle(FileHandle),
    /// A picture that was copied.
    Image(Img),
}

/// What came of reading it, for the draft that waits for it.
pub(crate) struct Brought {
    of: (usize, String),
    id: u64,
    name: String,
    got: Result<Attached, Refusal>,
}

impl Model {
    /// The open draft waits for this from the disk.
    pub(crate) fn wait_for(&mut self, name: String) -> Option<u64> {
        self.boxes.read += 1;
        let id = self.boxes.read;
        self.draft_mut()?.reading.push((id, name));
        Some(id)
    }

    /// Puts what was read in the draft that waits for it. One that was taken out meanwhile stays out.
    pub(crate) fn attach(
        &mut self,
        of: &(usize, String),
        id: u64,
        got: Result<Attached, Refusal>,
    ) -> Result<(), Refusal> {
        let Some(draft) = self.boxes.drafts.get_mut(of) else {
            return Ok(());
        };
        let Some(at) = draft.reading.iter().position(|(n, _)| *n == id) else {
            return Ok(());
        };
        draft.reading.remove(at);
        let held = &mut self.boxes.held;
        match got? {
            Attached::Image(bytes) => {
                let sha256 = bytes.sha256().to_string();
                if draft.images.iter().any(|i| i.sha256 == sha256) {
                    return Ok(());
                }
                if draft.images.len() >= MESSAGE_IMAGES_MAX {
                    return Err(Refusal::Full);
                }
                let mime = bytes.mime.clone();
                held.insert(sha256.clone(), Held { name: None, bytes });
                draft.images.push(ImageRef { mime, sha256 });
            }
            Attached::Path(file) => {
                if !draft.files.iter().any(|f| f.path == file.path) {
                    draft.files.push(file);
                }
            }
            Attached::File { name, bytes } => {
                let sha256 = bytes.sha256().to_string();
                if draft.uploads.contains(&sha256) {
                    return Ok(());
                }
                let there = draft.uploads.iter().filter_map(|h| held.get(h));
                let size: usize = there.map(|h| h.bytes.bytes.len()).sum();
                if draft.uploads.len() >= MESSAGE_FILES_MAX
                    || size + bytes.bytes.len() > MESSAGE_FILES_MAX_BYTES
                {
                    return Err(Refusal::Full);
                }
                let name = Some(name);
                held.insert(sha256.clone(), Held { name, bytes });
                draft.uploads.push(sha256);
            }
        }
        Ok(())
    }

    /// Takes this out of the open draft.
    pub(crate) fn detach(&mut self, piece: &Piece) {
        let Some(draft) = self.draft_mut() else {
            return;
        };
        match piece {
            Piece::Image(sha256) => draft.images.retain(|i| i.sha256 != *sha256),
            Piece::File(path) => draft.files.retain(|f| f.path != *path),
            Piece::Upload(sha256) => draft.uploads.retain(|h| h != sha256),
            Piece::Reading(id) => draft.reading.retain(|(n, _)| n != id),
        }
        self.let_go();
    }

    /// Forgets the bytes no draft and no message on its way has.
    pub(crate) fn let_go(&mut self) {
        let drafts = &self.boxes.drafts;
        let pending = &self.pending;
        self.boxes.held.retain(|sha256, _| {
            let is = |i: &ImageRef| i.sha256 == *sha256;
            let written = drafts
                .values()
                .any(|d| d.images.iter().any(is) || d.uploads.contains(sha256));
            written
                || pending.iter().any(|p| match &p.command {
                    Command::Send {
                        images, uploads, ..
                    } => images.iter().any(is) || uploads.contains(sha256),
                    _ => false,
                })
        });
    }

    /// The pictures of the open draft, to be shown: the ones held here, and the ones that only the Host has (a message taken back), which are
    /// held from then on.
    pub(crate) fn look_at_attached(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        let images = self.draft().map(|d| d.images.clone()).unwrap_or_default();
        for ImageRef { sha256, .. } in images {
            let picture = Picture::Content(sha256.clone());
            let load = self.pictures.get(&picture);
            let shown = load.and_then(|l| l.shown());
            let held = self.boxes.held.get(&sha256).map(|h| h.bytes.clone());
            match (held, shown) {
                (None, Some(img)) if img.sha256() == sha256 => {
                    let bytes = img.clone();
                    self.boxes.held.insert(sha256, Held { name: None, bytes });
                }
                (Some(img), _) if load.is_none_or(|l| l.is_idle()) => {
                    let ready = crate::load::Load::Ready(img.clone());
                    self.pictures.insert(picture.clone(), ready);
                    effects.push(Effect::Decode(picture, img));
                    effects.push(Effect::Redraw);
                }
                (None, None) if load.is_none_or(|l| l.is_idle()) && !self.cut_off() => {
                    effects.extend(self.ask(now, Read::Picture(picture)));
                }
                _ => {}
            }
        }
        effects
    }

    /// What has to be at the Host before this message, in the order it goes.
    pub(crate) fn uploads(&self, command: &Command, write: u64) -> Vec<Command> {
        let Command::Send {
            images, uploads, ..
        } = command
        else {
            return Vec::new();
        };
        let all = images.iter().map(|i| &i.sha256).chain(uploads);
        let held = all.filter_map(|sha256| self.boxes.held.get(sha256));
        held.flat_map(|h| upload(h, write)).collect()
    }
}

// shortcut: the base64 of at most 16 MiB is made on the interface's thread, when the message is sent; move it to the thread of the connection if a
// frame is ever seen to wait for it.
fn upload(held: &Held, write: u64) -> Vec<Command> {
    let Held { name, bytes } = held;
    let mime = bytes.mime.clone();
    if bytes.bytes.len() <= WHOLE {
        let data = bytes.to_b64();
        return vec![match name.clone() {
            Some(name) => Command::UploadFile { name, mime, data },
            None => Command::UploadBlob { mime, data },
        }];
    }
    let sha256 = bytes.sha256().to_string();
    let upload_id = format!("r{write}-{}", &sha256[..16]);
    let pieces = bytes.bytes.chunks(PIECE).zip(0..);
    let mut all: Vec<Command> = pieces
        .map(|(piece, index)| Command::UploadChunk {
            upload_id: upload_id.clone(),
            index,
            data: Img::new("", piece.to_vec()).to_b64(),
        })
        .collect();
    all.push(Command::UploadFinish {
        upload_id,
        name: name.clone().unwrap_or_default(),
        mime,
        chunks: all.len() as u32,
        size: bytes.bytes.len() as u64,
        sha256,
        image: name.is_none(),
    });
    all
}

/// Attaches these to the open conversation: each is there at once, as something being read.
pub(crate) fn attach(s: &mut State, now: f64, all: Vec<Source>) {
    let Some(session) = s.model.open.clone() else {
        return;
    };
    let of = (s.model.connection, session);
    let mut waited = Vec::new();
    for source in all {
        let name = match &source {
            Source::Path(path) => path.file_name().unwrap_or(path.as_os_str()),
            Source::Handle(file) => file.name().as_ref(),
            Source::Image(_) => "".as_ref(),
        };
        let name = match name.to_string_lossy() {
            name if name.is_empty() => s.i18n.ta("rune-picture", &[("n", 1.into())]),
            name => name.into_owned(),
        };
        if let Some(id) = s.model.wait_for(name.clone()) {
            waited.push((id, name, source));
        }
    }
    let (here, to, waker) = (s.model.local, s.brought.0.clone(), s.waker.clone());
    let ids: Vec<u64> = waited.iter().map(|w| w.0).collect();
    let whose = of.clone();
    let reading = crate::away::later("moe-rune-attach", async move {
        for (id, name, source) in waited {
            let got = match source {
                Source::Path(path) => bring(&path, here),
                Source::Handle(file) => taken(&file).await,
                Source::Image(img) => fits(img.bytes.len() as u64)
                    .or_else(|no| if here { Ok(()) } else { Err(no) })
                    .map(|()| Attached::Image(img)),
            };
            // Its hash is made here, not when it is drawn.
            if let Ok(Attached::Image(img) | Attached::File { bytes: img, .. }) = &got {
                img.sha256();
            }
            let of = whose.clone();
            if to.send(Brought { of, id, name, got }).is_err() {
                return;
            }
            if let Some(waker) = &waker {
                waker();
            }
        }
    });
    if let Err(error) = reading {
        tracing::warn!(%error, "no thread to read the attachments on");
        for id in ids {
            // Only takes it out of the draft.
            let _ = s.model.attach(&of, id, Err(Refusal::Unreadable));
        }
        s.send(now, Event::Failed(ATTACH, error.to_string()));
    }
}

async fn taken(file: &FileHandle) -> Result<Attached, Refusal> {
    file.size().map_or(Ok(()), fits)?;
    #[cfg(target_family = "wasm")]
    let read = file.read().await;
    #[cfg(not(target_family = "wasm"))]
    let read = file.read_bytes();
    let bytes = read.map_err(|error| {
        tracing::warn!(%error, "a picked file could not be read");
        Refusal::Unreadable
    })?;
    carried(file.name(), bytes)
}

/// Before each frame: what was read goes to its draft, or the person is told why not. True when the screen changed.
pub(crate) fn arrived(s: &mut State, now: f64) -> bool {
    let mut some = false;
    while let Ok(Brought { of, id, name, got }) = s.brought.1.try_recv() {
        some = true;
        if let Err(why) = s.model.attach(&of, id, got) {
            tracing::info!(?why, "something was not attached");
            let why = s.i18n.t(match why {
                Refusal::Unreadable => "why-attach-unreadable",
                Refusal::Empty => "why-attach-empty",
                Refusal::TooLarge => "why-attach-large",
                Refusal::Folder => "why-attach-folder",
                Refusal::Full => "why-attach-full",
            });
            s.send(now, Event::Failed(ATTACH, format!("{name}: {why}")));
        }
    }
    some
}

/// Asks the system for files and folders, or the browser for files.
pub(crate) fn pick(s: &mut State, tx: &mut Tx) {
    if !crate::acts::may_pick(s, tx.clock(), ATTACH) {
        return;
    }
    let options = FileDialogOptions {
        title: s.i18n.t("attach"),
        allow_directories: true,
        ..FileDialogOptions::default()
    };
    let asked = s.model.open.clone();
    // Another conversation may be open by the time of the answer, and they are not for that one.
    if s.handles {
        // It has to be asked inside the person's press, or a phone opens nothing.
        tx.pick_files(options, move |s: &mut State, answer, tx| {
            let files = crate::project::answered(s, tx.clock(), ATTACH, answer);
            if s.model.open == asked {
                let all = files.unwrap_or_default().into_iter().map(Source::Handle);
                attach(s, tx.clock(), all.collect());
            }
        });
        return;
    }
    tx.open_files(options, move |s: &mut State, answer, tx| {
        let paths = crate::project::answered(s, tx.clock(), ATTACH, answer);
        if s.model.open == asked {
            let all = paths.unwrap_or_default().into_iter().map(Source::Path);
            attach(s, tx.clock(), all.collect());
        }
    });
}

/// Files or a picture that were copied are attached. False: it is text, which goes in the box.
pub(crate) fn paste(s: &mut State, copied: &ClipboardContent, tx: &mut Tx) -> bool {
    // Files come with their paths as text too, and the files win.
    let mut all: Vec<Source> = copied.files().iter().cloned().map(Source::Path).collect();
    if all.is_empty() {
        let image = copied
            .image()
            .map(|i| Img::new("image/png", i.png().to_vec()));
        all.extend(image.map(Source::Image));
    }
    let some = !all.is_empty();
    if some {
        attach(s, tx.clock(), all);
    }
    some
}
