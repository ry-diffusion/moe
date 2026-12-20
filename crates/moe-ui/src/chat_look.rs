//! The look and the behaviour of a session's transcript (card #734): the numbers of `docs/design/chat-behaviour.md` and the small pure
//! rules the rows share (when a message of yours is cut, what a tool line names, the date under a message). The rows themselves are in
//! `items`, `tools`, `ask` and `chat`; they read the numbers from here, so the document and the code cannot drift apart silently.
//!
//! A rollback switch stays until the look is approved (ADR 0108): `MOE_CHAT_LOOK=0` draws the transcript as it was before the card.
//!
//! The look has styles (card #756, ADR 0112): [`Style`] names them and [`Style::look`] is the one place that says what each one changes, as a
//! [`Look`] of numbers and colours the rows read. "Claude" is the look of card #734 unchanged; "Antigravity" is the proposal of card
//! #770 (`design/propostas/antigravity.figcraft`, frame "tokens"): rounder, roomier, tool lines as pills. Only the appearance differs;
//! the behaviour of `docs/design/chat-behaviour.md` is the same in every style.

use gpui::{BoxShadow, Hsla, point, px};

use crate::scale::LEAD_BASE;
use crate::theme::{Pal, c, z};

/// Environment switch that goes back to the transcript of before card #734 (avatars included). It leaves in a later card.
pub const ROLLBACK_ENV: &str = "MOE_CHAT_LOOK";

/// The new look is on unless the rollback variable says `0` (or `off`/`false`).
pub fn enabled(env: Option<&str>) -> bool {
    !matches!(env.map(str::trim), Some("0" | "off" | "false"))
}

/// A style of the chat's look (card #756), picked in Settings › General › Appearance and saved as `chat_style`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Style {
    /// The look of card #734, as approved.
    #[default]
    Claude,
    /// The proposal of card #770: rounder corners, more room, tool lines as pills.
    Antigravity,
}

impl Style {
    pub const ALL: [Style; 2] = [Style::Claude, Style::Antigravity];

    /// The saved value.
    pub fn code(self) -> &'static str {
        match self {
            Style::Claude => "claude",
            Style::Antigravity => "antigravity",
        }
    }

    /// The style a saved value names. A value that is absent, empty or not one this build knows is the default: a settings file
    /// from another build never fails to load.
    pub fn from_setting(saved: Option<&str>) -> Self {
        let saved = saved.map(str::trim);
        Self::ALL.into_iter().find(|s| saved == Some(s.code())).unwrap_or_default()
    }

    /// What is saved for this style: nothing for the default, so a settings file that never left it stays byte for byte as before.
    pub fn to_setting(self) -> Option<String> {
        (self != Self::default()).then(|| self.code().to_string())
    }

    /// The numbers and colours of this style. This is the one switch point: a new style is one more arm here.
    pub fn look(self) -> Look {
        match self {
            Style::Claude => Look::CLAUDE,
            Style::Antigravity => Look::ANTIGRAVITY,
        }
    }
}

/// A line of tools drawn as a pill: its height, its side padding, its text size and the opacity of the text colour that fills it
/// (dark, light).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pill {
    pub h: f32,
    pub px: f32,
    pub txt: f32,
    pub fill: (f32, f32),
}

/// A list drawn as a card with a thin outline (the steps of an open tool group, the plan) instead of under a rule at its left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub radius: f32,
    pub pad: f32,
}

/// The shadow under the composer: its drop, its blur (design units) and the opacity of black (dark, light).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub y: f32,
    pub blur: f32,
    pub alpha: (f32, f32),
}

/// The colours of one theme of a style, as `0xRRGGBB`. `status` is the accent and the done, failed and needs-you colours; `None`
/// keeps the palette's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    /// The chat's background.
    pub bg: u32,
    /// Your message, the cards and the question.
    pub surface: u32,
    /// The composer.
    pub raised: u32,
    pub text: u32,
    /// Tool lines, dates, descriptions; also what the palette calls `subtle`.
    pub secondary: u32,
    pub status: Option<[u32; 4]>,
    /// Opacity of the text colour on a hovered row and on a picked one.
    pub quiet: f32,
    pub selected: f32,
}

