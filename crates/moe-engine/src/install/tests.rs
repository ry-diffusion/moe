use std::io::Write;

use moe_tmp::TempPath;

#[cfg(target_os = "macos")]
use super::system::FRAMEWORK;
use super::*;

/// A folder of the archive that is kept, and where it lands.
#[cfg(target_os = "macos")]
const UNDER: (&str, &str) = (
    "Release/Chromium Embedded Framework.framework",
    "Frameworks/Chromium Embedded Framework.framework",
);
#[cfg(target_os = "linux")]
const UNDER: (&str, &str) = ("Resources/locales", "locales");
#[cfg(target_os = "macos")]
const LICENCE: &str = "Resources/LICENSE.txt";
#[cfg(target_os = "linux")]
const LICENCE: &str = "LICENSE.txt";

#[test]
fn browser_engine_defaults_on_without_installing_and_remembers_an_opt_out() {
    let dir = TempPath::dir("moe-engine-choice");
    let data = dir.path();
    fs::create_dir_all(data).unwrap();
    assert!(enabled(data));
    fs::write(data.join("browser-engine-on"), "").unwrap();
    assert!(enabled(data));
    set_enabled(data, false).unwrap();
    assert!(!enabled(data));
    set_enabled(data, true).unwrap();
    set_enabled(data, true).unwrap();
    assert!(enabled(data));
    assert!(!root(data).exists());
}

/// One ustar entry.
fn entry(name: &str, kind: u8, link: &str, body: &[u8]) -> Vec<u8> {
    let mut h = vec![0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..108].copy_from_slice(b"0000755\0");
    h[124..136].copy_from_slice(format!("{:011o}\0", body.len()).as_bytes());
    h[156] = kind;
    h[157..157 + link.len()].copy_from_slice(link.as_bytes());
    h.extend_from_slice(body);
    h.resize(h.len().next_multiple_of(512), 0);
    h
}

fn tar(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut all = entries.concat();
    all.resize(all.len() + 1024, 0);
    all
}

fn refused(entries: &[Vec<u8>]) -> String {
    let dir = TempPath::dir("moe-engine-hostile");
    let into = dir.path().join("into");
    fs::create_dir_all(&into).unwrap();
    let why = untar(&tar(entries)[..], &into, &AtomicBool::new(false)).unwrap_err();
    assert!(!dir.path().join("out").exists());
    why.to_string()
}

#[test]
fn a_hostile_archive_is_refused() {
    let framework = format!("top/{}", UNDER.0);
    for bad in [
        entry("/etc/out", b'0', "", b"x"),
        entry("top/../../out", b'0', "", b"x"),
        entry(&format!("{framework}/l"), b'2', "../../../out", b""),
        entry(&format!("{framework}/l"), b'2', "/etc", b""),
        entry(&format!("{framework}/h"), b'1', "top/x", b""),
        entry("top/dev", b'3', "", b""),
    ] {
        assert!(refused(&[bad]).starts_with("the archive was refused"));
    }
    let cut = entry(&format!("{framework}/a"), b'0', "", &[1; 2000]);
    let dir = TempPath::dir("moe-engine-cut");
    assert!(untar(&cut[..700], dir.path(), &AtomicBool::new(false)).is_err());
}

#[cfg(unix)]
#[test]
fn a_chain_of_links_does_not_lead_out() {
    let framework = format!("top/{}", UNDER.0);
    let link = |name: &str, to: &str| entry(&format!("{framework}/{name}"), b'2', to, b"");
    let dir = entry(&format!("{framework}/x/"), b'5', "", b"");
    // In words `b` stays in; followed, `x/a` is the folder above `x` and `b` is above what is unpacked.
    let out = [dir.clone(), link("x/a", ".."), link("b", "x/a/../../..")];
    assert!(refused(&out).starts_with("the archive was refused: the link"));
    // The same in the other order, when nothing is there to follow yet.
    let out = [dir.clone(), link("b", "x/a/../../.."), link("x/a", "..")];
    assert!(refused(&out).starts_with("the archive was refused: the link"));
    // One that leads to nothing is refused too: there is no real place to look at.
    let out = [dir.clone(), link("gone", "nowhere")];
    assert!(refused(&out).starts_with("the archive was refused: the link"));
    let into = TempPath::dir("moe-engine-chain");
    let fine = tar(&[dir, link("x/a", ".."), link("b", "x/a/x")]);
    untar(&fine[..], into.path(), &AtomicBool::new(false)).unwrap();
}

