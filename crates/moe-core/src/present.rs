//! Files the agent presents in the chat (card #699, ADR 0098): the rule that says which paths may be shown, and the words for a file's type.
//!
//! The agent names paths; Moe stores only the path and a few facts about each file (name, size) in an [`crate::Item::Files`], never the bytes. Because
//! the agent is not trusted, every path is checked against the folder the session works in (its cwd, which is the worktree for a worker):
//! no `..` anywhere, the path after resolving symlinks must still be inside that folder, it must be a regular file, and it must not be larger than
//! [`MAX_BYTES`]. The same check runs again when the user presses Open or Download, and when a picture is read for the chat, so a file swapped for a
//! symlink after it was presented is refused too.

use std::path::{Component, Path, PathBuf};

use crate::FileRef;
use crate::FileKind;

/// Largest file one call may present (50 MB).
pub const MAX_BYTES: u64 = 50 * 1024 * 1024;
/// Most files one call may present.
pub const MAX_FILES: usize = 20;

/// Why a path was not accepted. The text goes back to the agent, so it says what to do.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PresentError {
    #[error("no files given: pass at least one path")]
    Empty,
    #[error("too many files: {given} given, at most {max} per call")]
    TooMany { given: usize, max: usize },
    #[error("{path}: '..' is not allowed in a path; give the path without it")]
    ParentComponent { path: String },
    #[error("{path}: the file does not exist or cannot be read ({why})")]
    Unreadable { path: String, why: String },
    #[error("{path}: outside the session's folder {root}; only files inside it can be presented (copy the file there first)")]
    Outside { path: String, root: String },
    #[error("{path}: not a regular file; present files, not folders")]
    NotAFile { path: String },
    #[error("{path}: {size} bytes is larger than the {max} byte limit")]
    TooLarge { path: String, size: u64, max: u64 },
}

/// Checks one path and returns its resolved absolute form. `root` is the session's folder; a relative `path` is taken from it.
pub fn check(root: &Path, path: &str) -> Result<(PathBuf, u64), PresentError> {
    if path.trim().is_empty() {
        return Err(PresentError::Unreadable { path: path.to_string(), why: "empty path".into() });
    }
    let asked = Path::new(path);
    if asked.components().any(|c| c == Component::ParentDir) {
        tracing::warn!(path, "present: refused, has a '..'");
        return Err(PresentError::ParentComponent { path: path.to_string() });
    }
    let full = if asked.is_absolute() { asked.to_path_buf() } else { root.join(asked) };
    let unreadable = |e: std::io::Error| PresentError::Unreadable { path: path.to_string(), why: e.kind().to_string() };
    let root_real = root.canonicalize().map_err(unreadable)?;
    let real = full.canonicalize().map_err(unreadable)?;
    if !real.starts_with(&root_real) {
        tracing::warn!(path, root = %root_real.display(), "present: refused, resolves outside the session's folder");
        return Err(PresentError::Outside { path: path.to_string(), root: root_real.display().to_string() });
    }
    let meta = std::fs::metadata(&real).map_err(unreadable)?;
    if !meta.is_file() {
        return Err(PresentError::NotAFile { path: path.to_string() });
    }
    if meta.len() > MAX_BYTES {
        return Err(PresentError::TooLarge { path: path.to_string(), size: meta.len(), max: MAX_BYTES });
    }
    Ok((real, meta.len()))
}

/// Checks every path of a call (count first, then each path) and describes the files. One bad path refuses the whole call, so the agent
/// fixes it and presents everything together.
pub fn describe_all(root: &Path, paths: &[String]) -> Result<Vec<FileRef>, PresentError> {
    if paths.is_empty() {
        return Err(PresentError::Empty);
    }
    if paths.len() > MAX_FILES {
        return Err(PresentError::TooMany { given: paths.len(), max: MAX_FILES });
    }
    let mut out: Vec<FileRef> = Vec::with_capacity(paths.len());
    for p in paths {
        let (real, size) = check(root, p)?;
        if out.iter().any(|f| Path::new(&f.path) == real) {
            continue;
        }
        let name = real.file_name().map_or_else(|| real.display().to_string(), |n| n.to_string_lossy().into_owned());
        out.push(FileRef { path: real.display().to_string(), name, size, kind: FileKind::File, unreachable: false });
    }
    Ok(out)
}

