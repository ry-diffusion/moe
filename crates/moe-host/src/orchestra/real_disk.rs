//! What deleting files really frees on APFS (card #1087). `du` counts a cloned block once per file that points at it, so a
//! target cloned from another looks full size. [`freed_bytes`] reads each file's physical extents (`F_LOG2PHYS_EXT`) and counts
//! the blocks only the doomed files point at.

use std::path::{Path, PathBuf};

/// Physical `(volume, start, end)` ranges.
type Ranges = Vec<(u64, u64, u64)>;

/// Appends the physical extents of the file at `path`. Unreadable files and holes add nothing.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn extents(path: &Path, out: &mut Ranges) {
    use std::os::fd::AsRawFd as _;
    use std::os::unix::fs::MetadataExt as _;
    const BLOCK: u64 = 4096;
    let Ok(f) = std::fs::File::open(path) else { return };
    let Ok(m) = f.metadata() else { return };
    let (dev, size) = (m.dev(), m.len());
    let mut at = 0;
    while at < size {
        let mut l = libc::log2phys { l2p_flags: 0, l2p_contigbytes: (size - at) as i64, l2p_devoffset: at as i64 };
        // SAFETY: fcntl on a descriptor we own, with the struct this command reads and writes.
        if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_LOG2PHYS_EXT, &raw mut l) } == -1 {
            break;
        }
        let (len, phys) = (l.l2p_contigbytes, l.l2p_devoffset);
        if len <= 0 {
            break;
        }
        let len = (len as u64).min(size - at);
        if phys >= 0 {
            out.push((dev, phys as u64, phys as u64 + len.next_multiple_of(BLOCK)));
        }
        at += len;
    }
}

#[cfg(not(target_os = "macos"))]
fn extents(path: &Path, out: &mut Ranges) {
    // No extent map here: every file has a range of its own, shared only by its hard links.
    use std::hash::{Hash as _, Hasher as _};
    let Ok(m) = path.metadata() else { return };
    let mut own = std::hash::DefaultHasher::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        (m.dev(), m.ino()).hash(&mut own);
    }
    #[cfg(not(unix))]
    path.hash(&mut own);
    out.push((own.finish(), 0, m.len()));
}

/// Every file under `p` (or `p` itself), symlinks not followed.
fn files(p: &Path, out: &mut Vec<PathBuf>) {
    let Ok(m) = std::fs::symlink_metadata(p) else { return };
    if m.is_dir() {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            files(&e.path(), out);
        }
    } else if m.is_file() {
        out.push(p.to_path_buf());
    }
}

/// The union of the extents of every file under `roots`, as sorted disjoint ranges; files in `skip` subtrees are left out.
fn union(roots: &[PathBuf], skip: &[PathBuf]) -> Ranges {
    let mut list = vec![];
    for r in roots {
        files(r, &mut list);
    }
    let mut ranges = vec![];
    for f in list.iter().filter(|f| !skip.iter().any(|s| f.starts_with(s))) {
        extents(f, &mut ranges);
    }
    ranges.sort_unstable();
    let mut out: Ranges = vec![];
    for r in ranges {
        match out.last_mut() {
            Some(last) if last.0 == r.0 && r.1 <= last.2 => last.2 = last.2.max(r.2),
            _ => out.push(r),
        }
    }
    out
}

fn length(r: &Ranges) -> u64 {
    r.iter().map(|r| r.2 - r.1).sum()
}

