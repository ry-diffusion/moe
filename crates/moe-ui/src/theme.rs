//! Moe’s workspace palette and shared scale for native controls.

use gpui::{App, BoxShadow, Hsla, Window, point, px, rgb};
use gpui::component::{ActiveTheme, Theme};

pub use crate::scale::*;

/// Workspace zoom, shared by the chat, sidebar, and native panels.
pub const ZOOM: f32 = 1.2;

/// Scales workspace spacing and type consistently.
pub fn z(v: f32) -> gpui::Pixels {
    gpui::px(v * ZOOM)
}

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// `chrome` is the surface shared by the sidebar, title bar, and panel headers.
#[derive(Clone, Copy, PartialEq)]
pub struct Pal {
    pub chrome: Hsla,
    pub content: Hsla,
    pub card: Hsla,
    pub hover: Hsla,
    pub fill: Hsla,
    pub sel: Hsla,
    pub border: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub subtle: Hsla,
    pub acc: Hsla,
    pub red: Hsla,
    pub amber: Hsla,
    pub green: Hsla,
    pub code_bg: Hsla,
    pub shadow: Hsla,
    pub dark: bool,
    /// The window draws over the blurred desktop (card #732): the sidebar and its part of the title bar take the translucent
    /// [`Pal::rail`]. Off on Windows and Linux, and on macOS under "Reduce transparency".
    pub glass: bool,
}

/// Whether the window is glass (card #732). The shell sets it from the platform and the accessibility setting; unset, it is the
/// platform's default (macOS only).
pub struct Glass(bool);

impl gpui::Global for Glass {}

impl Glass {
    /// The platform's default: only macOS has the blurred window material.
    pub const DEFAULT: bool = cfg!(target_os = "macos");

    pub fn on(cx: &App) -> bool {
        cx.try_global::<Glass>().map_or(Self::DEFAULT, |g| g.0)
    }

    pub fn set(cx: &mut App, on: bool) {
        cx.set_global(Glass(on));
    }
}

/// Opacity of the sidebar's fill over the blurred window. The measured sidebar paints almost its solid grey (the reference
/// surface is within a step of the `chrome` token on any desktop), so the fill is nearly opaque and the desktop only tints it:
/// at 0.78 a bright wallpaper turned the dark sidebar into a mid grey. The exact reference opacity is UNVERIFIED.
pub fn glass_alpha(dark: bool) -> f32 {
    if dark { 0.94 } else { 0.96 }
}

/// The image viewer's colours (card #738). The viewer is dark in both themes (a picture reads best on black), so these do not follow
/// `Pal::dark`: black and white at fixed opacities, named here so the viewer has no colour of its own (ADR 0111).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightboxPal {
    /// The scrim over the whole window, under the picture.
    pub scrim: Hsla,
    /// The shade at the top and bottom edges, under the chrome (a gradient from this to clear).
    pub shade: Hsla,
    /// The opaque backing a neighbour is faded over.
    pub peek_backing: Hsla,
    /// How much of a neighbour shows over its backing (it is darkened by the rest).
    pub peek_opacity: f32,
    /// A round chrome button: fill, ring and fill under the pointer.
    pub button: Hsla,
    pub button_ring: Hsla,
    pub button_hover: Hsla,
    /// Text and icons over the scrim, and an arrow that cannot go further.
    pub on_scrim: Hsla,
    pub on_scrim_off: Hsla,
    /// The box that stands in for a picture with no thumbnail yet.
    pub placeholder: Hsla,
}

impl Pal {
    /// The image viewer's colours, the same in both themes.
    pub fn lightbox() -> LightboxPal {
        let (black, white) = (gpui::black(), gpui::white());
        LightboxPal {
            scrim: black.opacity(0.8),
            shade: black.opacity(0.82),
            peek_backing: black,
            peek_opacity: 0.35,
            button: black.opacity(0.6),
            button_ring: white.opacity(0.14),
            button_hover: white.opacity(0.12),
            on_scrim: white.opacity(0.94),
            on_scrim_off: white.opacity(0.3),
            placeholder: white.opacity(0.06),
        }
    }
}

