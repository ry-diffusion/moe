//! `snapshot_ui` (card #816): Moe draws its own picture instead of anyone capturing the screen.
//!
//! The Host has no gpui (ADR 0050), so it does not draw: it runs the `moe-snapshot` renderer, a separate binary built with gpui's
//! headless renderer, which paints one scene of the real moe-ui screens from fictitious data in an offscreen window and writes a PNG.
//! The Host picks the binary, writes its command line with [`moe_snapshot::scene::Spec`], waits for it (off the actor, on
//! `smol::unblock`, with a time limit) and answers with the PNG's path. The picture goes to a folder under the system temp dir, never
//! into a repository. Nothing here, nor in the renderer, asks the system for screen pixels.
//!
//! `mode: "window"` (the real window, with real project names) is not available yet: it needs gpui's `test-support` in the app, which
//! the user's build never gets. It answers so, and draws nothing.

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

/// The answer to `mode: "window"`.
pub const WINDOW_NOT_YET: &str = "snapshot_ui mode \"window\" is not available yet (ainda não disponível): drawing Moe's real window needs a build this app does not ship. Use mode \"scene\" (the default): the same screens drawn with fictitious data.";

/// The call's arguments, read into a renderer spec. `mode` is `scene` (default) or `window` (refused, see [`WINDOW_NOT_YET`]).
pub fn spec_of(a: &Value) -> Result<Spec, String> {
    match a["mode"].as_str().unwrap_or("scene") {
        "scene" => {}
        "window" => return Err(WINDOW_NOT_YET.into()),
        m => return Err(format!("unknown mode {m:?}: use \"scene\"")),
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
    Ok(spec)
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
pub fn answer(spec: &Spec, path: &Path) -> String {
    json!({
        "path": path.display().to_string(),
        "mode": "scene",
        "screen": spec.screen.to_string(),
        "width": spec.width * spec.scale,
        "height": spec.height * spec.scale,
        "theme": spec.theme.name(),
        "note": "Drawn by Moe itself, offscreen, from fictitious data; no screen was captured. The file is in a temp folder: read it, attach it to a card if useful, never commit it.",
    })
    .to_string()
}

/// `snapshot_ui` for the caller `from` (its session folder is the last place the renderer is looked for).
pub async fn serve(h: &HostHandle, args: &Value, from: Option<u64>) -> Result<String, String> {
    let spec = spec_of(args)?;
    let worktree = h.call_async("mcp_snapshot_cwd", move |host| from.and_then(|f| host.session(f)).map(|s| s.cwd.clone())).await.flatten();
    let bin = locate(std::env::var_os(BIN_ENV), std::env::current_exe().ok().as_deref(), worktree.as_deref())?;
    let out = out_path(&spec);
    let path = smol::unblock(move || run(&bin, &spec, &out)).await?;
    Ok(answer(&spec, &path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_snapshot::scene::SettingsPage;

    #[test]
    fn window_mode_is_not_available_yet_and_scene_is_the_default() {
        assert_eq!(spec_of(&json!({"mode": "window"})).unwrap_err(), WINDOW_NOT_YET);
        assert!(spec_of(&json!({"mode": "screen"})).is_err());
        assert_eq!(spec_of(&json!({})).unwrap(), Spec::default());
        let s = spec_of(&json!({"screen": "ajustes › engines", "size": "1280x800", "theme": "escuro", "scale": 2})).unwrap();
        assert_eq!(s, Spec { screen: Screen::Settings(SettingsPage::Engines), width: 1280, height: 800, scale: 2, theme: Theme::Dark });
        assert_eq!(spec_of(&json!({"width": 1000})).unwrap().width, 1000);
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
    fn pictures_go_to_the_temp_dir_and_the_answer_carries_the_path() {
        let spec = Spec::default();
        let out = out_path(&spec);
        assert!(out.starts_with(std::env::temp_dir().join("moe-snapshots")));
        let v: Value = serde_json::from_str(&answer(&spec, &out)).unwrap();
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
