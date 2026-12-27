//! What a person's engine lets a page do (ADR 0203). The engine program asks here; nothing of it links CEF, so it is tested
//! without it. An agents' engine never asks: its own rule is the stricter one of ADR 0190.

use std::fs::OpenOptions;
use std::io;
use std::path::{Path, PathBuf};

/// Of a downloaded file's name, in bytes: the system takes 255, and a number may be added.
const NAME: usize = 200;

fn scheme(address: &str) -> String {
    let scheme = address.split_once(':').map_or("", |(scheme, _)| scheme);
    scheme.to_ascii_lowercase()
}

/// Where the page itself may go.
pub fn goes_to(address: &str) -> bool {
    opens(address) || address == "about:blank"
}

/// What a new window of the page may open in its place. Not an empty one: it would take the page away for nothing.
pub fn opens(address: &str) -> bool {
    matches!(scheme(address).as_str(), "http" | "https")
}

/// What a page may load into itself.
pub fn loads(address: &str) -> bool {
    matches!(
        scheme(address).as_str(),
        "http" | "https" | "ws" | "wss" | "about" | "data" | "blob"
    )
}

/// Only a name: no folder, nothing hidden, nothing that changes how it reads on screen, and not too long.
pub fn safe_name(suggested: &str) -> String {
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let turns = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !turns(*c))
        .map(|c| if c == ':' { '-' } else { c })
        .collect();
    let mut name = clean.trim_start_matches(['.', ' ']).trim_end().to_string();
    if name.len() > NAME {
        // The extension says what the file is: it stays.
        let ext = name.rfind('.').filter(|at| name.len() - at <= 16);
        let ext = ext.map_or_else(String::new, |at| name[at..].to_string());
        let mut end = NAME - ext.len();
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        name.push_str(&ext);
    }
    if name.is_empty() {
        "download".into()
    } else {
        name
    }
}

/// Takes a name in `folder` that nothing has, by making an empty file there: two downloads never get the same one, and
/// nothing that was there is written over.
pub fn reserve(folder: &Path, suggested: &str) -> io::Result<PathBuf> {
    let name = safe_name(suggested);
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name.as_str(), ""),
    };
    for n in 0..10_000 {
        let path = folder.join(if n == 0 {
            name.clone()
        } else {
            format!("{stem} ({n}){ext}")
        });
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_goes_only_to_the_web() {
        for ok in ["http://example.com", "HTTPS://example.com/a", "about:blank"] {
            assert!(goes_to(ok), "{ok}");
        }
        for no in [
            "file:///etc/hosts",
            "chrome://settings",
            "data:text/html,a",
            "blob:https://example.com/1",
            "javascript:alert(1)",
            "example",
        ] {
            assert!(!goes_to(no), "{no}");
        }
        assert!(opens("https://example.com") && !opens("about:blank") && !opens(""));
        assert!(loads("data:image/png,a") && loads("wss://example.com"));
        assert!(!loads("file:///etc/hosts") && !loads("chrome://gpu"));
    }

    #[test]
    fn a_downloaded_name_stays_in_the_folder_and_writes_over_nothing() {
        for (asked, name) in [
            ("../../.zshrc", "zshrc"),
            ("/etc/passwd", "passwd"),
            ("..\\..\\a.txt", "a.txt"),
            ("..", "download"),
            ("", "download"),
            (" .oculto", "oculto"),
            ("a\nb\u{202e}txt.exe", "abtxt.exe"),
            ("a:b", "a-b"),
        ] {
            assert_eq!(safe_name(asked), name, "{asked:?}");
        }
        let long = safe_name(&format!("{}.pdf", "é".repeat(300)));
        assert!(long.len() <= NAME && long.ends_with(".pdf"), "{long}");

        let dir = moe_tmp::TempPath::dir("moe-engine-downloads");
        std::fs::write(dir.path().join("a.txt"), "mine").unwrap();
        let one = reserve(dir.path(), "a.txt").unwrap();
        let two = reserve(dir.path(), "../a.txt").unwrap();
        assert_eq!(one, dir.path().join("a (1).txt"));
        assert_eq!(two, dir.path().join("a (2).txt"));
        assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(), "mine");
    }
}
