//! What the open window tells `snapshot_ui` (card #817): the screen (with the Settings page), the tab, the size, the scale and the theme, nothing else.
//!
//! gpui's readback of a painted frame needs `test-support`, which the user's app never gets, so the window does not hand over pixels: it
//! publishes this small file and the `moe-snapshot` renderer draws the same state offscreen ([`moe_snapshot::scene::Spec`]). The file has
//! no session titles, project names, paths, tokens, keys or settings, and it lives in the temp dir (never a repository). The window writes it
//! when the state changes and removes it when it closes; a file whose process is gone is not used.

use std::path::PathBuf;

use moe_snapshot::scene::{Screen, Spec, Tab, Theme, parse_size};
use serde_json::{Value, json};

/// The variable that moves the state file (tests, and two Moe apps on one machine).
pub const PATH_ENV: &str = "MOE_WINDOW_STATE";

/// Where the window publishes its state.
pub fn path() -> PathBuf {
    std::env::var_os(PATH_ENV).filter(|v| !v.is_empty()).map_or_else(|| std::env::temp_dir().join("moe-window-state.json"), PathBuf::from)
}

/// The state file's text for `spec`, written by process `pid`.
pub fn encode(spec: &Spec, pid: u32) -> String {
    json!({
        "pid": pid,
        "screen": spec.screen.to_string(),
        "size": format!("{}x{}", spec.width, spec.height),
        "scale": spec.scale,
        "theme": spec.theme.name(),
        "tab": spec.tab.name(),
    })
    .to_string()
}

/// Reads a state file's text. Only the four known fields are looked at; anything else in it is ignored.
pub fn decode(text: &str) -> Result<(Spec, u32), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("the window state is unreadable: {e}"))?;
    let screen = Screen::parse(v["screen"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
    let (width, height) = parse_size(v["size"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
    let theme = Theme::parse(v["theme"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
    let scale = match v["scale"].as_u64() {
        Some(1) => 1,
        Some(2) => 2,
        other => return Err(format!("the window state has scale {other:?}")),
    };
    let tab = Tab::parse(v["tab"].as_str().unwrap_or("code")).map_err(|e| e.to_string())?;
    let spec = Spec { screen, width, height, scale, theme, tab };
    Ok((spec, v["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).unwrap_or(0)))
}

/// Publishes `spec` as the window's state. Best effort: a failure is logged, the window carries on.
pub fn publish(spec: &Spec) {
    let p = path();
    if let Err(e) = std::fs::write(&p, encode(spec, std::process::id())) {
        tracing::warn!(error = %e, path = %p.display(), "could not publish the window state");
    }
}

/// Removes the state file (the window closed), only if this process wrote it.
pub fn clear() {
    let p = path();
    if std::fs::read_to_string(&p).ok().and_then(|t| decode(&t).ok()).is_some_and(|(_, pid)| pid == std::process::id()) {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    std::process::Command::new("kill").args(["-0", &pid.to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

#[cfg(not(unix))]
fn alive(_: u32) -> bool {
    true
}

/// The state of the open window, or why there is none.
pub fn read() -> Result<Spec, String> {
    let none = || "no Moe window has published its state: open the Moe app on this machine and try again".to_string();
    let text = std::fs::read_to_string(path()).map_err(|_| none())?;
    let (spec, pid) = decode(&text)?;
    if pid == 0 || !alive(pid) {
        return Err(none());
    }
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_snapshot::scene::SettingsPage;

    #[test]
    fn the_state_round_trips_and_carries_only_the_four_fields() {
        for screen in Screen::all() {
            let spec = Spec { screen, width: 1280, height: 800, scale: 2, theme: Theme::Dark, tab: Tab::Chat };
            let text = encode(&spec, 42);
            assert_eq!(decode(&text).unwrap(), (spec, 42));
            // Sorted: the map's order depends on serde_json's `preserve_order`, which other crates may turn on.
            let mut keys: Vec<String> = serde_json::from_str::<serde_json::Map<String, Value>>(&text).unwrap().keys().cloned().collect();
            keys.sort();
            assert_eq!(keys, ["pid", "scale", "screen", "size", "tab", "theme"], "no title, path, token, key or setting");
        }
        let extra = r#"{"pid":1,"screen":"chat","size":"800x600","scale":1,"theme":"light","token":"secret"}"#;
        assert_eq!(decode(extra).unwrap().0, Spec { screen: Screen::Chat, width: 800, height: 600, scale: 1, theme: Theme::Light, tab: Tab::Code });
        assert_eq!(decode(&encode(&Spec { screen: Screen::Settings(SettingsPage::Bots), ..Spec::default() }, 1)).unwrap().0.screen, Screen::Settings(SettingsPage::Bots));
        assert!(decode("{}").is_err() && decode("nope").is_err());
    }
}