impl Pal {
    /// The neutral greys of the approved design (card #732). The dark values are the frames' own; the light ones are our
    /// estimate, UNVERIFIED (the design has no light frame): the same steps mirrored on a near-white surface.
    /// Every text colour keeps WCAG AA (4.5:1) on the three surfaces, which is why `subtle` sits so close to `muted`.
    /// Colour stays in small points only: `acc` (a dot, a switch, a link) and the three status colours.
    pub fn new(dark: bool) -> Self {
        let (chrome, content, card, text, muted, subtle, acc, ink) = if dark {
            (0x262626, 0x191919, 0x303030, 0xF0F0F0, 0x9C9C9C, 0x999999, 0x6AABF1, 0xFFFFFF)
        } else {
            (0xEBEBEB, 0xFAFAFA, 0xFFFFFF, 0x1A1A1A, 0x5C5C5C, 0x666666, 0x2A62BC, 0x000000)
        };
        let ink = c(ink);
        let acc = c(acc);
        let text = c(text);
        Pal {
            chrome: c(chrome),
            content: c(content),
            card: c(card),
            hover: ink.opacity(if dark { 0.08 } else { 0.05 }),
            fill: ink.opacity(if dark { 0.10 } else { 0.07 }),
            // A selected row is the text colour over the surface: lighter, never tinted (reference: 16% in the dark theme).
            sel: text.opacity(crate::sidebar_measures::selected_alpha(dark)),
            border: ink.opacity(if dark { 0.12 } else { 0.16 }),
            line: ink.opacity(0.10),
            text,
            muted: c(muted),
            subtle: c(subtle),
            acc,
            red: c(if dark { 0xF0827A } else { 0xB3362D }),
            amber: c(if dark { 0xF0A94A } else { 0x8A5A00 }),
            green: c(if dark { 0x6CC47A } else { 0x2A753E }),
            code_bg: ink.opacity(0.07),
            shadow: c(0x000000).opacity(if dark { 0.36 } else { 0.10 }),
            dark,
            glass: Glass::DEFAULT,
        }
    }

    /// The same palette for a window that is (or is not) glass.
    pub fn with_glass(mut self, on: bool) -> Self {
        self.glass = on;
        self
    }

    pub fn of(cx: &App) -> Self {
        Self::new(cx.theme().mode.is_dark()).with_glass(Glass::on(cx))
    }

    /// The sidebar's surface (and the title bar's part over it): translucent over a glass window, the solid chrome otherwise.
    pub fn rail(self) -> Hsla {
        if self.glass { self.chrome.opacity(glass_alpha(self.dark)) } else { self.chrome }
    }

    /// What the window's root paints behind everything and what the main area paints over it (card #732): the root is the
    /// rail while the sidebar is open (one material behind the sidebar and its part of the title bar, so translucent fills never
    /// stack) and the main surface when it is closed; the main area is always the opaque content.
    pub fn frame_surfaces(self, sidebar_open: bool) -> (Hsla, Hsla) {
        (if sidebar_open { self.rail() } else { self.content }, self.content)
    }

    /// The pill under the selected item of a segmented switch (card #732): lighter than its track in the dark theme, the
    /// white card on the grey track in the light one.
    pub fn pill(self) -> Hsla {
        if self.dark { self.text.opacity(0.20) } else { self.card }
    }

    /// Your message's bubble: the card in the dark theme; in the light one a grey a step under the main area, since a white
    /// bubble on the near-white chat disappeared.
    pub fn bubble(self) -> Hsla {
        if self.dark { self.card } else { c(0xEDEDED) }
    }

    /// Secondary text on a selected row (card #732): `muted` is too faint over the selection's grey, so it is the text
    /// colour, a step quieter.
    pub fn on_sel(self) -> Hsla {
        self.text.opacity(0.8)
    }

    /// Soft background tint of a status colour (pills, badges).
    pub fn tint(&self, c: Hsla) -> Hsla {
        c.opacity(if self.dark { 0.16 } else { 0.12 })
    }

    /// Text/icon colour on an accent-filled button.
    pub fn on_acc(&self) -> Hsla {
        if self.dark { self.content } else { self.card }
    }

    pub fn card_shadow(&self) -> Vec<BoxShadow> {
        vec![
            BoxShadow { color: self.shadow, offset: point(px(0.), px(3.)), blur_radius: px(12.), spread_radius: px(0.), inset: false },
        ]
    }
}

