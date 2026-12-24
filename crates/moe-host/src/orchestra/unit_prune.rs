//! Real disk cost of a build target and pruning of old unit hashes (card #573, ADR 0072).
//!
//! `du` counts the blocks an APFS clone shares with its origin in full, so a worker's target looks like 16 GB when its
//! own writes are 2 GB. [`unshared_bytes`] counts only the files that are not an untouched clone of the origin's
//! (same path, same size, same mtime: `cp -cRp` keeps the mtime). [`prune_candidates`] lists the unit hashes a target no
//! longer needs: per package, the newest [`KEEP_HASHES`] always stay, and so does what a recent unit depends on (ADR 0072 as
//! amended by card #1005); any other hash whose newest file is older than the age goes. It only ever lists; [`prune`] deletes, and the callers check that no build is alive first (ADR 0056).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::tmp_sweep::{dir_size, secs};

/// Hashes per package that are never pruned: a package legitimately has a lib, a build-script pair and a test unit
/// alive at once, and the newest ones are the current ones.
pub const KEEP_HASHES: usize = 3;
/// A hash older than this (and not among the newest [`KEEP_HASHES`]) is a candidate; the urgent sweep prunes at any age (the newest hashes still stay).
pub const PRUNE_AFTER_SECS: u64 = 2 * 24 * 3600;
pub const PRUNE_AFTER_URGENT_SECS: u64 = 0;
/// Units compiled this recently protect what they depend on, whatever the prune's age: cargo never touches a unit it reuses, so a
/// dependency in daily use looks as old as its first build.
const IN_USE_SECS: u64 = 24 * 3600;
/// Environment switch: the prune is on by default (decided for card #573); `MOE_PRUNE_UNITS=0` makes it a dry run that
/// only logs what it would remove.
pub const PRUNE_ENV: &str = "MOE_PRUNE_UNITS";

pub fn prune_enabled() -> bool {
    std::env::var_os(PRUNE_ENV).is_none_or(|v| v != "0")
}

/// One unit (a hash in one profile directory) that can go, with everything that carries its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub package: String,
    pub hash: String,
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    pub idle_days: u64,
}

/// `(package, hash)` of a unit file or directory name: `libfoo-0123456789abcdef.rlib`, `foo-<hash>`, `foo-<hash>.d`.
pub fn parse_unit(name: &str) -> Option<(String, String)> {
    let stem = name.split('.').next()?;
    let (pkg, hash) = stem.rsplit_once('-')?;
    (hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) && !pkg.is_empty()).then(|| (pkg.to_string(), hash.to_ascii_lowercase()))
}

/// The profile directories of a target: `<target>/<profile>` and `<target>/<triple>/<profile>` that hold `.fingerprint`
/// (or, in cargo's per-unit layout, a `build/` directory).
pub fn profile_dirs(target: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(target) else { return out };
    for e in rd.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        let is_profile = |p: &Path| p.join(".fingerprint").is_dir() || p.join("build").is_dir();
        if is_profile(&e.path()) {
            out.push(e.path());
        }
        if let Ok(sub) = std::fs::read_dir(e.path()) {
            out.extend(sub.flatten().filter(|s| s.file_type().is_ok_and(|t| t.is_dir()) && is_profile(&s.path())).map(|s| s.path()));
        }
    }
    out.sort();
    out
}

/// Newest mtime among the files under `p` (a directory's own mtime is not a use of the unit).
fn newest(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map_or(0, |rd| rd.flatten().map(|e| newest(&e.path())).max().unwrap_or(0)),
        Ok(m) => m.modified().map_or(0, secs),
        Err(_) => 0,
    }
}

