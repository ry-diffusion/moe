//! `snapshot_ui` (card #816): Moe draws its own picture instead of anyone capturing the screen.
//!
//! The Host does not draw: it runs `moe-rune-fixture`, which paints one scene of the real interface from made-up data, with no window, and
//! writes a PNG. The Host picks the program, writes its command line, waits for it (off the actor, with a time limit) and answers with the
//! path. The picture goes to a folder under the system temp dir, never into a repository. Nothing here asks the system for screen pixels.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::actor::HostHandle;

/// The environment variable that names the program, checked first.
pub const BIN_ENV: &str = "MOE_SNAPSHOT_BIN";
const BIN: &str = "moe-rune-fixture";
/// How a worker in a Moe worktree builds it.
pub const BUILD_HINT: &str = "run_task {name: \"build\", args: \"-p moe-rune --bins\"}";
/// A scene takes about a second.
const TIME_LIMIT: Duration = Duration::from_secs(120);
/// The moment of the scene that is drawn, in its own seconds: what comes in has come.
const AT: &str = "3";
const SIDE: std::ops::RangeInclusive<u32> = 320..=4096;

/// What is drawn: a scene of `moe-rune` by its name, the room it has in points, and the theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub scene: String,
    pub size: (u32, u32),
    pub dark: bool,
}

/// The call's arguments.
pub fn spec_of(a: &Value) -> Result<Spec, String> {
    let scene = a["screen"].as_str().unwrap_or("conversation").trim();
    // It becomes an argument and part of a file's name.
    if scene.is_empty() || scene.len() > 40 || !scene.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') || scene.starts_with('-') {
        return Err(format!("no scene {scene:?}: a scene is a word like conversation, home, board, hub or settings-general"));
    }
    let size = a["size"].as_str().unwrap_or("1280x800");
    let side = |s: &str| s.trim().parse::<u32>().ok().filter(|n| SIDE.contains(n));
    let size = size.split_once('x').and_then(|(w, h)| Some((side(w)?, side(h)?)));
    let size = size.ok_or("size is WIDTHxHEIGHT in points, each 320 to 4096 (390x844 is a phone)")?;
    let dark = match a["theme"].as_str() {
        None | Some("light") => false,
        Some("dark") => true,
        Some(t) => return Err(format!("no theme {t:?}: light or dark")),
    };
    Ok(Spec { scene: scene.into(), size, dark })
}

/// The program to run: [`BIN_ENV`], else the one next to this executable, else `target/debug` of the calling session's folder. Not found: the
/// error says how to build it (nothing is built here).
pub fn locate(env: Option<OsString>, exe: Option<&Path>, worktree: Option<&Path>) -> Result<PathBuf, String> {
    let name = format!("{BIN}{}", std::env::consts::EXE_SUFFIX);
    let candidates = [
        env.filter(|v| !v.is_empty()).map(PathBuf::from),
        exe.and_then(Path::parent).map(|d| d.join(&name)),
        worktree.map(|w| w.join("target").join("debug").join(&name)),
    ];
    let mut tried = vec![];
    for c in candidates.into_iter().flatten() {
        if c.is_file() {
            return Ok(c);
        }
        tried.push(c.display().to_string());
    }
    let tried = if tried.is_empty() { "nowhere (no executable path or session folder)".to_string() } else { tried.join(", ") };
    Err(format!("{BIN} is not built. In a Moe checkout, {BUILD_HINT} (or point {BIN_ENV} at it), then call snapshot_ui again. Looked in: {tried}"))
}

fn theme(dark: bool) -> &'static str {
    if dark { "dark" } else { "light" }
}

/// Where the picture goes: a folder under the system temp dir (outside any repository), one file per call.
pub fn out_path(spec: &Spec) -> PathBuf {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let name = format!("{}-{}x{}-{}-{ms}.png", spec.scene, spec.size.0, spec.size.1, theme(spec.dark));
    std::env::temp_dir().join("moe-snapshots").join(name)
}

/// Pictures older than this are deleted at the next call: the reader is told to delete its own, this catches the ones it forgot.
const KEEP: Duration = Duration::from_secs(3600);

/// Deletes the old pictures of `dir` (files only, `.png` only).
pub fn sweep(dir: &Path, keep: Duration) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > keep);
        if old && p.extension().is_some_and(|x| x == "png") && p.is_file() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Draws `spec` into `out`, within the time limit. Blocking: call it off the actor.