/// Everything a style changes in the chat, in design units (`z()` makes points of them). The rows read a `Look`, never a style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Space between rows of the transcript.
    pub row_gap: f32,
    /// Size and line of the answer's text and of a message of yours.
    pub txt: f32,
    pub lead: f32,
    /// A message of yours: corner and padding.
    pub bubble_radius: f32,
    pub bubble_px: f32,
    pub bubble_py: f32,
    /// The line of a group of tools: a pill, or plain words.
    pub tool_pill: Option<Pill>,
    /// The steps of an open group and the open plan: a card, or a rule at the left.
    pub steps_card: Option<Card>,
    pub plan_card: Option<Card>,
    /// Corner of a thumbnail on a tool line.
    pub thumb_radius: f32,
    /// The question form: corner, side padding, an option's corner, the space between options and the corner of an option's key.
    pub ask_radius: f32,
    pub ask_pad: f32,
    pub ask_option_radius: f32,
    pub ask_option_gap: f32,
    pub ask_key_radius: f32,
    /// The chat's buttons (the form's Skip and Send, an error's retry and copy, a waiting message's controls) are pills.
    pub pill_buttons: bool,
    /// Side of a round icon button of a row (an error's retry and copy).
    pub icon_button: f32,
    /// The composer's box: corner, how far it reaches past the reading column on each side, and its shadow (`None`: the palette's).
    pub composer_radius: f32,
    pub composer_out: f32,
    pub composer_shadow: Option<Shadow>,
    /// The colours (dark, light); `None` is the palette of the theme, untouched.
    pub tones: Option<(Tones, Tones)>,
}

impl Look {
    /// Card #734 as it is: every number here is the one the rows had before styles existed.
    pub const CLAUDE: Look = Look {
        row_gap: crate::scale::ROW_GAP,
        txt: crate::scale::TXT_BASE,
        lead: LEAD_BASE,
        bubble_radius: crate::scale::RAD_LG,
        bubble_px: crate::scale::SP_4,
        bubble_py: crate::scale::SP_3,
        tool_pill: None,
        steps_card: None,
        plan_card: None,
        thumb_radius: crate::scale::SP_1,
        ask_radius: crate::scale::RAD_LG,
        ask_pad: crate::scale::SP_4,
        ask_option_radius: crate::scale::RAD_MD,
        ask_option_gap: 2.,
        ask_key_radius: crate::scale::RAD_SM,
        pill_buttons: false,
        icon_button: crate::scale::SP_5,
        composer_radius: crate::scale::RAD_LG,
        composer_out: 0.,
        composer_shadow: None,
        tones: None,
    };

    /// The proposal of card #770, frame "tokens": points divided by 1.2. None of it was measured on a reference; the frame marks
    /// every row "não medido". Two departures from the frame, both for ADR 0111 (text keeps 4.5:1 on every surface): `color.text_muted`
    /// is not used (the secondary colour stands in for it), and the light theme keeps the palette's accent and status colours.
    pub const ANTIGRAVITY: Look = Look {
        row_gap: 15.,
        txt: 16.4 / 1.2,
        lead: 24.25 / 1.2,
        bubble_radius: 22. / 1.2,
        bubble_px: 22. / 1.2,
        bubble_py: 12.5,
        tool_pill: Some(Pill { h: 34. / 1.2, px: 14. / 1.2, txt: 15.3 / 1.2, fill: (0.06, 0.05) }),
        steps_card: Some(Card { radius: 16. / 1.2, pad: 16. / 1.2 }),
        plan_card: Some(Card { radius: 15., pad: 16. / 1.2 }),
        thumb_radius: 8. / 1.2,
        ask_radius: 20. / 1.2,
        ask_pad: 15.,
        ask_option_radius: 10.,
        ask_option_gap: 4. / 1.2,
        ask_key_radius: 7. / 1.2,
        pill_buttons: true,
        icon_button: 25.,
        composer_radius: 20.,
        composer_out: 19. / 1.2,
        composer_shadow: Some(Shadow { y: 8. / 1.2, blur: 20., alpha: (0.28, 0.10) }),
        tones: Some((
            Tones { bg: 0x161616, surface: 0x202020, raised: 0x262626, text: 0xF5F5F5, secondary: 0x9B9B9B, status: Some([0x6293EA, 0x5EBE6F, 0xE26A60, 0xDCA23E]), quiet: 0.06, selected: 0.10 },
            Tones { bg: 0xFAFAFA, surface: 0xF0F0F0, raised: 0xFFFFFF, text: 0x1A1A1A, secondary: 0x6B6B6B, status: None, quiet: 0.05, selected: 0.09 },
        )),
    };

    fn tones_for(&self, dark: bool) -> Option<Tones> {
        self.tones.map(|(d, l)| if dark { d } else { l })
    }