/// Follows the Appearance setting (system, light or dark); Atkinson Hyperlegible Next for text,
/// the best installed mono for code.
/// `appearance` is the saved setting (`"light"`, `"dark"`, anything else follows the system); the
/// shell reads it, so the UI never touches the settings file.
pub fn apply_theme_with(appearance: Option<&str>, window: Option<&mut Window>, cx: &mut App) {
    match appearance {
        Some("light") => Theme::change(gpui::component::ThemeMode::Light, window, cx),
        Some("dark") => Theme::change(gpui::component::ThemeMode::Dark, window, cx),
        _ => Theme::sync_system_appearance(window, cx),
    }
    let p = Pal::of(cx);
    let fonts = cx.text_system().all_font_names();
    let mono = ["Atkinson Hyperlegible Mono", "JetBrains Mono", "SF Mono", "Menlo"].into_iter().find(|m| fonts.iter().any(|f| f == m));
    tracing::debug!(?mono, dark = p.dark, "theme applied");
    Theme::update(cx, |t| {
        t.font_family = "Atkinson Hyperlegible Next".into();
        if let Some(m) = mono {
            t.mono_font_family = m.into();
        }
        t.font_size = z(14.);
        crate::motion::apply_tokens(&mut t.motion, 16. * ZOOM);
        t.radius = z(8.);
        t.radius_lg = z(14.);
        // Code blocks follow light/dark (syntect highlighting).
        t.highlight_theme = if p.dark { gpui::component::highlighter::HighlightTheme::default_dark() } else { gpui::component::highlighter::HighlightTheme::default_light() };
        let button_ink = c(if p.dark { 0x10151C } else { 0xFFFFFF });
        let k = &mut t.colors;
        // A glass window paints nothing behind the frame: the blur is the backdrop.
        k.background = if p.glass { gpui::transparent_black() } else { p.content };
        k.foreground = p.text;
        k.border = p.border;
        k.input = p.border;
        k.muted = p.hover;
        k.muted_foreground = p.muted;
        k.secondary = p.card;
        k.secondary_hover = p.hover;
        k.secondary_foreground = p.text;
        k.accent = p.fill;
        k.accent_foreground = p.text;
        k.primary = p.acc;
        k.primary_hover = p.acc.opacity(0.88);
        k.primary_foreground = button_ink;
        k.button_primary = p.acc;
        k.button_primary_hover = p.acc.opacity(0.88);
        k.button_primary_active = p.acc.opacity(0.78);
        k.button_primary_foreground = button_ink;
        k.title_bar = p.content;
        k.title_bar_border = p.line;
        k.popover = p.card;
        k.popover_foreground = p.text;
        k.success = p.green;
        k.danger = p.red;
        k.warning = p.amber;
        k.info = p.acc;
        k.list_hover = p.hover;
        k.selection = p.acc.opacity(0.30);
        k.ring = p.acc;
        k.sidebar = p.rail();
        k.sidebar_foreground = p.text;
        k.sidebar_border = p.line;
        k.sidebar_accent = p.sel;
        k.sidebar_accent_foreground = p.text;
        k.sidebar_primary = p.acc;
        k.sidebar_primary_foreground = button_ink;
    });
}

/// How long the composer's caret keeps blinking after the last focus, edit or movement (card #776). Past it the caret stays visible and
/// stops notifying: an idle window asks for no frames at all. Any keystroke starts the blink again.
pub const CARET_IDLE: std::time::Duration = std::time::Duration::from_secs(5);

