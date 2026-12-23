//! Card #816: Moe draws its own picture. A view is laid out and painted by gpui in an offscreen window of gpui's test platform, and the
//! frame is read back from the headless renderer (Metal on macOS, wgpu on Linux) into a PNG. No screen capture, no window on screen, no
//! focus taken, no Screen Recording permission: nothing here asks the system for pixels it did not draw itself.
//!
//! [`snapshot`] is the helper the UI cards use for their before/after pictures (always with fictitious data), and the `moe-snapshot`
//! tool renders its scenes through it. Only under `cfg(test)` or the `snapshot` feature: gpui's `test-support` (which the offscreen
//! window needs) changes the executor, so the app and the daemon never build this.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AssetSource, Entity, HeadlessAppContext, Render, SharedString, Window, px, size};

/// The light or the dark theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Theme {
    /// The appearance value `theme::apply_theme_with` takes.
    pub fn appearance(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "light" | "claro" => Some(Theme::Light),
            "dark" | "escuro" => Some(Theme::Dark),
            _ => None,
        }
    }
}

/// What to draw around the view: the window's logical size, the scale (device pixels per logical pixel) and the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    /// Device pixels per logical pixel: 1 or 2.
    pub scale: u32,
    pub theme: Theme,
}

impl Default for Frame {
    /// 1400x900 at 1x, light: the card's default.
    fn default() -> Self {
        Self { width: 1400, height: 900, scale: 1, theme: Theme::Light }
    }
}

/// A rendered frame: RGBA8, `width * height * 4` bytes, rows top to bottom.
#[derive(Clone, Debug)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Shot {
    /// How many distinct colours the picture has (capped at `cap`). A blank or failed render has one.
    pub fn distinct_colors(&self, cap: usize) -> usize {
        let mut seen = std::collections::HashSet::new();
        for px in self.rgba.as_chunks::<4>().0 {
            seen.insert(*px);
            if seen.len() >= cap {
                break;
            }
        }
        seen.len()
    }

    /// The share of pixels (0..1) that differ from the top-left one: the picture is not one flat fill.
    pub fn drawn_share(&self) -> f32 {
        let Some(first) = self.rgba.as_chunks::<4>().0.first() else { return 0. };
        let total = self.rgba.len() / 4;
        if total == 0 {
            return 0.;
        }
        let differ = self.rgba.as_chunks::<4>().0.iter().filter(|p| *p != first).count();
        differ as f32 / total as f32
    }

    /// The picture as a PNG file.
    pub fn png(&self) -> Result<Vec<u8>, SnapshotError> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.width, self.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            let mut w = enc.write_header().map_err(|e| SnapshotError::Encode(e.to_string()))?;
            w.write_image_data(&self.rgba).map_err(|e| SnapshotError::Encode(e.to_string()))?;
        }
        Ok(out)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    #[error("no headless renderer on this platform or GPU: {0}")]
    NoRenderer(String),
    #[error("the offscreen window did not open: {0}")]
    Window(String),
    #[error("the frame could not be read back: {0}")]
    Readback(String),
    #[error("the PNG could not be encoded: {0}")]
    Encode(String),
    #[error("size {0}x{1} is out of range (16..=4096 each, scale 1 or 2)")]
    Size(u32, u32),
}

/// Moe's own images (Phosphor icons, the agents' marks, the spinner, the mark), read from the repository's `assets/` folder the binary was
/// built from (a cross build names it in `MOE_ASSETS_DIR`: it was compiled from a copy elsewhere), with gpui-kit's icons behind them. The desktop embeds the same files (`crates/moe/src/assets.rs`); a missing file draws
/// no icon instead of failing the picture.
pub struct SnapshotAssets {
    root: PathBuf,
    kit: gpui::assets::Assets,
}

impl Default for SnapshotAssets {
    fn default() -> Self {
        let root = option_env!("MOE_ASSETS_DIR").map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"), PathBuf::from);
        Self { root, kit: gpui::assets::Assets::new("") }
    }
}

