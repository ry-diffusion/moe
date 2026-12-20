//! `snapshot_ui` (card #816): Moe draws its own picture instead of anyone capturing the screen.
//!
//! The Host has no gpui (ADR 0050), so it does not draw: it runs the `moe-snapshot` renderer, a separate binary built with gpui's
//! headless renderer, which paints one scene of the real moe-ui screens from fictitious data in an offscreen window and writes a PNG.
//! The Host picks the binary, writes its command line with [`moe_snapshot::scene::Spec`], waits for it (off the actor, on
//! `smol::unblock`, with a time limit) and answers with the PNG's path. The picture goes to a folder under the system temp dir, never
//! into a repository. Nothing here, nor in the renderer, asks the system for screen pixels.
//!
//! `mode: "window"` (card #817) draws the state of the user's open window: gpui's readback of a painted frame needs `test-support`, which
//! the app never gets, so the window publishes only its screen, size, scale and theme ([`crate::window_state`]) and the renderer draws that
//! state offscreen, from the same fictitious data. It is refused unless the call says `user_asked: true` (the user asked for it in words).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use moe_snapshot::scene::{Screen, Spec, Theme, parse_size};
use serde_json::{Value, json};

use crate::actor::HostHandle;

/// The environment variable that names the renderer binary, checked first.
pub const BIN_ENV: &str = "MOE_SNAPSHOT_BIN";
/// How the user (or a worker in a Moe worktree) builds the renderer.
pub const BUILD_HINT: &str = "cargo build -p moe-snapshot --features snapshot";
/// The renderer gets this long; a scene takes about a second.
const TIME_LIMIT: Duration = Duration::from_secs(120);

/// The answer to `mode: "window"` without `user_asked: true`.
pub const WINDOW_NEEDS_USER: &str = "snapshot_ui mode \"window\" draws the state of the user's open window and runs only when the user asked for it in words: pass user_asked: true then, otherwise use mode \"scene\" (the default).";

/// The call's arguments, read into a renderer spec. `mode` is `scene` (default) or `window` (needs `user_asked: true`).
pub fn spec_of(a: &Value) -> Result<(Spec, bool), String> {
    spec_with(a, crate::window_state::read)
}

/// [`spec_of`] with the reader of the window's state given: `(spec, is_window)`.
pub fn spec_with(a: &Value, window: impl FnOnce() -> Result<Spec, String>) -> Result<(Spec, bool), String> {
    match a["mode"].as_str().unwrap_or("scene") {
        "scene" => {}
        "window" => {
            if a["user_asked"].as_bool() != Some(true) {
                return Err(WINDOW_NEEDS_USER.into());
            }
            let mut spec = window()?;
            match a["scale"].as_u64() {
                None => {}
                Some(n @ (1 | 2)) => spec.scale = n as u32,
                Some(n) => return Err(format!("scale {n}: use 1 or 2")),
            }
            return Ok((spec, true));
        }
        m => return Err(format!("unknown mode {m:?}: use \"scene\" or \"window\"")),
    }
    let mut spec = Spec::default();
    if let Some(s) = a["screen"].as_str() {
        spec.screen = Screen::parse(s).map_err(|e| e.to_string())?;
    }
    if let Some(s) = a["size"].as_str() {
        (spec.width, spec.height) = parse_size(s).map_err(|e| e.to_string())?;
    }
    match (a["width"].as_u64(), a["height"].as_u64()) {
        (None, None) => {}
        (w, h) => (spec.width, spec.height) = parse_size(&format!("{}x{}", w.unwrap_or(u64::from(spec.width)), h.unwrap_or(u64::from(spec.height)))).map_err(|e| e.to_string())?,
    }
    if let Some(t) = a["theme"].as_str() {
        spec.theme = Theme::parse(t).map_err(|e| e.to_string())?;
    }
    match a["scale"].as_u64() {
        None => {}
        Some(n @ (1 | 2)) => spec.scale = n as u32,
        Some(n) => return Err(format!("scale {n}: use 1 or 2")),
    }
    Ok((spec, false))
}

