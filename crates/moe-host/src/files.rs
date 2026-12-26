//! The files of a folder as Moe offers them: the "@" of the composer, the symbol map, and `ListDir` for a client.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use moe_proto::DirEntry;

const WALK_CAP: usize = 20_000;
/// Folders never looked into outside a git repository.
const SKIP: [&str; 3] = [".git", "node_modules", "target"];

/// Every file of `dir`, relative paths. Git repos: tracked + untracked-not-ignored; anything else: a capped walk.
pub fn list(dir: &Path) -> Vec<String> {
    git_files(dir).unwrap_or_else(|| walk(dir))
}

/// What "@" finds in `dir`: its files and the folders above them, the best matches for `query` first.
pub fn mentions(dir: &Path, bots: &[&str], query: &str, badge: &str) -> Vec<moe_core::Cmd> {
    let mut all = moe_core::mention::items(bots, &moe_core::mention::with_dirs(list(dir)), query, badge);
    // Fewer letters are in the name of almost everything.
    if query.len() >= 3 && query.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        let declared = crate::project_files::symbols(dir, query).symbols.into_iter().take(6);
        all.extend(declared.map(|s| moe_core::Cmd { name: format!("{}:{}", s.path, s.line), description: s.text, hint: String::new() }));
    }
    all
}

/// `/map`: the symbols of the files of `dir`, short enough for a prompt.
pub fn symbol_map(dir: &Path) -> String {
    let mut files = list(dir);
    files.sort();
    files.dedup();
    moe_core::repomap::build_map(dir, &files, 8_000)
}

/// Why a folder is not listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirRefusal {
    /// Not inside one of the roots: by its name, by a `..`, or because a link is on the way.
    Outside,
    /// No such folder.
    Missing,
}

/// What is directly in `path`, a folder inside one of `roots`, without what git ignores. Names only, nothing is read.
///
/// `path` must be written from the root as the root is known, and what it really is must be the same place under the real root: so a `..`
/// or a link below the root is refused even when it leads back inside.
pub fn list_dir(path: &Path, roots: &[PathBuf]) -> Result<Vec<DirEntry>, DirRefusal> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(DirRefusal::Outside);
    }
    let mut refusal = DirRefusal::Outside;
    for root in roots {
        let Ok(rel) = path.strip_prefix(root) else { continue };
        if rel.components().any(|c| c.as_os_str() == ".git") {
            continue;
        }
        let (Ok(real), Ok(real_root)) = (path.canonicalize(), root.canonicalize()) else {
            refusal = DirRefusal::Missing;
            continue;
        };
        if real != real_root.join(rel) {
            continue;
        }
        if !real.is_dir() {
            refusal = DirRefusal::Missing;
            continue;
        }
        return Ok(entries(&real));
    }
    Err(refusal)
}

fn entries(dir: &Path) -> Vec<DirEntry> {
    let names: Vec<String> = match git_files(dir) {
        Some(files) => files.into_iter().map(|f| f.split_once('/').map_or(f.clone(), |(first, _)| first.to_string())).collect(),
        None => std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !SKIP.contains(&n.as_str())).collect(),
    };
    // A tracked file may be gone from the disk; a link is shown as a file and never followed.
    let found: BTreeMap<String, bool> = names.into_iter().filter_map(|n| std::fs::symlink_metadata(dir.join(&n)).ok().map(|m| (n, m.is_dir()))).collect();
    found.into_iter().map(|(name, dir)| DirEntry { name, dir }).collect()
}

fn git_files(dir: &Path) -> Option<Vec<String>> {
    let out = Command::new("git").arg("-C").arg(dir).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).split('\0').filter(|s| !s.is_empty()).map(str::to_string).collect())
}

/// shortcut: stops at `WALK_CAP` entries (breadth is by directory order), upgrade when a big non-git folder matters.
fn walk(dir: &Path) -> Vec<String> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if out.len() >= WALK_CAP {
                return out;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ty) = e.file_type() else { continue };
            if ty.is_dir() {
                if !SKIP.contains(&name.as_str()) {
                    stack.push(e.path());
                }
            } else if let Ok(rel) = e.path().strip_prefix(dir) {
                let s = rel.to_string_lossy();
                #[cfg(windows)]
                let s = s.replace('\\', "/");
                #[cfg(not(windows))]
                let s = s.into_owned();
                out.push(s);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_dir_stays_inside_the_root_whatever_the_path_says() {
        let tmp = moe_tmp::TempPath::new("moe-files-1150", "");
        let _ = std::fs::remove_dir_all(&tmp);
        let (root, out) = (tmp.join("root"), tmp.join("out"));
        std::fs::create_dir_all(root.join("src/deep")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(root.join("a.txt"), "").unwrap();
        std::fs::write(root.join("src/b.txt"), "").unwrap();
        std::fs::write(out.join("secret.txt"), "").unwrap();
        let roots = [root.clone()];
        let names = |p: &Path| list_dir(p, &roots).map(|v| v.into_iter().map(|e| (e.name, e.dir)).collect::<Vec<_>>());
        assert_eq!(names(&root), Ok(vec![("a.txt".into(), false), ("src".into(), true)]));
        assert_eq!(names(&root.join("src")), Ok(vec![("b.txt".into(), false), ("deep".into(), true)]));
        for outside in [out.clone(), root.join("../out"), root.join("src/.."), root.join(".git"), tmp.to_path_buf(), PathBuf::from("src"), PathBuf::from("/")] {
            assert_eq!(names(&outside), Err(DirRefusal::Outside), "{}", outside.display());
        }
        for missing in [root.join("nope"), root.join("a.txt")] {
            assert_eq!(names(&missing), Err(DirRefusal::Missing), "{}", missing.display());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&out, root.join("leak")).unwrap();
            symlink(root.join("src"), root.join("alias")).unwrap();
            for link in ["leak", "alias", "alias/deep"] {
                assert_eq!(names(&root.join(link)), Err(DirRefusal::Outside), "{link}");
            }
            assert!(names(&root).unwrap().contains(&("leak".into(), false)), "a link is a name, not a folder");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_repository_lists_what_git_does_not_ignore() {
        let dir = moe_tmp::TempPath::new("moe-files-git-1150", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("out")).unwrap();
        for f in ["src/lib.rs", "out/x.o", "new.txt"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        std::fs::write(dir.join(".gitignore"), "out\n").unwrap();
        assert!(Command::new("git").args(["init", "-q"]).current_dir(&*dir).status().unwrap().success());
        let got = list_dir(&dir, &[dir.to_path_buf()]).unwrap();
        assert_eq!(got.iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), [(".gitignore", false), ("new.txt", false), ("src", true)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
