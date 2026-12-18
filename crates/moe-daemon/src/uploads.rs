//! Chunked uploads (card #730, ADR 0104): a file bigger than one frame (ADR 0064 item 6) goes up in pieces, `UploadChunk` 0, 1, 2, ... and
//! then `UploadFinish`. Everything is judged here, on the host, never by the page:
//!
//! * the pieces wait in memory only; nothing touches the disk until the whole has passed its size and SHA-256 (the stored file is then made
//!   by the same `upload_file`/`upload_image` as a one-frame upload, so the 8 MiB limit and the stash are the same);
//! * order is strict: piece `n` is accepted only as the next one, otherwise the upload is dropped and the client starts again (piece 0 of an
//!   open id restarts it);
//! * a device holds at most [`MAX_OPEN`] uploads open, and one upload at most [`FILE_MAX_BYTES`] bytes;
//! * an upload with no piece for [`ORPHAN_AFTER`] is dropped from memory.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_host::write::FILE_MAX_BYTES;
use moe_proto::{Command, ErrorCode, ProtoError};
use sha2::{Digest as _, Sha256};

/// Uploads one device may have open at once.
pub const MAX_OPEN: usize = 4;
/// How long an upload may sit without a new piece before its bytes are dropped.
pub const ORPHAN_AFTER: Duration = Duration::from_secs(60);
/// The longest `upload_id` accepted: it is a label chosen by the client.
const ID_MAX: usize = 64;

struct Open {
    next: u32,
    bytes: Vec<u8>,
    last: Instant,
}

/// The open uploads of every device, shared by the connections (a device may reconnect and go on).
#[derive(Default)]
pub struct Uploads {
    open: Mutex<HashMap<(String, String), Open>>,
}

fn bad(m: impl Into<String>) -> ProtoError {
    ProtoError::new(ErrorCode::BadRequest, m)
}

impl Uploads {
    /// Drops what no piece touched for [`ORPHAN_AFTER`] before `now`; returns how many.
    pub fn sweep(&self, now: Instant) -> usize {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let before = open.len();
        open.retain(|_, u| now.saturating_duration_since(u.last) < ORPHAN_AFTER);
        let dropped = before - open.len();
        if dropped > 0 {
            tracing::info!(dropped, "chunked uploads without a new piece were dropped from memory");
        }
        dropped
    }

    /// How many uploads `device` has open.
    pub fn open_for(&self, device: &str) -> usize {
        self.open.lock().unwrap_or_else(PoisonError::into_inner).keys().filter(|(d, _)| d == device).count()
    }