/// The renderer to run: `MOE_SNAPSHOT_BIN`, else `moe-snapshot` next to this executable (a bundle built with `MOE_BUNDLE_SNAPSHOT=1`), else
/// `<worktree>/target/debug/moe-snapshot` of the calling session. Not found: the error says how to build it (nothing is built here).
pub fn locate(env: Option<OsString>, exe: Option<&Path>, worktree: Option<&Path>) -> Result<PathBuf, String> {
    let name = format!("{}{}", moe_snapshot::BIN, std::env::consts::EXE_SUFFIX);
    let mut tried = vec![];
    let candidates = [
        env.filter(|v| !v.is_empty()).map(PathBuf::from),
        exe.and_then(Path::parent).map(|d| d.join(&name)),
        worktree.map(|w| w.join("target").join("debug").join(&name)),
    ];
    for c in candidates.into_iter().flatten() {
        if c.is_file() {
            return Ok(c);
        }
        tried.push(c.display().to_string());
    }
    Err(format!(
        "the moe-snapshot renderer is not built. Build it in a Moe checkout with `{BUILD_HINT}` (or bundle with MOE_BUNDLE_SNAPSHOT=1, or point {BIN_ENV} at it), then call snapshot_ui again. Looked in: {}",
        if tried.is_empty() { "nowhere (no executable path or session folder)".to_string() } else { tried.join(", ") }
    ))
}