/// Bytes on disk that deleting `doomed` would give back: blocks no file under `kept` (outside `doomed`) also points at.
/// A clone kept somewhere not listed in `kept` is not seen, so list every target that may share blocks.
pub fn freed_bytes(doomed: &[PathBuf], kept: &[PathBuf]) -> u64 {
    let gone = union(doomed, &[]);
    let stay = union(kept, doomed);
    let mut shared = 0;
    let mut i = 0;
    for g in &gone {
        while i < stay.len() && (stay[i].0, stay[i].2) <= (g.0, g.1) {
            i += 1;
        }
        for s in stay[i..].iter().take_while(|s| (s.0, s.1) < (g.0, g.2)) {
            shared += g.2.min(s.2).saturating_sub(g.1.max(s.1));
        }
    }
    length(&gone) - shared
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn write(p: &Path, seed: u8, len: usize) {
        let mut f = std::fs::File::create(p).unwrap();
        f.write_all(&(0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect::<Vec<_>>()).unwrap();
        f.sync_all().unwrap();
    }

    #[test]
    fn a_clone_frees_nothing_until_the_last_copy_goes() {
        let d = moe_tmp::TempPath::dir("moe-real-disk");
        let (a, b) = (d.join("a"), d.join("b"));
        write(&a, 1, 1 << 20);
        assert!(std::process::Command::new("/bin/cp").arg("-c").arg(&a).arg(&b).status().unwrap().success());
        let both = [a.clone(), b.clone()];
        assert_eq!(freed_bytes(std::slice::from_ref(&b), std::slice::from_ref(&a)), 0, "the original still holds the blocks");
        assert_eq!(freed_bytes(&both, &[]), 1 << 20, "two clones of one block count once");
        write(&b, 2, 1 << 20);
        assert_eq!(freed_bytes(std::slice::from_ref(&b), std::slice::from_ref(&a)), 1 << 20, "rewritten, it is its own");
        assert_eq!(freed_bytes(&[d.join("b")], &[d.to_path_buf()]), 1 << 20, "kept may contain the doomed path");
    }

    /// Reads real targets and prints what each really holds and what the own-crate prune would free in it; deletes nothing.
    /// The spec is `MOE_MEASURE` or the file `target/measure.txt`: `/project1|/target1:/target2;/project2|/target3`. A target whose
    /// path holds `measure-copy` is also pruned (a copy made for this). Run with `--run-ignored all --no-capture`.
    #[test]
    #[ignore = "reads the real targets named in MOE_MEASURE or target/measure.txt"]
    fn measure_real_targets() {
        use crate::orchestra::unit_prune::{PRUNE_AFTER_SECS, own_unit_candidates, prune_candidates, workspace_members};
        let spec = std::env::var("MOE_MEASURE").or_else(|_| std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/measure.txt"))).unwrap_or_default();
        let groups: Vec<(PathBuf, Vec<PathBuf>)> = spec.trim().split(';').filter_map(|g| g.split_once('|')).map(|(p, t)| (p.into(), t.split(':').map(PathBuf::from).collect())).collect();
        let all: Vec<PathBuf> = groups.iter().flat_map(|g| g.1.clone()).filter(|t| !t.to_string_lossy().contains("measure-copy")).collect();
        let gib = |b: u64| b as f64 / f64::from(1u32 << 30);
        // Two hours ahead: nothing counts as just compiled or under an hour old, the most the rule can ever remove.
        let now = crate::orchestra::unit_prune::now_secs() + 7200;
        for (project, targets) in &groups {
            let members = workspace_members(project).unwrap_or_default();
            for t in targets {
                let others: Vec<PathBuf> = all.iter().filter(|o| *o != t).cloned().collect();
                let cands = own_unit_candidates(t, &members, now);
                let doomed: Vec<PathBuf> = cands.iter().flat_map(|c| c.paths.clone()).collect();
                println!(
                    "{}: whole target frees {:.2} GiB (apparent {:.2}); own-crate prune: {} units, frees {:.2} GiB (apparent {:.2})",
                    t.display(),
                    gib(freed_bytes(std::slice::from_ref(t), &others)),
                    gib(crate::orchestra::unit_prune::unshared_bytes(t, None)),
                    cands.len(),
                    gib(freed_bytes(&doomed, &all)),
                    gib(cands.iter().map(|c| c.bytes).sum()),
                );
                let old: Vec<PathBuf> = prune_candidates(t, now, PRUNE_AFTER_SECS).into_iter().flat_map(|c| c.paths).collect();
                println!("{}: the unit prune of ADR 0072 (2 days) would free {:.2} GiB", t.display(), gib(freed_bytes(&old, &all)));
                if t.to_string_lossy().contains("measure-copy") {
                    let apparent = crate::orchestra::unit_prune::prune(&cands);
                    println!("{}: copy pruned, {:.2} GiB apparent; {} candidates left", t.display(), gib(apparent), own_unit_candidates(t, &members, now).len());
                }
            }
        }
    }
}

#[cfg(test)]
mod every_platform {
    use super::*;

    #[test]
    fn distinct_files_share_nothing_and_a_hard_link_frees_nothing() {
        let d = moe_tmp::TempPath::dir("moe-real-disk-files");
        let (a, b, link) = (d.join("a"), d.join("b"), d.join("link"));
        for (p, byte) in [(&a, b'a'), (&b, b'b')] {
            std::fs::write(p, vec![byte; 1 << 20]).unwrap();
            std::fs::File::options().write(true).open(p).unwrap().sync_all().unwrap();
        }
        std::fs::hard_link(&a, &link).unwrap();
        assert_eq!(freed_bytes(std::slice::from_ref(&b), std::slice::from_ref(&a)), 1 << 20);
        assert_eq!(freed_bytes(&[a.clone(), b], &[]), 2 << 20);
        assert_eq!(freed_bytes(std::slice::from_ref(&link), std::slice::from_ref(&a)), 0);
    }
}