    /// One piece. Piece 0 opens the upload (under the device's limit); any other must be exactly the next one. A refusal drops the upload.
    pub fn chunk(&self, device: &str, id: &str, index: u32, data: &str, now: Instant) -> Result<(), ProtoError> {
        self.sweep(now);
        if id.is_empty() || id.len() > ID_MAX || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) {
            return Err(bad("upload_id must be 1 to 64 letters, digits, '-', '_' or '.'"));
        }
        let key = (device.to_string(), id.to_string());
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let fail = |open: &mut HashMap<(String, String), Open>, m: String| {
            open.remove(&key);
            Err(bad(m))
        };
        if index == 0 {
            // Piece 0 of an id already open starts it over (a client that lost its place); it does not count twice against the limit.
            open.remove(&key);
            if open.keys().filter(|(d, _)| d == device).count() >= MAX_OPEN {
                return Err(ProtoError::new(ErrorCode::Busy, format!("at most {MAX_OPEN} uploads may be open at once")));
            }
        } else if open.get(&key).is_none_or(|u| u.next != index) {
            let want = open.get(&key).map(|u| u.next);
            return fail(&mut open, format!("piece {index} is out of order (expected {want:?}); the upload is dropped"));
        }
        // A piece's text is bounded by the frame cap; the running total is what the host holds.
        let piece = match base64::engine::general_purpose::STANDARD.decode(data.trim()) {
            Ok(p) if !p.is_empty() => p,
            _ => return fail(&mut open, "a piece must be non-empty base64; the upload is dropped".into()),
        };
        let u = open.entry(key.clone()).or_insert(Open { next: 0, bytes: Vec::new(), last: now });
        if u.bytes.len() + piece.len() > FILE_MAX_BYTES {
            return fail(&mut open, format!("upload is larger than {FILE_MAX_BYTES} bytes; the upload is dropped"));
        }
        u.bytes.extend_from_slice(&piece);
        u.next += 1;
        u.last = now;
        Ok(())
    }

    /// Ends the upload: pieces, size and SHA-256 must match what the client declared. Gives the `UploadFile` (or `UploadBlob`) the Host runs.
    /// The upload is gone whatever the outcome.
    pub fn finish(&self, device: &str, cmd: &Command, now: Instant) -> Result<Command, ProtoError> {
        let Command::UploadFinish { upload_id, name, mime, chunks, size, sha256, image } = cmd else { return Err(bad("not an upload_finish")) };
        self.sweep(now);
        let u = self.open.lock().unwrap_or_else(PoisonError::into_inner).remove(&(device.to_string(), upload_id.clone()));
        let u = u.ok_or_else(|| ProtoError::new(ErrorCode::NotFound, "no such open upload (it may have timed out)"))?;
        if u.next != *chunks {
            return Err(bad(format!("{} pieces arrived, {chunks} were declared", u.next)));
        }
        if u.bytes.len() as u64 != *size {
            return Err(bad(format!("{} bytes arrived, {size} were declared", u.bytes.len())));
        }
        let got = Sha256::digest(&u.bytes).iter().fold(String::new(), |s, b| s + &format!("{b:02x}"));
        if got != sha256.to_ascii_lowercase() {
            return Err(bad("the SHA-256 of the pieces is not the declared one"));
        }
        let data = base64::engine::general_purpose::STANDARD.encode(&u.bytes);
        Ok(if *image { Command::UploadBlob { mime: mime.clone(), data } } else { Command::UploadFile { name: name.clone(), mime: mime.clone(), data } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(b: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(b)
    }
    fn sha(b: &[u8]) -> String {
        Sha256::digest(b).iter().fold(String::new(), |s, x| s + &format!("{x:02x}"))
    }
    fn fin(id: &str, chunks: u32, whole: &[u8]) -> Command {
        Command::UploadFinish { upload_id: id.into(), name: "a.bin".into(), mime: "application/zip".into(), chunks, size: whole.len() as u64, sha256: sha(whole), image: false }
    }

    #[test]
    fn pieces_in_order_become_one_upload_file() {
        let (u, t) = (Uploads::default(), Instant::now());
        u.chunk("d", "x", 0, &b64(b"hel"), t).unwrap();
        u.chunk("d", "x", 1, &b64(b"lo"), t).unwrap();
        let Command::UploadFile { data, name, .. } = u.finish("d", &fin("x", 2, b"hello"), t).unwrap() else { panic!("file") };
        assert_eq!((data, name), (b64(b"hello"), "a.bin".into()));
        assert_eq!(u.open_for("d"), 0, "finished uploads are gone");
        u.chunk("d", "y", 0, &b64(b"hello"), t).unwrap();
        let Command::UploadFinish { upload_id, name, chunks, size, sha256, .. } = fin("y", 1, b"hello") else { unreachable!() };
        let pic = Command::UploadFinish { upload_id, name, mime: "image/png".into(), chunks, size, sha256, image: true };
        assert!(matches!(u.finish("d", &pic, t), Ok(Command::UploadBlob { .. })), "a picture goes the UploadBlob way");
    }

    #[test]
    fn a_piece_out_of_order_or_missing_drops_the_upload() {
        let (u, t) = (Uploads::default(), Instant::now());
        u.chunk("d", "x", 0, &b64(b"a"), t).unwrap();
        assert_eq!(u.chunk("d", "x", 2, &b64(b"c"), t).unwrap_err().code, ErrorCode::BadRequest, "a gap");
        assert_eq!(u.open_for("d"), 0);
        u.chunk("d", "x", 0, &b64(b"a"), t).unwrap();
        assert!(u.chunk("d", "x", 1, &b64(b"b"), t).is_ok() && u.chunk("d", "x", 1, &b64(b"b"), t).is_err(), "a repeated piece");
        assert_eq!(u.open_for("d"), 0, "the repeat dropped it");
        assert_eq!(u.chunk("d", "nope", 1, &b64(b"a"), t).unwrap_err().code, ErrorCode::BadRequest, "no piece 0 first");
        // Finishing with a piece missing: declared 3, got 2.
        u.chunk("d", "m", 0, &b64(b"a"), t).unwrap();
        u.chunk("d", "m", 1, &b64(b"b"), t).unwrap();
        assert!(u.finish("d", &fin("m", 3, b"abc"), t).unwrap_err().message.contains("pieces"));
        assert_eq!(u.open_for("d"), 0);
        assert_eq!(u.finish("d", &fin("m", 2, b"ab"), t).unwrap_err().code, ErrorCode::NotFound);
    }

    #[test]
    fn a_wrong_sha256_or_size_is_refused_and_nothing_is_kept() {
        let (u, t) = (Uploads::default(), Instant::now());
        u.chunk("d", "x", 0, &b64(b"hello"), t).unwrap();
        let mut c = fin("x", 1, b"hello");
        if let Command::UploadFinish { sha256, .. } = &mut c {
            *sha256 = sha(b"other");
        }
        assert!(u.finish("d", &c, t).unwrap_err().message.contains("SHA-256"));
        assert_eq!(u.open_for("d"), 0);
        u.chunk("d", "x", 0, &b64(b"hello"), t).unwrap();
        let mut c = fin("x", 1, b"hello");
        if let Command::UploadFinish { size, .. } = &mut c {
            *size = 4;
        }
        assert!(u.finish("d", &c, t).unwrap_err().message.contains("bytes"));
    }

    #[test]
    fn a_total_above_the_limit_is_refused_and_dropped() {
        let (u, t) = (Uploads::default(), Instant::now());
        let big = vec![7u8; 1024 * 1024];
        for i in 0..8 {
            u.chunk("d", "x", i, &b64(&big), t).unwrap();
        }
        assert_eq!(FILE_MAX_BYTES, 8 * 1024 * 1024);
        assert!(u.chunk("d", "x", 8, &b64(b"x"), t).unwrap_err().message.contains("larger"), "one byte over");
        assert_eq!(u.open_for("d"), 0, "and the pieces are gone");
    }

    #[test]
    fn open_uploads_are_limited_per_device() {
        let (u, t) = (Uploads::default(), Instant::now());
        for i in 0..MAX_OPEN {
            u.chunk("d", &format!("u{i}"), 0, &b64(b"a"), t).unwrap();
        }
        assert_eq!(u.chunk("d", "more", 0, &b64(b"a"), t).unwrap_err().code, ErrorCode::Busy);
        u.chunk("other", "more", 0, &b64(b"a"), t).unwrap();
        assert!(u.chunk("d", "bad id!", 0, &b64(b"a"), t).is_err());
    }

    #[test]
    fn an_orphan_is_dropped_after_the_timeout() {
        let (u, t) = (Uploads::default(), Instant::now());
        u.chunk("d", "x", 0, &b64(b"a"), t).unwrap();
        assert_eq!(u.sweep(t + Duration::from_secs(59)), 0);
        u.chunk("d", "y", 0, &b64(b"a"), t + Duration::from_secs(30)).unwrap();
        assert_eq!(u.sweep(t + ORPHAN_AFTER), 1, "only the stale one");
        assert_eq!(u.open_for("d"), 1);
        assert_eq!(u.finish("d", &fin("x", 1, b"a"), t + ORPHAN_AFTER).unwrap_err().code, ErrorCode::NotFound);
    }
}