    /// The palette the chat column draws with: the theme's own, with this style's colours over it. Everything outside the chat
    /// (the sidebar, the title bar, the panels) keeps the theme's palette.
    pub fn pal(&self, base: Pal) -> Pal {
        let Some(t) = self.tones_for(base.dark) else { return base };
        let text = c(t.text);
        let [acc, green, red, amber] = t.status.map_or([base.acc, base.green, base.red, base.amber], |s| s.map(c));
        Pal {
            content: c(t.bg),
            card: c(t.surface),
            text,
            muted: c(t.secondary),
            subtle: c(t.secondary),
            hover: text.opacity(t.quiet),
            fill: text.opacity(t.selected),
            sel: text.opacity(base.sel.a),
            border: text.opacity(0.10),
            line: text.opacity(0.10),
            code_bg: text.opacity(0.07),
            acc,
            green,
            red,
            amber,
            ..base
        }
    }

    /// The composer's surface: this style's raised colour, else the palette's card.
    pub fn composer_bg(&self, p: &Pal) -> Hsla {
        self.tones_for(p.dark).map_or(p.card, |t| c(t.raised))
    }

    /// The composer's shadow: this style's, else the palette's.
    pub fn composer_shadow(&self, p: &Pal) -> Vec<BoxShadow> {
        match self.composer_shadow {
            None => p.card_shadow(),
            Some(s) => vec![BoxShadow { color: c(0x000000).opacity(if p.dark { s.alpha.0 } else { s.alpha.1 }), offset: point(px(0.), z(s.y)), blur_radius: z(s.blur), spread_radius: px(0.), inset: false }],
        }
    }

    /// Height of the visible part of a cut message and of the fade over its last lines: [`CUT_LINES`] and two of this style's lines.
    pub fn cut_h(&self) -> f32 {
        CUT_LINES * self.lead
    }

    pub fn cut_fade(&self) -> f32 {
        2. * self.lead
    }
}

/// Widest a message of yours grows, in design units: two thirds of the reading column ([`crate::chat::COLUMN`]).
pub const USER_MAX_W: f32 = 512.;
/// Lines of a message of yours that stay visible while it is cut.
pub const CUT_LINES: f32 = 9.5;
/// Height of the visible part of a cut message, in design units.
pub const CUT_H: f32 = CUT_LINES * LEAD_BASE;
/// A message is cut only when it is at least this many lines longer than [`CUT_LINES`]: "Show more" never hides a line or two.
pub const CUT_SLACK: f32 = 2.5;
/// Height of the fade over the last visible lines of a cut message.
pub const CUT_FADE: f32 = 2. * LEAD_BASE;
/// Characters that fit one line of a message of yours at [`USER_MAX_W`] (an average; the cut is decided without measuring).
pub const CHARS_PER_LINE: usize = 64;

/// Height of a picture's thumbnail at the right of a tool line (the line's own height), and its widest.
pub const THUMB_H: f32 = LEAD_BASE;
pub const THUMB_MAX_W: f32 = 40.;
/// Most thumbnails one tool line shows; the rest is a "+N".
pub const THUMB_MAX: usize = 4;

/// Height of an option row of the question form, and the most rows it shows before they scroll inside the form.
pub const ASK_ROW_H: f32 = crate::scale::ROW_LIST;
pub const ASK_ROWS_MAX: f32 = 6.5;
/// The composer with what is pinned over it (a question, an approval) never takes more than this share of the chat column's height;
/// past it the pinned card scrolls inside, and the box and the chin stay whole.
pub const COMPOSER_MAX_SHARE: f32 = 0.85;

/// Where the plugins' status band (chips, numbers, buttons) is drawn. Card #734 took it out of the transcript column; card #732
/// decides its final home, and this is the one place to change for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusPlace {
    /// Between the transcript and the composer (the look of before).
    OverComposer,
    /// Under the composer's chin.
    ComposerFoot,
    /// Taken apart (card #732): the numbers (mode, cost, time) sit in the composer's chin beside the model, the actions are a
    /// menu in the title bar, and only a notice, when there is one, is a quiet line under the chin.
    Chin,
}

/// Where the plugins' status band goes in the new look.
pub const PLUGIN_STATUS: StatusPlace = StatusPlace::Chin;

/// Where the plugins' status band goes: [`PLUGIN_STATUS`] in the new look, over the composer in the look of before.
pub fn status_place(look: bool) -> StatusPlace {
    if look { PLUGIN_STATUS } else { StatusPlace::OverComposer }
}