#[test]
fn only_the_framework_and_the_licences_are_kept() {
    let dir = TempPath::dir("moe-engine-kept");
    let long = format!("top/{}/{}", UNDER.0, "n".repeat(120));
    let all = tar(&[
        entry("top/", b'5', "", b""),
        entry("top/LICENSE.txt", b'0', "", b"l"),
        entry("top/CMakeLists.txt", b'0', "", b"c"),
        entry("@LongLink", b'L', "", format!("{long}\0").as_bytes()),
        entry("cut", b'0', "", b"long"),
        entry(&format!("top/{}/n", UNDER.0), b'0', "", b"n"),
        entry(&format!("top/{}/Current", UNDER.0), b'2', "n", b""),
        entry("top/Release/chrome-sandbox", b'0', "", b"s"),
    ]);
    untar(&all[..], dir.path(), &AtomicBool::new(false)).unwrap();
    let framework = dir.path().join(UNDER.1);
    assert_eq!(fs::read(framework.join("n".repeat(120))).unwrap(), b"long");
    assert!(framework.join("Current").is_symlink());
    assert!(dir.path().join(LICENCE).is_file());
    assert!(!dir.path().join("chrome-sandbox").exists());
    assert!(!dir.path().join("CMakeLists.txt").exists());
}

/// A pin of a local file, and the folder with stand-ins for the programs.
fn local(dir: &Path, bytes: &[u8], sha: Option<&str>) -> (Pin, PathBuf) {
    let file = dir.join("archive.tar.bz2");
    File::create(&file).unwrap().write_all(bytes).unwrap();
    let programs = dir.join("programs");
    fs::create_dir_all(&programs).unwrap();
    for p in PROGRAMS {
        fs::write(programs.join(p), p).unwrap();
    }
    let leak = |s: String| -> &'static str { s.leak() };
    let pin = Pin {
        version: "1",
        url: leak(format!("file://{}", file.display())),
        bytes: bytes.len() as u64,
        sha256: sha.map_or_else(|| leak(sha256(bytes)), |s| leak(s.into())),
        unpacked: 0,
    };
    (pin, programs)
}

fn nothing_left(root: &Path) {
    let left = fs::read_dir(root).map_or(0, Iterator::count);
    assert_eq!(left, 0, "half an install stayed");
}