/// Moe's caret policy: the usual 500 ms phases, but only while the user is active. Call after `gpui::component::init`.
pub fn set_caret_policy(cx: &mut App) {
    gpui::component::Theme::global_mut(cx).cursor_blink = gpui::component::input::CursorBlink::default().with_idle_timeout(CARET_IDLE);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb_of(c: Hsla) -> (u8, u8, u8) {
        let c = gpui::Rgba::from(c);
        ((c.r * 255.).round() as u8, (c.g * 255.).round() as u8, (c.b * 255.).round() as u8)
    }

    /// Card #732: the main tokens of both themes are neutral greys; the dark ones are the approved frames' values.
    #[test]
    fn the_surfaces_the_text_and_the_selection_are_neutral_greys_in_both_themes() {
        let d = Pal::new(true);
        assert_eq!(rgb_of(d.chrome), (0x26, 0x26, 0x26), "dark sidebar and title bar");
        assert_eq!(rgb_of(d.content), (0x19, 0x19, 0x19), "dark main area");
        assert_eq!(rgb_of(d.card), (0x30, 0x30, 0x30), "dark menus and cards");
        assert_eq!(rgb_of(d.text), (0xF0, 0xF0, 0xF0), "dark text");
        assert_eq!(rgb_of(d.muted), (0x9C, 0x9C, 0x9C), "dark secondary text");
        for dark in [false, true] {
            let p = Pal::new(dark);
            for (name, c) in [("chrome", p.chrome), ("content", p.content), ("card", p.card), ("text", p.text), ("muted", p.muted), ("subtle", p.subtle), ("sel", p.sel), ("hover", p.hover), ("fill", p.fill), ("border", p.border), ("line", p.line)] {
                let (r, g, b) = rgb_of(c);
                assert!(r == g && g == b, "{name} (dark {dark}) is not a grey: {r:02X}{g:02X}{b:02X}");
            }
            // The text reads on every surface, and the secondary text is between the two.
            let l = |c: Hsla| c.l;
            assert!((l(p.text) - l(p.content)).abs() > 0.7 && (l(p.muted) - l(p.content)).abs() > 0.3, "contrast (dark {dark})");
            assert_ne!(rgb_of(p.chrome), rgb_of(p.content), "the sidebar and the main area are two greys");
            // The selection is the text colour laid over the bar: lighter in the dark theme, darker in the light one, never tinted.
            assert_eq!(rgb_of(p.sel), rgb_of(p.text));
            assert!(p.sel.a > p.hover.a && p.sel.a < 0.3, "a selected row is stronger than a hovered one");
            assert!(p.acc.s > 0.3, "the accent is the one colour");
        }
        // Dark selection over the dark bar is the frame's selected row (#464646), within a step.
        let over = |fg: Hsla, bg: Hsla| { let (f, b) = (f32::from(rgb_of(fg).0), f32::from(rgb_of(bg).0)); (b + (f - b) * fg.a).round() as i32 };
        assert!((over(d.sel, d.chrome) - 0x46).abs() <= 2, "{:02X}", over(d.sel, d.chrome));
    }

    /// Card #732: on a glass window the bar is translucent and the main panel opaque; without glass both are opaque.
    #[test]
    fn the_bar_is_translucent_on_glass_and_the_main_panel_is_always_opaque() {
        for dark in [false, true] {
            let glass = Pal::new(dark).with_glass(true);
            let (root, main) = glass.frame_surfaces(true);
            assert!(root.a < 1. && root.a >= 0.5, "the bar lets the blurred desktop through (dark {dark}): {}", root.a);
            assert_eq!(root.a, glass_alpha(dark));
            assert_eq!(main.a, 1., "the main area is opaque");
            assert_eq!(glass.frame_surfaces(false).0.a, 1., "with the sidebar closed nothing is translucent");
            let solid = Pal::new(dark).with_glass(false);
            let (root, main) = solid.frame_surfaces(true);
            assert_eq!((root.a, main.a), (1., 1.), "the fallback (Windows, Linux, Reduce transparency) is opaque");
            assert_eq!(rgb_of(root), rgb_of(solid.chrome));
        }
        assert_eq!(Glass::DEFAULT, cfg!(target_os = "macos"), "only macOS is glass by default");
    }

    /// A saved Appearance that this build does not know (a theme that was removed, a typo, an empty value) loads the
    /// default, which follows the system, instead of failing (card #732).
    #[gpui::test]
    fn a_saved_appearance_with_a_removed_value_loads_the_default(cx: &mut gpui::TestAppContext) {
        cx.update(gpui::component::init);
        for saved in [Some("warm"), Some("moe-classic"), Some(""), Some("DARK "), None] {
            cx.update(|cx| apply_theme_with(saved, None, cx));
            let (follows, p) = cx.update(|cx| {
                let by_system = cx.theme().mode.is_dark();
                apply_theme_with(None, None, cx);
                (by_system == cx.theme().mode.is_dark(), Pal::of(cx))
            });
            assert!(follows, "{saved:?} is the system's appearance, like no setting at all");
            assert_eq!(p.content.a, 1., "and the palette is whole");
        }
        for (saved, dark) in [("dark", true), ("light", false)] {
            cx.update(|cx| apply_theme_with(Some(saved), None, cx));
            assert_eq!(cx.update(|cx| cx.theme().mode.is_dark()), dark, "the two known values still apply");
        }
    }
}