/// How many lines `text` takes in a bubble [`USER_MAX_W`] wide, counted without measuring: each line of the text wraps every
/// [`CHARS_PER_LINE`] characters, an empty line counts as one.
pub fn estimated_lines(text: &str) -> usize {
    text.lines().map(|l| l.chars().count().div_ceil(CHARS_PER_LINE).max(1)).sum()
}

/// Whether a message of yours is long enough to be cut with "Show more".
pub fn is_long(text: &str) -> bool {
    estimated_lines(text) as f32 > CUT_LINES + CUT_SLACK
}

/// The file name a tool title ends with ("Read docs/a/h.png" → "h.png"; "Read a.rs (1-40)" → "a.rs"), or `None` when the title has no subject.
pub fn file_name_of(title: &str) -> Option<String> {
    let subject = title.split_once(' ').map(|(_, r)| r.trim())?;
    // A line range or a note after the path is not part of the name.
    let path = subject.split(" (").next().unwrap_or(subject).trim();
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The date under a message: the hour when it was written today, else the day and the month's short name ("5 dez"), with the year
/// when it is not this one. `months` is the twelve short names, in order. Times are civil (already in the reader's zone).
pub fn message_date(at: (i16, i8, i8, i8, i8), today: (i16, i8, i8), months: &[&str]) -> String {
    let (y, m, d, h, min) = at;
    if (y, m, d) == today {
        return format!("{h:02}:{min:02}");
    }
    let month = usize::try_from(m - 1).ok().and_then(|ix| months.get(ix)).copied().unwrap_or("");
    if y == today.0 { format!("{d} {month}") } else { format!("{d} {month} {y}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_on_unless_the_variable_says_no() {
        assert!(enabled(None));
        assert!(enabled(Some("1")));
        for off in ["0", "off", "false", " 0 "] {
            assert!(!enabled(Some(off)), "{off:?}");
        }
    }

    /// Card #756: the three states of the saved style. Absent or not a known value is the default; only the two names are read.
    #[test]
    fn a_saved_style_is_read_leniently() {
        assert_eq!(Style::from_setting(None), Style::Claude, "absent");
        for bad in ["", "Antigravity", "experimental", "true", "1", "moe-classic"] {
            assert_eq!(Style::from_setting(Some(bad)), Style::Claude, "{bad:?} is not a style: the default");
        }
        assert_eq!(Style::from_setting(Some("claude")), Style::Claude);
        assert_eq!(Style::from_setting(Some("antigravity")), Style::Antigravity);
        assert_eq!(Style::from_setting(Some(" antigravity ")), Style::Antigravity);
        assert_eq!(Style::Claude.to_setting(), None, "the default writes nothing");
        for s in Style::ALL {
            assert_eq!(Style::from_setting(s.to_setting().as_deref()), s, "{s:?} survives a save");
        }
    }

    /// Card #756: the default style is the numbers the rows had before styles existed, and leaves the palette alone.
    #[test]
    fn the_default_style_is_the_look_of_before() {
        use crate::scale::{RAD_LG, RAD_MD, RAD_SM, ROW_GAP, SP_1, SP_3, SP_4, TXT_BASE};
        let l = Style::default().look();
        assert_eq!((l.row_gap, l.txt, l.lead), (ROW_GAP, TXT_BASE, LEAD_BASE));
        assert_eq!((l.bubble_radius, l.bubble_px, l.bubble_py), (RAD_LG, SP_4, SP_3));
        assert_eq!((l.ask_radius, l.ask_pad, l.ask_option_radius, l.ask_option_gap, l.ask_key_radius), (RAD_LG, SP_4, RAD_MD, 2., RAD_SM));
        assert_eq!((l.composer_radius, l.composer_out, l.thumb_radius, l.icon_button), (RAD_LG, 0., SP_1, crate::scale::SP_5));
        assert!(!l.pill_buttons && l.tool_pill.is_none() && l.steps_card.is_none() && l.plan_card.is_none() && l.composer_shadow.is_none() && l.tones.is_none());
        assert_eq!((l.cut_h(), l.cut_fade()), (CUT_H, CUT_FADE));
        for dark in [false, true] {
            let p = Pal::new(dark);
            let q = l.pal(p);
            for (name, a, b) in [("content", p.content, q.content), ("card", p.card, q.card), ("text", p.text, q.text), ("muted", p.muted, q.muted), ("subtle", p.subtle, q.subtle), ("hover", p.hover, q.hover), ("fill", p.fill, q.fill), ("sel", p.sel, q.sel), ("border", p.border, q.border), ("line", p.line, q.line), ("acc", p.acc, q.acc), ("red", p.red, q.red), ("amber", p.amber, q.amber), ("green", p.green, q.green), ("code_bg", p.code_bg, q.code_bg), ("shadow", p.shadow, q.shadow), ("chrome", p.chrome, q.chrome), ("bubble", p.bubble(), q.bubble())] {
                assert_eq!(a, b, "{name} (dark {dark})");
            }
            assert_eq!(l.composer_bg(&p), p.card);
            assert_eq!(l.composer_shadow(&p), p.card_shadow());
        }
    }

    fn luminance(c: Hsla) -> f32 {
        let c = gpui::Rgba::from(c);
        let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Card #756: the Antigravity style is rounder and roomier than the default, its colours are the proposal's greys, and every text
    /// and status colour keeps WCAG AA (4.5:1) on its three surfaces in both themes (ADR 0111).
    #[test]
    fn the_antigravity_style_is_rounder_roomier_and_keeps_aa() {
        let (a, d) = (Style::Antigravity.look(), Style::Claude.look());
        assert!(a.row_gap > d.row_gap && a.bubble_radius > d.bubble_radius && a.bubble_px > d.bubble_px && a.bubble_py > d.bubble_py);
        assert!(a.ask_radius > d.ask_radius && a.composer_radius > d.composer_radius && a.thumb_radius > d.thumb_radius && a.composer_out > 0.);
        assert!(a.tool_pill.is_some() && a.steps_card.is_some() && a.plan_card.is_some());
        for dark in [false, true] {
            let base = Pal::new(dark);
            let p = a.pal(base);
            assert_ne!(p.card, base.card, "its own surface (dark {dark})");
            assert_eq!((p.chrome, p.dark, p.glass), (base.chrome, base.dark, base.glass), "what is not the chat's stays");
            // The chat, the cards, your message's bubble (`Pal::bubble`, the theme's own grey in the light theme) and the composer.
            for surface in [p.content, p.card, p.bubble(), a.composer_bg(&p)] {
                assert_eq!(surface.a, 1., "surfaces are opaque");
                for (name, ink) in [("text", p.text), ("muted", p.muted), ("subtle", p.subtle), ("acc", p.acc), ("green", p.green), ("red", p.red), ("amber", p.amber)] {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{name} on {surface:?} (dark {dark}) is {ratio:.2}:1");
                }
            }
            assert!(a.composer_shadow(&p)[0].blur_radius > p.card_shadow()[0].blur_radius, "only what floats has a shadow, and a soft one");
        }
        assert!((a.cut_h() - CUT_LINES * a.lead).abs() < f32::EPSILON, "the cut is still nine and a half lines of the style's own line");
    }

    #[test]
    fn a_short_message_is_whole_and_a_long_one_is_cut() {
        assert!(!is_long("one line"));
        assert!(!is_long(&"line\n".repeat(12)), "twelve lines are within the slack: no button to show two more");
        assert!(is_long(&"line\n".repeat(13)));
        // One paragraph that wraps many times is long too.
        assert!(is_long(&"word ".repeat(200)));
        assert_eq!(estimated_lines("a\n\nb"), 3, "an empty line counts");
        assert_eq!(estimated_lines(&"x".repeat(CHARS_PER_LINE + 1)), 2);
    }

    #[test]
    fn the_cut_shows_nine_and_a_half_lines() {
        assert_eq!(CUT_H, 199.5);
        assert_eq!(USER_MAX_W / crate::chat::COLUMN, 2. / 3.);
    }

    #[test]
    fn a_tool_title_gives_its_file_name() {
        assert_eq!(file_name_of("Read docs/shots/h.png").as_deref(), Some("h.png"));
        assert_eq!(file_name_of("Read a.rs (1-40)").as_deref(), Some("a.rs"));
        assert_eq!(file_name_of("Write proj-a\\out\\b.txt").as_deref(), Some("b.txt"));
        assert_eq!(file_name_of("Read"), None);
        assert_eq!(file_name_of("Read  "), None);
    }

    #[test]
    fn the_date_is_the_hour_today_and_the_day_before() {
        let months = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
        assert_eq!(message_date((2026, 12, 5, 9, 7), (2026, 12, 5), &months), "09:07");
        assert_eq!(message_date((2026, 12, 5, 9, 7), (2026, 12, 19), &months), "5 dez");
        assert_eq!(message_date((2025, 3, 31, 9, 7), (2026, 12, 19), &months), "31 mar 2025");
        assert_eq!(message_date((2026, 13, 1, 0, 0), (2026, 12, 19), &months), "1 ", "an impossible month draws no name and does not panic");
    }
}