#[test]
fn a_bad_hash_a_cut_download_and_a_cancel_leave_nothing() {
    let dir = TempPath::dir("moe-engine-bad");
    let root = dir.path().join("root");
    let no = AtomicBool::new(false);
    let zeros = "0".repeat(64);
    let (pin, programs) = local(dir.path(), b"not what was pinned", Some(&zeros));
    let why = install(&root, &pin, &programs, &no, &|_| {}).unwrap_err();
    assert!(matches!(why, Error::Hash { .. }), "{why}");
    nothing_left(&root);

    let cut = Pin {
        bytes: pin.bytes + 1,
        ..pin
    };
    let why = install(&root, &cut, &programs, &no, &|_| {}).unwrap_err();
    assert!(matches!(why, Error::Download(_)), "{why}");
    nothing_left(&root);

    let why = install(&root, &pin, &programs, &AtomicBool::new(true), &|_| {}).unwrap_err();
    assert!(matches!(why, Error::Canceled | Error::Hash { .. }), "{why}");
    nothing_left(&root);
    assert!(installed(&root, &pin).is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn a_good_archive_is_installed_signed_and_alone() {
    let dir = TempPath::dir("moe-engine-good");
    let root = dir.path().join("root");
    let plain = dir.path().join("plain.tar");
    let framework = format!("top/Release/{FRAMEWORK}");
    let body = fs::read("/usr/bin/true").unwrap();
    let info = br#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Chromium Embedded Framework</string><key>CFBundleIdentifier</key><string>test.cef</string></dict></plist>"#;
    fs::write(
        &plain,
        tar(&[
            entry("top/LICENSE.txt", b'0', "", b"l"),
            entry(
                &format!("{framework}/Chromium Embedded Framework"),
                b'0',
                "",
                &body,
            ),
            entry(&format!("{framework}/Resources/Info.plist"), b'0', "", info),
        ]),
    )
    .unwrap();
    let packed = Command::new("bzip2")
        .arg("-c")
        .arg(&plain)
        .output()
        .unwrap()
        .stdout;
    let (pin, programs) = local(dir.path(), &packed, None);
    for p in PROGRAMS {
        fs::write(programs.join(p), &body).unwrap();
    }
    fs::create_dir_all(root.join("0-older")).unwrap();
    fs::write(root.join(".DS_Store"), "stray").unwrap();
    let seen = std::sync::atomic::AtomicU64::new(0);
    let program = install(&root, &pin, &programs, &AtomicBool::new(false), &|n| {
        seen.store(n, Ordering::Relaxed);
    })
    .unwrap();
    assert!(program.is_file());
    assert_eq!(seen.load(Ordering::Relaxed), pin.bytes);
    assert!(!root.join("0-older").exists(), "one version is kept");
    // What somebody else put in the engine's program does not run again.
    fs::write(&program, "changed").unwrap();
    refresh(&root, &pin, &programs).unwrap();
    assert_ne!(fs::read(&program).unwrap(), b"changed");
    remove(&root).unwrap();
    assert!(installed(&root, &pin).is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn a_good_archive_is_installed_in_one_folder_and_alone() {
    let dir = TempPath::dir("moe-engine-good");
    let root = dir.path().join("root");
    let plain = dir.path().join("plain.tar");
    fs::write(
        &plain,
        tar(&[
            entry("top/LICENSE.txt", b'0', "", b"l"),
            entry("top/Release/libcef.so", b'0', "", b"not a library"),
            entry("top/Resources/icudtl.dat", b'0', "", b"d"),
        ]),
    )
    .unwrap();
    let packed = Command::new("bzip2")
        .arg("-c")
        .arg(&plain)
        .output()
        .unwrap()
        .stdout;
    let (pin, programs) = local(dir.path(), &packed, None);
    fs::create_dir_all(root.join("0-older")).unwrap();
    let program = install(&root, &pin, &programs, &AtomicBool::new(false), &|_| {}).unwrap();
    let folder = program.parent().unwrap();
    for file in ["moe-engine", "moe-engine-helper", "libcef.so", "icudtl.dat"] {
        assert!(folder.join(file).is_file(), "{file}");
    }
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        1,
        "one version is kept"
    );
    fs::write(programs.join(PROGRAMS[0]), "newer").unwrap();
    refresh(&root, &pin, &programs).unwrap();
    assert_eq!(fs::read(&program).unwrap(), b"newer");
    remove(&root).unwrap();
    assert!(installed(&root, &pin).is_none());
}

#[test]
#[ignore = "needs the real archive: MOE_CEF_ARCHIVE, MOE_ENGINE_PROGRAMS and MOE_ENGINE_ROOT; installs about 360 MB"]
fn the_official_archive_installs() {
    let var = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
    let url = format!("file://{}", var("MOE_CEF_ARCHIVE").display());
    let pin = Pin {
        url: url.leak(),
        ..super::pin().unwrap()
    };
    let started = std::time::Instant::now();
    let root = var("MOE_ENGINE_ROOT");
    let no = AtomicBool::new(false);
    let program = install(&root, &pin, &var("MOE_ENGINE_PROGRAMS"), &no, &|_| {}).unwrap();
    println!(
        "installed in {:?}: {}",
        started.elapsed(),
        program.display()
    );
    #[cfg(target_os = "macos")]
    {
        let app = program.ancestors().nth(3).unwrap();
        let mut verify = Command::new("codesign");
        verify.args(["--verify", "--deep", "--strict"]).arg(app);
        assert!(verify.status().unwrap().success());
    }
}