impl SnapshotAssets {
    fn file_of(&self, path: &str) -> Option<PathBuf> {
        if path.contains("..") {
            return None;
        }
        let rel = if let Some(rest) = path.strip_prefix("phosphor/") {
            format!("icons/phosphor/{rest}")
        } else if let Some(rest) = path.strip_prefix("isp/") {
            format!("ispinner/{rest}")
        } else if path == "moe/mark.png" {
            "moe-mark.png".to_string()
        } else if path.starts_with("agents/") {
            path.to_string()
        } else {
            return None;
        };
        Some(self.root.join(rel))
    }
}

impl AssetSource for SnapshotAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if path.contains("..") {
            return Ok(None);
        }
        if let Some(file) = self.file_of(path) {
            return Ok(std::fs::read(&file).ok().map(Cow::Owned));
        }
        self.kit.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        self.kit.list(path)
    }
}

/// Moe's font, the same files the desktop and the web load.
const FONTS: [&[u8]; 4] = [
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf"),
];

fn text_system() -> Arc<dyn gpui::PlatformTextSystem> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(gpui_apple::AppleTextSystem::new())
    }
    #[cfg(target_os = "linux")]
    {
        Arc::new(gpui_wgpu::CosmicTextSystem::new("Atkinson Hyperlegible Next"))
    }
}

/// A headless app ready to draw Moe: real text shaping, the GPU renderer, Moe's fonts and images, gpui-component, reduced motion (so a
/// picture never catches an animation halfway).
pub fn context() -> Result<HeadlessAppContext, SnapshotError> {
    // Fail early with a clear reason when the GPU has no offscreen renderer (a VM without Metal, a Linux box without a GPU adapter).
    match gpui::platform::current_headless_renderer() {
        Ok(Some(_)) => {}
        Ok(None) => return Err(SnapshotError::NoRenderer("none for this platform".into())),
        Err(e) => return Err(SnapshotError::NoRenderer(e.to_string())),
    }
    let mut cx = HeadlessAppContext::with_platform(text_system(), Arc::new(SnapshotAssets::default()), gpui::platform::current_headless_renderer);
    cx.update(|cx| {
        gpui::component::init(cx);
        crate::motion::Motion::set_reduce(cx, true);
        if let Err(e) = cx.text_system().add_fonts(FONTS.iter().map(|f| Cow::Borrowed(*f)).collect()) {
            tracing::warn!(error = %e, "snapshot: Moe's fonts not loaded; the system font draws");
        }
    });
    Ok(cx)
}

/// Opens an offscreen window of `frame`'s size in `cx`, applies the theme, builds the root with `build` and lets it settle.
pub fn open<V: Render + 'static>(
    cx: &mut HeadlessAppContext,
    frame: Frame,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<gpui::WindowHandle<V>, SnapshotError> {
    if !(16..=4096).contains(&frame.width) || !(16..=4096).contains(&frame.height) || !matches!(frame.scale, 1 | 2) {
        return Err(SnapshotError::Size(frame.width, frame.height));
    }
    let appearance = frame.theme.appearance();
    let handle = cx
        .open_window(size(px(frame.width as f32), px(frame.height as f32)), move |window, cx| {
            crate::theme::apply_theme_with(Some(appearance), Some(window), cx);
            build(window, cx)
        })
        .map_err(|e| SnapshotError::Window(e.to_string()))?;
    cx.simulate_window_scale_factor_change(handle.into(), frame.scale as f32);
    settle(cx, handle.into());
    Ok(handle)
}

