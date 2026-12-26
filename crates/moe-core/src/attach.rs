//! What a path attached to a message becomes, for every interface: a picture goes as a picture, and any other file or folder as its path, which
//! the agent opens by itself (ADR 0098). For a Host on another computer the path means nothing, so the file goes as its bytes (ADR 0103).

use std::io;
use std::path::Path;

use crate::{FileRef, Img};

/// The most bytes of one picture or file that is uploaded, and what one message may carry in all.
pub const FILE_MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MESSAGE_FILES_MAX_BYTES: usize = 2 * FILE_MAX_BYTES;
/// Most uploaded files one message may name.
pub const MESSAGE_FILES_MAX: usize = 8;
/// Most pictures: what a Host keeps until the message that names them.
pub const MESSAGE_IMAGES_MAX: usize = 32;

/// A picture is read with `read`; of anything else only the path is taken.
pub fn look(path: &Path, read: impl FnOnce(&Path) -> io::Result<Vec<u8>>) -> io::Result<Attached> {
    match Img::mime_for(path).filter(|_| !path.is_dir()) {
        Some(mime) => read(path).map(|bytes| Attached::Image(Img::new(mime, bytes))),
        None => Ok(Attached::Path(FileRef::describe(path))),
    }
}

#[derive(Clone, Debug)]
pub enum Attached {
    Image(Img),
    Path(FileRef),
    /// A file for another computer, by its name there.
    File { name: String, bytes: Img },
}

/// Why something was not attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreadable,
    Empty,
    TooLarge,
    /// A folder does not go to another computer.
    Folder,
    /// The message has all it can carry.
    Full,
}

/// Whether this many bytes can be uploaded. Where the size is known, ask before they are read.
pub fn fits(size: u64) -> Result<(), Refusal> {
    if size > FILE_MAX_BYTES as u64 { Err(Refusal::TooLarge) } else { Ok(()) }
}

/// What bytes that go to the Host become: a picture or a file, by the name.
pub fn carried(name: &str, bytes: Vec<u8>) -> Result<Attached, Refusal> {
    fits(bytes.len() as u64)?;
    if bytes.is_empty() {
        return Err(Refusal::Empty);
    }
    Ok(match Img::mime_for(Path::new(name)) {
        Some(mime) => Attached::Image(Img::new(mime, bytes)),
        None => Attached::File { name: name.to_string(), bytes: Img::new("application/octet-stream", bytes) },
    })
}

/// Reads what is at `path` for a message. `here`: the Host is on this computer. It may take long: never call it on an interface's thread.
pub fn bring(path: &Path, here: bool) -> Result<Attached, Refusal> {
    let unreadable = |error: io::Error| {
        tracing::warn!(%error, "an attachment could not be read");
        Refusal::Unreadable
    };
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    let large = size > FILE_MAX_BYTES as u64;
    if here {
        // A picture too large to be uploaded is still a file the agent can open.
        return if large { Ok(Attached::Path(FileRef::describe(path))) } else { look(path, |p| std::fs::read(p)).map_err(unreadable) };
    }
    if path.is_dir() {
        return Err(Refusal::Folder);
    }
    fits(size)?;
    let bytes = std::fs::read(path).map_err(unreadable)?;
    carried(&path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_with_a_name_become_a_picture_or_a_file_within_the_limit() {
        assert!(matches!(carried("a.JPG", vec![1]), Ok(Attached::Image(i)) if i.mime == "image/jpeg"));
        assert!(matches!(carried("IMG_1.HEIC", vec![1]), Ok(Attached::File { name, .. }) if name == "IMG_1.HEIC"));
        assert_eq!(carried("a.txt", vec![]).unwrap_err(), Refusal::Empty);
        assert_eq!(carried("a.png", vec![0; FILE_MAX_BYTES + 1]).unwrap_err(), Refusal::TooLarge);
        assert_eq!(fits(FILE_MAX_BYTES as u64 + 1), Err(Refusal::TooLarge));
    }

    #[test]
    fn a_path_goes_as_it_is_here_and_as_its_bytes_to_another_computer() {
        let dir = std::env::temp_dir().join(format!("moe-attach-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("pasta")).unwrap();
        for (name, bytes) in [("foto.PNG", vec![1u8; 3]), ("nota.txt", vec![2; 4]), ("vazio.txt", vec![]), ("grande.png", vec![0; FILE_MAX_BYTES + 1])] {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let get = |name: &str, here| bring(&dir.join(name), here);
        let is_path = |a| matches!(a, Ok(Attached::Path(f)) if !f.unreachable);
        for here in [true, false] {
            assert!(matches!(get("foto.PNG", here), Ok(Attached::Image(i)) if i.mime == "image/png" && i.bytes.len() == 3));
        }
        for name in ["nota.txt", "vazio.txt", "grande.png", "pasta"] {
            assert!(is_path(get(name, true)), "{name}");
        }
        assert!(matches!(get("nota.txt", false), Ok(Attached::File { name, bytes }) if name == "nota.txt" && *bytes.bytes == [2; 4]));
        assert_eq!(get("vazio.txt", false).unwrap_err(), Refusal::Empty);
        assert_eq!(get("grande.png", false).unwrap_err(), Refusal::TooLarge);
        assert_eq!(get("pasta", false).unwrap_err(), Refusal::Folder);
        assert_eq!(get("sumiu.png", true).unwrap_err(), Refusal::Unreadable);
        assert!(matches!(get("sumiu.txt", true), Ok(Attached::Path(f)) if f.unreachable), "as the current interface: the chip warns");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