/// Where the picture goes: a folder under the system temp dir (outside any repository), one file per call.
pub fn out_path(spec: &Spec) -> PathBuf {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    std::env::temp_dir().join("moe-snapshots").join(format!("{}-{ms}.png", spec.file_stem()))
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

/// Runs the renderer for `spec`, writing `out`, within the time limit. Blocking: call it off the actor.
pub fn run(bin: &Path, spec: &Spec, out: &Path) -> Result<PathBuf, String> {
    let started = Instant::now();
    let mut child = Command::new(bin)
        .args(spec.to_args())
        .arg("--out")
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", bin.display()))?;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() > TIME_LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                tracing::warn!(bin = %bin.display(), screen = %spec.screen, "snapshot renderer killed after the time limit");
                return Err(format!("the renderer took more than {} s and was stopped", TIME_LIMIT.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(format!("waiting for the renderer: {e}")),
        }
    };
    let mut stderr = String::new();
    if let Some(mut e) = child.stderr.take() {
        use std::io::Read as _;
        let _ = e.read_to_string(&mut stderr);
    }
    if !status.success() {
        tracing::warn!(%status, screen = %spec.screen, "snapshot renderer failed");
        return Err(format!("the renderer failed ({status}): {}", stderr.trim().chars().take(2000).collect::<String>()));
    }
    if !out.is_file() {
        return Err(format!("the renderer exited without writing {}", out.display()));
    }
    tracing::info!(path = %out.display(), screen = %spec.screen, ms = started.elapsed().as_millis() as u64, "snapshot_ui drew a scene");
    Ok(out.to_path_buf())
}

/// The tool's answer for a written picture.
pub fn answer(spec: &Spec, path: &Path, window: bool) -> String {
    json!({
        "path": path.display().to_string(),
        "mode": if window { "window" } else { "scene" },
        "screen": spec.screen.to_string(),
        "width": spec.width * spec.scale,
        "height": spec.height * spec.scale,
        "theme": spec.theme.name(),
        "note": if window {
            "Drawn by Moe itself, offscreen: the screen, size and theme are the open window's, the contents are fictitious data (no real names); no screen was captured. The file is in a temp folder: read it, then delete it; never commit it."
        } else {
            "Drawn by Moe itself, offscreen, from fictitious data; no screen was captured. The file is in a temp folder: read it, attach it to a card if useful, never commit it."
        },
    })
    .to_string()
}

/// `snapshot_ui` for the caller `from` (its session folder is the last place the renderer is looked for).
pub async fn serve(h: &HostHandle, args: &Value, from: Option<u64>) -> Result<String, String> {
    let (spec, window) = spec_of(args)?;
    let worktree = h.call_async("mcp_snapshot_cwd", move |host| from.and_then(|f| host.session(f)).map(|s| s.cwd.clone())).await.flatten();
    let bin = locate(std::env::var_os(BIN_ENV), std::env::current_exe().ok().as_deref(), worktree.as_deref())?;
    let out = out_path(&spec);
    if let Some(dir) = out.parent() {
        sweep(dir, KEEP);
    }
    let path = smol::unblock(move || run(&bin, &spec, &out)).await?;
    Ok(answer(&spec, &path, window))
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_snapshot::scene::SettingsPage;

    #[test]
    fn window_mode_needs_user_asked_and_scene_is_the_default() {
        let open = || Ok(Spec { screen: Screen::Board, width: 1111, height: 777, scale: 2, theme: Theme::Dark, tab: moe_snapshot::scene::Tab::default() });
        let never = || -> Result<Spec, String> { panic!("the window's state is not even read without the user's ask") };
        for a in [json!({"mode": "window"}), json!({"mode": "window", "user_asked": false}), json!({"mode": "window", "user_asked": "true"})] {
            assert_eq!(spec_with(&a, never).unwrap_err(), WINDOW_NEEDS_USER);
        }
        let (s, window) = spec_with(&json!({"mode": "window", "user_asked": true, "screen": "chat", "size": "400x400"}), open).unwrap();
        assert!(window, "the window's own screen and size win over the arguments");
        assert_eq!((s.screen, s.width, s.height, s.scale, s.theme), (Screen::Board, 1111, 777, 2, Theme::Dark));
        assert_eq!(spec_with(&json!({"mode": "window", "user_asked": true, "scale": 1}), open).unwrap().0.scale, 1);
        assert_eq!(spec_with(&json!({"mode": "window", "user_asked": true}), || Err("no window".into())).unwrap_err(), "no window");
        assert!(spec_of(&json!({"mode": "screen"})).is_err());
        assert_eq!(spec_of(&json!({})).unwrap(), (Spec::default(), false));
        let (s, _) = spec_of(&json!({"screen": "ajustes › engines", "size": "1280x800", "theme": "escuro", "scale": 2})).unwrap();
        assert_eq!(s, Spec { screen: Screen::Settings(SettingsPage::Engines), width: 1280, height: 800, scale: 2, theme: Theme::Dark, tab: moe_snapshot::scene::Tab::default() });
        assert_eq!(spec_of(&json!({"width": 1000})).unwrap().0.width, 1000);
        assert!(spec_of(&json!({"scale": 3})).is_err());
        assert!(spec_of(&json!({"screen": "desktop"})).is_err());
    }

    #[test]
    fn the_renderer_is_looked_up_env_then_beside_the_exe_then_in_the_worktree() {
        let root = std::env::temp_dir().join(format!("moe-snapshot-locate-{}", std::process::id()));
        let (env_dir, exe_dir, wt) = (root.join("env"), root.join("app"), root.join("wt"));
        let name = format!("moe-snapshot{}", std::env::consts::EXE_SUFFIX);
        let wt_bin = wt.join("target/debug").join(&name);
        std::fs::create_dir_all(wt_bin.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::create_dir_all(&env_dir).unwrap();
        let exe = exe_dir.join("moe");
        // Nothing built: the error names the build command and where it looked; nothing runs cargo.
        let err = locate(None, Some(&exe), Some(&wt)).unwrap_err();
        assert!(err.contains(BUILD_HINT) && err.contains("target/debug"), "{err}");
        std::fs::write(&wt_bin, b"").unwrap();
        assert_eq!(locate(None, Some(&exe), Some(&wt)).unwrap(), wt_bin);
        std::fs::write(exe_dir.join(&name), b"").unwrap();
        assert_eq!(locate(None, Some(&exe), Some(&wt)).unwrap(), exe_dir.join(&name));
        let env_bin = env_dir.join("r");
        std::fs::write(&env_bin, b"").unwrap();
        assert_eq!(locate(Some(env_bin.clone().into()), Some(&exe), Some(&wt)).unwrap(), env_bin);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn old_pictures_are_swept_and_only_pngs() {
        let dir = std::env::temp_dir().join(format!("moe-snapshot-sweep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (png, txt) = (dir.join("a.png"), dir.join("a.txt"));
        std::fs::write(&png, b"x").unwrap();
        std::fs::write(&txt, b"x").unwrap();
        sweep(&dir, Duration::from_secs(3600));
        assert!(png.exists(), "a fresh picture stays");
        std::thread::sleep(Duration::from_millis(20));
        sweep(&dir, Duration::from_millis(1));
        assert!(!png.exists() && txt.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pictures_go_to_the_temp_dir_and_the_answer_carries_the_path() {
        let spec = Spec::default();
        let out = out_path(&spec);
        assert!(out.starts_with(std::env::temp_dir().join("moe-snapshots")));
        let v: Value = serde_json::from_str(&answer(&spec, &out, false)).unwrap();
        assert_eq!(v["path"], out.display().to_string());
        assert_eq!((v["width"].as_u64(), v["height"].as_u64()), (Some(1400), Some(900)));
    }

    /// A renderer that fails or writes nothing is reported, not taken for a picture.
    #[cfg(unix)]
    #[test]
    fn a_failing_or_silent_renderer_is_an_error() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("moe-snapshot-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = |name: &str, body: &str| {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let out = dir.join("x.png");
        let fail = script("fail", "echo boom >&2; exit 3");
        assert!(run(&fail, &Spec::default(), &out).unwrap_err().contains("boom"));
        let silent = script("silent", "exit 0");
        assert!(run(&silent, &Spec::default(), &out).unwrap_err().contains("without writing"));
        // The renderer gets the spec's own command line and the output path last.
        let ok = script("ok", "for a; do last=$a; done; printf PNG > \"$last\"");
        assert_eq!(run(&ok, &Spec::default(), &out).unwrap(), out);
        let _ = std::fs::remove_dir_all(dir);
    }
}