/// Every hash the `seeds` reach through the dependencies in cargo's fingerprint files, themselves included. Removing one of
/// these makes cargo rebuild everything above it.
fn in_use<'a>(units: &'a Units, seeds: impl Iterator<Item = &'a str>) -> HashSet<String> {
    let mut by_print: HashMap<u64, Vec<&str>> = HashMap::new();
    let mut deps: HashMap<&str, Vec<u64>> = HashMap::new();
    for (hash, (_, paths, _)) in units {
        // `build/<package>/<hash>/fingerprint/`, or `.fingerprint/<package>-<hash>/` itself.
        for f in paths.iter().flat_map(|p| [p.join("fingerprint"), p.clone()]).filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
            let json = f.path();
            if json.extension().is_none_or(|x| x != "json") {
                continue;
            }
            // Next to `lib-foo.json`, `lib-foo` holds the fingerprint: 16 hex digits, little endian.
            if let Some(n) = std::fs::read_to_string(json.with_extension("")).ok().and_then(|s| u64::from_str_radix(s.trim(), 16).ok()) {
                by_print.entry(n.swap_bytes()).or_default().push(hash);
            }
            let v = std::fs::read(&json).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).unwrap_or_default();
            let of = v["deps"].as_array().into_iter().flatten().filter_map(|d| d.as_array()?.last()?.as_u64());
            deps.entry(hash).or_default().extend(of);
        }
    }
    let mut todo: Vec<&str> = seeds.collect();
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(h) = todo.pop() {
        if seen.insert(h.to_string()) {
            todo.extend(deps.get(h).into_iter().flatten().filter_map(|n| by_print.get(n)).flatten());
        }
    }
    seen
}

/// Unit hashes of `target` that no recent unit depends on, older than `age` and not among the newest [`KEEP_HASHES`] of their package.
/// Pure listing: nothing is touched. Sizes are apparent bytes.
pub fn prune_candidates(target: &Path, now: u64, age: u64) -> Vec<Candidate> {
    let mut out = vec![];
    for profile in profile_dirs(target) {
        let units = units_of(&profile);
        let recent = |m: u64| m > now || now - m < age.max(IN_USE_SECS);
        let used = in_use(&units, units.iter().filter(|(_, u)| recent(u.2)).map(|(h, _)| h.as_str()));
        let mut by_pkg: HashMap<String, Vec<(String, Vec<PathBuf>, u64)>> = HashMap::new();
        for (hash, (pkg, paths, m)) in units {
            by_pkg.entry(pkg).or_default().push((hash, paths, m));
        }
        for (pkg, mut v) in by_pkg {
            v.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            for (hash, paths, m) in v.into_iter().skip(KEEP_HASHES) {
                if m > now || now - m < age || used.contains(&hash) {
                    continue;
                }
                out.push(candidate(pkg.clone(), hash, paths, now - m));
            }
        }
    }
    biggest_first(out)
}

fn candidate(package: String, hash: String, paths: Vec<PathBuf>, idle: u64) -> Candidate {
    let bytes = paths.iter().map(|p| if p.is_dir() { dir_size(p) } else { p.metadata().map_or(0, |m| m.len()) }).sum();
    Candidate { package, hash, paths, bytes, idle_days: idle / 86400 }
}

fn biggest_first(mut out: Vec<Candidate>) -> Vec<Candidate> {
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.hash.cmp(&b.hash)));
    out
}

/// A unit of the project's own crates younger than this stays, whatever newer ones exist (card #1087).
const OWN_KEEP_SECS: u64 = 3600;
/// A target with a unit this young is left alone: a test run may be starting it, after cargo released its locks.
const OWN_QUIET_SECS: u64 = 600;

/// What a unit builds: the names of its fingerprint files (`lib-foo`, `test-lib-foo`, `bin-foo`, `run-build-script-...`).
fn unit_kind(paths: &[PathBuf]) -> Vec<String> {
    let mut kinds: Vec<String> = paths
        .iter()
        .flat_map(|p| [p.join("fingerprint"), p.clone()])
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|x| x == "json"))
        .filter_map(|f| f.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    kinds.sort();
    kinds
}

