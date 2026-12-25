//! Where a chat was scrolled when Moe last closed (card #625), as both interfaces keep it in the second line of the `last_view` setting.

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

impl ScrollMark {
    /// The place in a transcript whose length whoever keeps the mark fills in.
    pub fn at(item: usize, offset: f64, follow: bool) -> Self {
        Self { item, offset: offset as f32, items: 0, follow }
    }

    /// `item<TAB>offset<TAB>items<TAB>follow`.
    pub fn encode(&self) -> String {
        format!("{}\t{}\t{}\t{}", self.item, self.offset, self.items, u8::from(self.follow))
    }

    /// The inverse of [`ScrollMark::encode`]; `None` when the line is unreadable.
    pub fn decode(line: &str) -> Option<Self> {
        let mut f = line.split('\t');
        let item = f.next()?.parse().ok()?;
        let offset = f.next()?.parse::<f32>().ok().filter(|o| o.is_finite())?;
        let items = f.next()?.parse().ok()?;
        let follow = f.next()? == "1";
        Some(Self { item, offset, items, follow })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_round_trips_in_the_words_already_written_and_garbage_is_nothing() {
        let m = ScrollMark { item: 12, offset: 31.5, items: 40, follow: false };
        assert_eq!(m.encode(), "12\t31.5\t40\t0");
        assert_eq!(ScrollMark::decode(&m.encode()), Some(m));
        for bad in ["", "x\ty", "1\tNaN\t2\t0", "1\t2\t3"] {
            assert_eq!(ScrollMark::decode(bad), None, "{bad:?}");
        }
    }
}