pub fn run(bin: &Path, spec: &Spec, out: &Path) -> Result<PathBuf, String> {
    let started = Instant::now();
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut child = Command::new(bin)
        .args(["--scene", &spec.scene, "--theme", theme(spec.dark), "--at", AT, "--size", &format!("{}x{}", spec.size.0, spec.size.1), "--snap"])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", bin.display()))?;
    // Read as it comes: a full pipe would stop the program.
    let said = child.stderr.take().and_then(|mut e| {
        let read = move || {
            use std::io::Read as _;
            let mut all = Vec::new();
            let _ = e.read_to_end(&mut all);
            String::from_utf8_lossy(&all).into_owned()
        };
        std::thread::Builder::new().name("moe-snapshot-said".into()).spawn(read).ok()
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() > TIME_LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                tracing::warn!(bin = %bin.display(), scene = %spec.scene, "the drawing was stopped after the time limit");
                return Err(format!("the drawing took more than {} s and was stopped", TIME_LIMIT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(format!("waiting for the drawing: {e}")),
        }
    };
    let said = said.and_then(|t| t.join().ok()).unwrap_or_default();
    if !status.success() || !out.is_file() {
        tracing::warn!(%status, scene = %spec.scene, "a scene was not drawn");
        return Err(format!("{:?} was not drawn ({status}): {}", spec.scene, moe_core::text::cut_chars(&said, 2000)));
    }
    tracing::info!(path = %out.display(), scene = %spec.scene, ms = started.elapsed().as_millis() as u64, "snapshot_ui drew a scene");
    Ok(out.to_path_buf())
}

/// The tool's answer for a written picture.
pub fn answer(spec: &Spec, path: &Path) -> String {
    json!({
        "path": path.display().to_string(),
        "screen": spec.scene,
        "size": format!("{}x{}", spec.size.0, spec.size.1),
        "theme": theme(spec.dark),
        "note": "Drawn by Moe itself, with no window, from made-up data; no screen was captured. The file is in a temp folder: read it, attach it to a card if useful, then delete it; never commit it.",
    })
    .to_string()
}

/// `snapshot_ui` for the caller `from` (its session folder is the last place the program is looked for).
pub async fn serve(h: &HostHandle, args: &Value, from: Option<u64>) -> Result<String, String> {
    let spec = spec_of(args)?;
    let worktree = h.call_async("mcp_snapshot_cwd", move |host| from.and_then(|f| host.session(f)).map(|s| s.cwd.clone())).await.flatten();
    let bin = locate(std::env::var_os(BIN_ENV), std::env::current_exe().ok().as_deref(), worktree.as_deref())?;
    let out = out_path(&spec);
    if let Some(dir) = out.parent() {
        sweep(dir, KEEP);
    }
    let path = smol::unblock({
        let spec = spec.clone();
        move || run(&bin, &spec, &out)
    })
    .await?;
    Ok(answer(&spec, &path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_is_a_plain_word_and_the_rest_has_a_default() {
        assert_eq!(spec_of(&json!({})).unwrap(), Spec { scene: "conversation".into(), size: (1280, 800), dark: false });
        let phone = spec_of(&json!({"screen": "settings-general", "size": "390x844", "theme": "dark"})).unwrap();
        assert_eq!(phone, Spec { scene: "settings-general".into(), size: (390, 844), dark: true });
        for bad in [json!({"screen": "../x"}), json!({"screen": "--snap"}), json!({"screen": ""}), json!({"screen": "Home"}), json!({"size": "12x800"}), json!({"size": "1280"}), json!({"size": "9999x800"}), json!({"theme": "blue"})] {
            assert!(spec_of(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_program_is_looked_up_env_then_beside_the_exe_then_in_the_worktree() {
        let root = moe_tmp::TempPath::dir("moe-snapshot-locate");
        let (env_dir, exe_dir, wt) = (root.join("env"), root.join("app"), root.join("wt"));
        let name = format!("{BIN}{}", std::env::consts::EXE_SUFFIX);
        let wt_bin = wt.join("target/debug").join(&name);
        for d in [wt_bin.parent().unwrap(), &exe_dir, &env_dir] {
            std::fs::create_dir_all(d).unwrap();
        }
        let exe = exe_dir.join("moe");
        // Nothing built: the error names the build and where it looked; nothing runs cargo.
        let err = locate(None, Some(&exe), Some(&wt)).unwrap_err();
        assert!(err.contains("-p moe-rune --bins") && err.contains(&Path::new("target").join("debug").display().to_string()), "{err}");
        std::fs::write(&wt_bin, b"").unwrap();
        assert_eq!(locate(None, Some(&exe), Some(&wt)).unwrap(), wt_bin);
        std::fs::write(exe_dir.join(&name), b"").unwrap();
        assert_eq!(locate(None, Some(&exe), Some(&wt)).unwrap(), exe_dir.join(&name));
        let env_bin = env_dir.join("r");
        std::fs::write(&env_bin, b"").unwrap();
        assert_eq!(locate(Some(env_bin.clone().into()), Some(&exe), Some(&wt)).unwrap(), env_bin);
    }

    #[test]
    fn old_pictures_are_swept_and_only_pngs() {
        let dir = moe_tmp::TempPath::dir("moe-snapshot-sweep");
        let (png, txt) = (dir.join("a.png"), dir.join("a.txt"));
        std::fs::write(&png, b"x").unwrap();
        std::fs::write(&txt, b"x").unwrap();
        sweep(dir.path(), Duration::from_secs(3600));
        assert!(png.exists(), "a fresh picture stays");
        std::thread::sleep(Duration::from_millis(20));
        sweep(dir.path(), Duration::from_millis(1));
        assert!(!png.exists() && txt.exists());
    }

    #[test]
    fn pictures_go_to_the_temp_dir_and_the_answer_carries_the_path() {
        let spec = spec_of(&json!({"screen": "hub"})).unwrap();
        let out = out_path(&spec);
        assert!(out.starts_with(std::env::temp_dir()), "{}", out.display());
        let v: Value = serde_json::from_str(&answer(&spec, &out)).unwrap();
        assert_eq!((v["path"].as_str(), v["screen"].as_str(), v["size"].as_str()), (out.to_str(), Some("hub"), Some("1280x800")));
    }
}