/// Old builds of the project's own crates (`members`, from `cargo metadata`): for each crate and kind of unit, everything but the
/// newest and what is under an hour old, except what one of those depends on. Dependencies are never listed. Empty when
/// anything in the target was compiled in the last ten minutes.
pub fn own_unit_candidates(target: &Path, members: &HashSet<String>, now: u64) -> Vec<Candidate> {
    let norm = |s: &str| s.replace('-', "_");
    let members: HashSet<String> = members.iter().map(|m| norm(m)).collect();
    let profiles: Vec<_> = profile_dirs(target).iter().map(|p| units_of(p)).collect();
    if profiles.iter().flat_map(HashMap::values).any(|u| u.2 + OWN_QUIET_SECS > now) {
        return vec![];
    }
    let mut out = vec![];
    for units in profiles {
        let mut newest: HashMap<(String, Vec<String>), (&str, u64)> = HashMap::new();
        let mut keep: Vec<&str> = vec![];
        for (hash, (pkg, paths, m)) in &units {
            if !members.contains(&norm(pkg)) || m + OWN_KEEP_SECS > now {
                keep.push(hash);
            }
            let best = newest.entry((norm(pkg), unit_kind(paths))).or_insert((hash, *m));
            if (*m, hash.as_str()) > (best.1, best.0) {
                *best = (hash, *m);
            }
        }
        keep.extend(newest.values().map(|v| v.0));
        // Only the project's own units seed the closure: an old dependency kept for itself must not protect anything.
        keep.retain(|h| members.contains(&norm(&units[*h].0)));
        let used = in_use(&units, keep.into_iter());
        for (hash, (pkg, paths, m)) in &units {
            if members.contains(&norm(pkg)) && !used.contains(hash) {
                out.push(candidate(pkg.clone(), hash.clone(), paths.clone(), now.saturating_sub(*m)));
            }
        }
    }
    biggest_first(out)
}

/// The workspace crates of `project`, from `cargo metadata`; None when it cannot say (then nothing is pruned).
pub fn workspace_members(project: &Path) -> Option<HashSet<String>> {
    let out = std::process::Command::new("cargo").args(["metadata", "--no-deps", "--offline", "--format-version", "1"]).current_dir(project).output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let names: HashSet<String> = v["packages"].as_array()?.iter().filter_map(|p| p["name"].as_str().map(String::from)).collect();
    (!names.is_empty()).then_some(names)
}

type Units = HashMap<String, (String, Vec<PathBuf>, u64)>;

/// The units of one profile directory: hash -> (package, paths, newest mtime).
fn units_of(profile: &Path) -> Units {
    // hash -> (package, paths, newest mtime)
    let mut units: HashMap<String, (String, Vec<PathBuf>, u64)> = HashMap::new();
    for (sub, in_deps) in [("deps", true), ("build", false), (".fingerprint", false)] {
        let Ok(rd) = std::fs::read_dir(profile.join(sub)) else { continue };
        for e in rd.flatten() {
            let Some((pkg, hash)) = parse_unit(&e.file_name().to_string_lossy()) else {
                // Cargo's per-unit layout (1.9x): `build/<package>/<hash>/{fingerprint,out}`; the unit is the hash dir.
                if sub == "build" && e.file_type().is_ok_and(|t| t.is_dir()) {
                    let pkg = e.file_name().to_string_lossy().into_owned();
                    for h in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                        let hn = h.file_name().to_string_lossy().into_owned();
                        if hn.len() == 16 && hn.bytes().all(|b| b.is_ascii_hexdigit()) {
                            let u = units.entry(hn.to_ascii_lowercase()).or_insert_with(|| (String::new(), vec![], 0));
                            u.0.clone_from(&pkg);
                            u.1.push(h.path());
                            u.2 = u.2.max(newest(&h.path()));
                        }
                    }
                }
                continue;
            };
            let m = newest(&e.path());
            let u = units.entry(hash).or_insert_with(|| (String::new(), vec![], 0));
            // The package name comes from build/ or .fingerprint/ when there is one: deps files carry a `lib` prefix.
            if u.0.is_empty() || !in_deps {
                u.0 = if in_deps { pkg.strip_prefix("lib").unwrap_or(&pkg).to_string() } else { pkg };
            }
            u.1.push(e.path());
            u.2 = u.2.max(m);
        }
    }
    units
}

