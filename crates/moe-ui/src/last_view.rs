//! What was on screen when Moe last closed (card #625): the session (by key: ids change on every launch) or the board, and
//! where the chat was scrolled. It is its own setting (`last_view`), written at the moment the screen changes and, debounced,
//! when the reader scrolls, never at quit (the quit path has a 0.5 s budget, #506).

use crate::nav::Screen;

/// Where a chat was scrolled: the transcript item at the top of the viewport and how far into it, plus how many items the
/// transcript had. A transcript that grew since (`items` differs) opens at its end instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMark {
    /// Absolute index of the transcript item at the top of the viewport.
    pub item: usize,
    /// Pixels scrolled into that item.
    pub offset: f32,
    /// Items in the transcript when this was written.
    pub items: usize,
    /// The reader was at the end (following the tail).
    pub follow: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LastView {
    pub screen: Screen,
    pub scroll: Option<ScrollMark>,
}

impl LastView {
    /// Line 1 is the screen ([`Screen::encode`]); an optional line 2 is `item<TAB>offset<TAB>items<TAB>follow`.
    pub fn encode(&self) -> String {
        let mut out = self.screen.encode();
        if let Some(m) = &self.scroll {
            out.push_str(&format!("\n{}\t{}\t{}\t{}", m.item, m.offset, m.items, u8::from(m.follow)));
        }
        out
    }

    /// The inverse of [`LastView::encode`]; `None` when the screen line is unreadable. A bad scroll line only drops the scroll.
    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let screen = Screen::decode(lines.next()?)?;
        let scroll = lines.next().and_then(|l| {
            let mut f = l.split('\t');
            let item = f.next()?.parse().ok()?;
            let offset = f.next()?.parse::<f32>().ok().filter(|o| o.is_finite())?;
            let items = f.next()?.parse().ok()?;
            let follow = f.next()? == "1";
            Some(ScrollMark { item, offset, items, follow })
        });
        Some(Self { screen, scroll })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_round_trips_and_garbage_is_nothing() {
        let v = LastView { screen: Screen::Session("abc".into()), scroll: Some(ScrollMark { item: 12, offset: 31.5, items: 40, follow: false }) };
        assert_eq!(LastView::decode(&v.encode()), Some(v));
        let b = LastView { screen: Screen::Board("/p".into()), scroll: None };
        assert_eq!(LastView::decode(&b.encode()), Some(b));
        assert_eq!(LastView::decode(""), None);
        assert_eq!(LastView::decode("zzz"), None);
        let bad_scroll = LastView::decode("s\tk\nx\ty").expect("screen still reads");
        assert_eq!(bad_scroll.scroll, None);
    }
}
