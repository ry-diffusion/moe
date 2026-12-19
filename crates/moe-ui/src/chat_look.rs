//! The look and the behaviour of a session's transcript (card #734): the numbers of `docs/design/chat-behaviour.md` and the small pure
//! rules the rows share (when a message of yours is cut, what a tool line names, the date under a message). The rows themselves are in
//! `items`, `tools`, `ask` and `chat`; they read the numbers from here, so the document and the code cannot drift apart silently.
//!
//! A rollback switch stays until the look is approved (ADR 0108): `MOE_CHAT_LOOK=0` draws the transcript as it was before the card.

use crate::scale::LEAD_BASE;

/// Environment switch that goes back to the transcript of before card #734 (avatars included). It leaves in a later card.
pub const ROLLBACK_ENV: &str = "MOE_CHAT_LOOK";

/// The new look is on unless the rollback variable says `0` (or `off`/`false`).
pub fn enabled(env: Option<&str>) -> bool {
    !matches!(env.map(str::trim), Some("0" | "off" | "false"))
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