/// Copies the checked file at `path` to `dest`. Returns the bytes copied.
pub fn copy_checked(root: &Path, path: &str, dest: &Path) -> Result<u64, String> {
    let (real, _) = check(root, path).map_err(|e| e.to_string())?;
    std::fs::copy(real, dest).map_err(|e| e.kind().to_string())
}

/// A name that does not exist yet in `dir`: `name`, else `name (1).ext`, `name (2).ext`...
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (1..10_000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Suggested filename for downloading an image (`moe-YYYYMMDD-HHMMSS.<ext>`).
pub fn suggested_image_name(mime: &str, unix_secs: u64) -> String {
    let ext = match mime {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Howard Hinnant's civil_from_days (UTC).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("moe-{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}.{ext}")
}

/// Whether the chat draws the file as a picture (png, jpg, gif, webp, svg).
pub fn is_image(name: &str) -> bool {
    matches!(extension(name).as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg")
}

/// The MIME type of a picture the chat can draw, by extension. SVG is a drawing the image decoder reads like the others.
pub fn image_mime(name: &str) -> Option<&'static str> {
    Some(match extension(name).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// The lower-case extension of a file name, empty when it has none.
pub fn extension(name: &str) -> String {
    Path::new(name).extension().map_or_else(String::new, |e| e.to_string_lossy().to_ascii_lowercase())
}

/// The type shown on a card: the extension in capitals ("3MF", "PDF"); "FILE" when there is none.
pub fn type_label(name: &str) -> String {
    let e = extension(name);
    if e.is_empty() { "FILE".to_string() } else { e.to_ascii_uppercase() }
}

const DATA: &[&str] = &[
    "csv", "tsv", "json", "jsonl", "sqlite", "db", "parquet", "xlsx", "xls", "sql",
];
const CODE: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "py", "go", "java", "kt", "swift", "c", "h", "cpp", "hpp",
    "cs", "rb", "php", "sh", "zsh", "fish", "lua", "toml", "yaml", "yml", "html", "css", "scss",
    "vue", "svelte", "wit", "ftl", "md",
];

/// The icon for `f`, by kind and extension (only the icons the app already ships).
pub fn file_icon(f: &FileRef) -> &'static str {
    if f.kind == FileKind::Dir {
        return crate::ph!("folder-simple");
    }
    let ext = Path::new(&f.name)
        .extension()
        .and_then(|e| e.to_str())
        .map_or_else(String::new, str::to_ascii_lowercase);
    if DATA.contains(&ext.as_str()) {
        crate::ph!("database")
    } else if CODE.contains(&ext.as_str()) {
        crate::ph!("terminal-window")
    } else {
        crate::ph!("file-text")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("moe-present-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_file_inside_the_folder_is_accepted_by_absolute_and_relative_path() {
        let root = dir("in");
        std::fs::write(root.join("a.png"), b"x").unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/b.3mf"), b"yy").unwrap();
        let got = describe_all(&root, &["a.png".into(), root.join("sub/b.3mf").display().to_string(), "a.png".into()]).unwrap();
        assert_eq!(got.len(), 2, "the repeated path is one file");
        assert_eq!((got[0].name.as_str(), got[0].size), ("a.png", 1));
        assert_eq!((got[1].name.as_str(), got[1].size), ("b.3mf", 2));
        assert!(Path::new(&got[0].path).is_absolute());
    }

    #[test]
    fn dot_dot_is_refused_even_when_it_stays_inside() {
        let root = dir("dots");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.txt"), b"x").unwrap();
        for p in ["sub/../a.txt".to_string(), "../a.txt".to_string(), format!("{}/sub/../a.txt", root.display())] {
            assert!(matches!(check(&root, &p), Err(PresentError::ParentComponent { .. })), "{p}");
        }
    }

    #[test]
    fn an_absolute_path_outside_the_folder_is_refused() {
        let root = dir("out-root");
        let other = dir("out-other");
        std::fs::write(other.join("secret.txt"), b"x").unwrap();
        let e = check(&root, &other.join("secret.txt").display().to_string()).unwrap_err();
        assert!(matches!(e, PresentError::Outside { .. }), "{e}");
        assert!(e.to_string().contains("outside the session's folder"));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_that_leaves_the_folder_is_refused_and_one_that_stays_is_fine() {
        let root = dir("link-root");
        let other = dir("link-other");
        std::fs::write(other.join("secret.txt"), b"x").unwrap();
        std::fs::write(root.join("real.txt"), b"ok").unwrap();
        std::os::unix::fs::symlink(other.join("secret.txt"), root.join("leak.txt")).unwrap();
        std::os::unix::fs::symlink(&other, root.join("leakdir")).unwrap();
        std::os::unix::fs::symlink(root.join("real.txt"), root.join("alias.txt")).unwrap();
        assert!(matches!(check(&root, "leak.txt"), Err(PresentError::Outside { .. })));
        assert!(matches!(check(&root, "leakdir/secret.txt"), Err(PresentError::Outside { .. })), "a folder link is followed too");
        let (real, size) = check(&root, "alias.txt").unwrap();
        assert_eq!(size, 2);
        assert_eq!(real, root.join("real.txt").canonicalize().unwrap());
    }

    #[test]
    fn a_missing_path_and_a_folder_are_refused() {
        let root = dir("kinds");
        std::fs::create_dir_all(root.join("d")).unwrap();
        assert!(matches!(check(&root, "nope.png"), Err(PresentError::Unreadable { .. })));
        assert!(matches!(check(&root, "d"), Err(PresentError::NotAFile { .. })));
        assert!(matches!(check(&root, " "), Err(PresentError::Unreadable { .. })));
    }

    #[test]
    fn the_size_limit_is_enforced_at_the_limit() {
        let root = dir("size");
        let f = std::fs::File::create(root.join("big.bin")).unwrap();
        f.set_len(MAX_BYTES).unwrap();
        assert!(check(&root, "big.bin").is_ok(), "exactly the limit is fine");
        f.set_len(MAX_BYTES + 1).unwrap();
        let e = check(&root, "big.bin").unwrap_err();
        assert!(matches!(e, PresentError::TooLarge { size, .. } if size == MAX_BYTES + 1), "{e}");
    }

    #[test]
    fn the_count_limit_is_enforced_and_an_empty_call_is_refused() {
        let root = dir("count");
        let names: Vec<String> = (0..=MAX_FILES).map(|n| format!("f{n}.txt")).collect();
        for n in &names {
            std::fs::write(root.join(n), b"x").unwrap();
        }
        assert_eq!(describe_all(&root, &names[..MAX_FILES]).unwrap().len(), MAX_FILES, "20 is fine");
        assert_eq!(describe_all(&root, &names).unwrap_err(), PresentError::TooMany { given: MAX_FILES + 1, max: MAX_FILES });
        assert_eq!(describe_all(&root, &[]).unwrap_err(), PresentError::Empty);
    }

    #[test]
    fn one_bad_path_refuses_the_whole_call() {
        let root = dir("whole");
        std::fs::write(root.join("ok.txt"), b"x").unwrap();
        assert!(describe_all(&root, &["ok.txt".into(), "../x".into()]).is_err());
    }

    #[test]
    fn words_for_a_file() {
        assert!(is_image("A.PNG") && is_image("x.svg") && is_image("x.jpeg") && !is_image("x.3mf") && !is_image("png"));
        assert_eq!(image_mime("a.webp"), Some("image/webp"));
        assert_eq!(image_mime("a.pdf"), None);
        assert_eq!(type_label("model.3mf"), "3MF");
        assert_eq!(type_label("Makefile"), "FILE");
    }
}