/// Deletes the candidates; returns the bytes freed. The caller has checked that no build is alive in `target`.
pub fn prune(cands: &[Candidate]) -> u64 {
    let mut freed = 0;
    for c in cands {
        let mut ok = true;
        for p in &c.paths {
            let r = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
            ok &= r.is_ok() || !p.exists();
            if let Some(parent) = p.parent().filter(|d| d.parent().is_some_and(|g| g.ends_with("build"))) {
                let _ = std::fs::remove_dir(parent); // a package dir left empty (fails harmlessly when not)
            }
        }
        tracing::info!(package = %c.package, hash = %c.hash, bytes = c.bytes, idle_days = c.idle_days, ok, "unit prune: old hash removed");
        if ok {
            freed += c.bytes;
        }
    }
    freed
}

/// The listing a person reads before enabling the prune: one line per candidate, biggest first, and the total.
pub fn dry_run_report(target: &Path, now: u64, age: u64) -> (String, u64) {
    let cands = prune_candidates(target, now, age);
    let total: u64 = cands.iter().map(|c| c.bytes).sum();
    let mut s = format!("{}: {} candidate hashes, {:.2} GB\n", target.display(), cands.len(), total as f64 / f64::from(1u32 << 30));
    for c in cands.iter().take(40) {
        s += &format!("  {:>9.1} MB  {}-{}  idle {} d\n", c.bytes as f64 / 1048576., c.package, c.hash, c.idle_days);
    }
    (s, total)
}

/// What a target really costs on top of its origin: bytes of files that are not an untouched clone of the same path in
/// `origin` (same size and mtime). Without an origin, every file counts. Walks `target` once.
pub fn unshared_bytes(target: &Path, origin: Option<&Path>) -> u64 {
    fn walk(dir: &Path, rel: &Path, origin: Option<&Path>, total: &mut u64) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            let rel = rel.join(e.file_name());
            if t.is_dir() {
                walk(&e.path(), &rel, origin, total);
            } else if let Ok(m) = e.metadata() {
                let same = origin.is_some_and(|o| {
                    o.join(&rel).metadata().is_ok_and(|om| om.len() == m.len() && om.modified().ok().zip(m.modified().ok()).is_some_and(|(a, b)| a == b))
                });
                if !same {
                    *total += m.len();
                }
            }
        }
    }
    let mut total = 0;
    walk(target, Path::new(""), origin, &mut total);
    total
}