/// Draws a few frames and runs what they scheduled (pages asked of a scripted client, images decoding), so the picture is the settled one.
/// The test platform's clock only moves when told to, and every entrance (a fade, a spring) is timed by it: each round moves it past
/// the longest one, or the picture would catch the frame at opacity 0.
pub fn settle(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle) {
    for _ in 0..4 {
        cx.run_until_parked();
        let _ = cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx));
        cx.advance_clock(std::time::Duration::from_secs(2));
    }
    // Decodes run on real background threads: give them a moment, then draw what they produced.
    cx.allow_parking();
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        cx.run_until_parked();
    }
    cx.forbid_parking();
    cx.advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    let _ = cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx));
}

/// Reads the window's current frame back from the renderer.
pub fn capture(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle) -> Result<Shot, SnapshotError> {
    let _ = cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx));
    let img = cx.capture_screenshot(window).map_err(|e| SnapshotError::Readback(e.to_string()))?;
    let (width, height) = img.dimensions();
    Ok(Shot { width, height, rgba: img.into_raw() })
}

/// The helper for UI tests (card #816): `view` drawn offscreen in `frame`, returned as a [`Shot`] (`.png()` for the file). Use only
/// fictitious data (Empresa, Pessoal, Loja, proj-a, "EU", example.com): the picture may be attached to a card.
pub fn snapshot<V: Render + 'static>(frame: Frame, build: impl FnOnce(&mut Window, &mut App) -> Entity<V>) -> Result<Shot, SnapshotError> {
    let mut cx = context()?;
    let handle = open(&mut cx, frame, build)?;
    capture(&mut cx, handle.into())
}

/// Where pictures go: a folder under the system temp dir, outside any repository (never committed).
pub fn out_dir() -> PathBuf {
    std::env::temp_dir().join("moe-snapshots")
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext as _, Context, IntoElement, ParentElement as _, Styled as _, div};

    use super::*;

    struct Card;

    impl Render for Card {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = crate::theme::Pal::of(cx);
            div().size_full().bg(p.content).text_color(p.text).p_4().child(div().p_4().bg(p.chrome).rounded_md().child("Empresa · proj-a · EU"))
        }
    }

    /// The helper draws a view offscreen at the asked size, with text and fills on it, in both themes, and the PNG decodes back.
    #[test]
    fn snapshot_draws_a_view_offscreen_at_the_asked_size() {
        let mut flat = vec![];
        for theme in [Theme::Light, Theme::Dark] {
            let frame = Frame { width: 320, height: 200, scale: 1, theme };
            let shot = snapshot(frame, |_, cx| cx.new(|_| Card)).expect("offscreen render");
            assert_eq!((shot.width, shot.height), (320, 200), "{theme:?}");
            assert_eq!(shot.rgba.len(), 320 * 200 * 4);
            assert!(shot.distinct_colors(64) > 8, "{theme:?}: text and fills, not one colour");
            let png = shot.png().expect("png");
            let dec = ::png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("decodes");
            assert_eq!((dec.info().width, dec.info().height), (320, 200));
            flat.push(shot.rgba[..4].to_vec());
        }
        assert_ne!(flat[0], flat[1], "light and dark differ");
    }

    #[test]
    fn scale_two_doubles_the_pixels_and_sizes_are_checked() {
        let shot = snapshot(Frame { width: 100, height: 60, scale: 2, theme: Theme::Light }, |_, cx| cx.new(|_| Card)).expect("render");
        assert_eq!((shot.width, shot.height), (200, 120));
        let err = snapshot(Frame { width: 5, height: 60, ..Frame::default() }, |_, cx| cx.new(|_| Card)).unwrap_err();
        assert!(matches!(err, SnapshotError::Size(5, 60)));
    }

    #[test]
    fn assets_map_moes_own_paths_and_refuse_dot_dot() {
        let a = SnapshotAssets::default();
        assert!(a.load(moe_core::ph!("x")).unwrap().is_some(), "a Phosphor icon");
        assert!(a.load("agents/claude.svg").unwrap().is_some());
        assert!(a.load("phosphor/../../Cargo.toml").unwrap().is_none());
    }
}