/// The now, for callers that have none.
pub fn now_secs() -> u64 {
    secs(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn file(p: &Path, bytes: usize, age_days: u64) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, vec![b'x'; bytes]).unwrap();
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(age_days * 86400)).unwrap();
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = crate::settings::data_dir().join("worktrees").join(format!("moe-test-prune-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn unit(target: &Path, pkg: &str, hash: &str, age: u64, bytes: usize) {
        file(&target.join(format!("debug/deps/lib{pkg}-{hash}.rlib")), bytes, age);
        file(&target.join(format!("debug/deps/{pkg}-{hash}.d")), 10, age);
        file(&target.join(format!("debug/.fingerprint/{pkg}-{hash}/lib-{pkg}.json")), 10, age);
    }

    /// `MOE_DRY_RUN_TARGETS="/a/target:/b/target" cargo test -p moe-host --lib dry_run_of_real_targets -- --ignored --nocapture`
    #[test]
    #[ignore = "reads real targets named in MOE_DRY_RUN_TARGETS; prints, deletes nothing"]
    fn dry_run_of_real_targets() {
        for t in std::env::var("MOE_DRY_RUN_TARGETS").unwrap_or_default().split(':').filter(|t| !t.is_empty()) {
            for days in [7, 1, 0] {
                println!("age {days} d: {}", dry_run_report(Path::new(t), now_secs(), days * 86400).0);
            }
        }
    }

    #[test]
    fn parses_unit_names() {
        assert_eq!(parse_unit("libserde_json-0123456789abcdef.rlib"), Some(("libserde_json".into(), "0123456789abcdef".into())));
        assert_eq!(parse_unit("a-b-0123456789ABCDEF"), Some(("a-b".into(), "0123456789abcdef".into())));
        assert_eq!(parse_unit("build-script-build"), None);
        assert_eq!(parse_unit("foo-0123"), None);
    }

    #[test]
    fn newest_hashes_stay_and_only_old_extra_hashes_are_candidates() {
        let t = tmp("cands").join("target");
        for (i, h) in ["1111111111111111", "2222222222222222", "3333333333333333", "4444444444444444", "5555555555555555"].iter().enumerate() {
            unit(&t, "foo", h, 10 + i as u64 * 5, 100); // 10, 15, 20, 25, 30 days
        }
        unit(&t, "lonely", "aaaaaaaaaaaaaaaa", 90, 100); // old but the only hash: kept
        let now = now_secs();
        let c = prune_candidates(&t, now, PRUNE_AFTER_SECS);
        let hashes: Vec<&str> = c.iter().map(|c| c.hash.as_str()).collect();
        assert_eq!(c.len(), 2, "{hashes:?}");
        assert!(hashes.contains(&"4444444444444444") && hashes.contains(&"5555555555555555"));
        assert!(c.iter().all(|c| c.package == "foo" && c.paths.len() == 3 && c.bytes >= 120));
        // a young extra hash is not a candidate whatever its rank
        assert_eq!(prune_candidates(&t, now, 40 * 86400), vec![]);
        // listing deletes nothing
        assert!(t.join("debug/deps/libfoo-5555555555555555.rlib").exists());
        let freed = prune(&c);
        assert!(freed >= 240);
        assert!(!t.join("debug/deps/libfoo-5555555555555555.rlib").exists() && !t.join("debug/.fingerprint/foo-4444444444444444").exists());
        assert!(t.join("debug/deps/libfoo-3333333333333333.rlib").exists() && t.join("debug/deps/liblonely-aaaaaaaaaaaaaaaa.rlib").exists());
        let _ = std::fs::remove_dir_all(t.parent().unwrap());
    }

    #[test]
    fn the_per_unit_build_layout_is_pruned_by_hash_dir() {
        let t = tmp("layout").join("target");
        for (i, h) in ["1111111111111111", "2222222222222222", "3333333333333333", "4444444444444444"].iter().enumerate() {
            file(&t.join(format!("debug/build/serde_json/{h}/out/libserde_json-{h}.rmeta")), 100, 10 + i as u64 * 10);
            file(&t.join(format!("debug/build/serde_json/{h}/fingerprint/lib-serde_json.json")), 10, 10 + i as u64 * 10);
        }
        let c = prune_candidates(&t, now_secs(), PRUNE_AFTER_SECS);
        assert_eq!(c.iter().map(|c| (c.package.as_str(), c.hash.as_str(), c.bytes)).collect::<Vec<_>>(), [("serde_json", "4444444444444444", 110)]);
        prune(&c);
        assert!(!t.join("debug/build/serde_json/4444444444444444").exists() && t.join("debug/build/serde_json/3333333333333333").exists());
        let _ = std::fs::remove_dir_all(t.parent().unwrap());
    }

    /// Card #1005: the urgent prune took old units a fresh build still used, and cargo rebuilt everything above them.
    #[test]
    fn what_a_recent_unit_depends_on_stays_even_in_the_urgent_prune() {
        let t = tmp("deps").join("target");
        let put = |pkg: &str, n: u64, age: u64, deps: &[u64]| {
            let dir = t.join(format!("debug/build/{pkg}/{n:016x}/fingerprint"));
            file(&dir.join(format!("lib-{pkg}")), 1, age);
            std::fs::write(dir.join(format!("lib-{pkg}")), format!("{:016x}", n.swap_bytes())).unwrap();
            let deps: Vec<_> = deps.iter().map(|d| serde_json::json!([0, "x", false, d])).collect();
            std::fs::write(dir.join(format!("lib-{pkg}.json")), serde_json::json!({ "deps": deps }).to_string()).unwrap();
            for f in [format!("lib-{pkg}"), format!("lib-{pkg}.json")] {
                let f = std::fs::File::options().write(true).open(dir.join(f)).unwrap();
                f.set_modified(SystemTime::now() - Duration::from_secs(age * 86400)).unwrap();
            }
        };
        put("app", 1, 0, &[2]);
        put("mid", 2, 9, &[u64::MAX - 5]);
        for n in 11..=13 {
            put("base", n, 3, &[]);
        }
        put("base", u64::MAX - 5, 9, &[]); // 4th newest, reached by app through mid
        put("base", 15, 9, &[]); // 5th newest, nobody uses it
        let c = prune_candidates(&t, now_secs(), PRUNE_AFTER_URGENT_SECS);
        assert_eq!(c.iter().map(|c| c.hash.as_str()).collect::<Vec<_>>(), ["000000000000000f"]);
        let _ = std::fs::remove_dir_all(t.parent().unwrap());
    }

    #[test]
    fn a_clone_costs_only_what_it_changed() {
        let root = tmp("unshared");
        let (o, c) = (root.join("origin"), root.join("clone"));
        file(&o.join("debug/deps/a"), 1000, 3);
        file(&o.join("debug/deps/b"), 500, 3);
        let ok = std::process::Command::new("cp").args(["-Rp"]).arg(&o).arg(&c).status().unwrap().success();
        assert!(ok);
        assert_eq!(unshared_bytes(&c, Some(&o)), 0, "untouched copy shares everything");
        assert_eq!(unshared_bytes(&c, None), 1500);
        file(&c.join("debug/deps/b"), 700, 0); // rewritten
        file(&c.join("debug/deps/new"), 300, 0);
        assert_eq!(unshared_bytes(&c, Some(&o)), 1000);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Card #1087: old test binaries and libs of the project's own crates go, dependencies and what a kept unit needs stay.
    #[test]
    fn old_builds_of_own_crates_go_and_dependencies_stay() {
        let t = tmp("own").join("target");
        let put = |pkg: &str, kind: &str, n: u64, hours: u64, deps: &[u64]| {
            let dir = t.join(format!("debug/build/{pkg}/{n:016x}/fingerprint"));
            std::fs::create_dir_all(&dir).unwrap();
            let deps: Vec<_> = deps.iter().map(|d| serde_json::json!([0, "x", false, d])).collect();
            for (name, text) in [(kind.to_string(), format!("{:016x}", n.swap_bytes())), (format!("{kind}.json"), serde_json::json!({ "deps": deps }).to_string())] {
                std::fs::write(dir.join(&name), text).unwrap();
                let f = std::fs::File::options().write(true).open(dir.join(name)).unwrap();
                f.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600)).unwrap();
            }
        };
        for (i, hours) in [2, 5, 9].into_iter().enumerate() {
            put("my-app", "test-lib-my_app", 0x10 + i as u64, hours, &[0x20 + i as u64]);
        }
        put("my-core", "lib-my_core", 0x20, 30, &[]); // needed by the newest test build
        put("my-core", "lib-my_core", 0x21, 20, &[]); // newest lib: stays even with nothing above it
        put("my-core", "lib-my_core", 0x22, 40, &[]);
        for n in 0x31..=0x36 {
            put("serde", "lib-serde", n, 100 + n, &[]);
        }
        let members: HashSet<String> = ["my-app".to_string(), "my-core".to_string()].into();
        let c = own_unit_candidates(&t, &members, now_secs());
        let mut hashes: Vec<u64> = c.iter().map(|c| u64::from_str_radix(&c.hash, 16).unwrap()).collect();
        hashes.sort_unstable();
        assert_eq!(hashes, [0x11, 0x12, 0x22]);
        prune(&c);
        assert!(t.join("debug/build/serde/0000000000000036").exists());
        put("serde", "lib-serde", 0x40, 0, &[]);
        assert_eq!(own_unit_candidates(&t, &members, now_secs()), vec![], "a target just compiled in is left alone");
        let _ = std::fs::remove_dir_all(t.parent().unwrap());
    }
}
