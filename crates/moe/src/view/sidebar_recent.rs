//! Recency headers for the sidebar's chat lists (card #623): "Today", "Yesterday", "Last 7 days", "Earlier".
//! Pure: the sidebar passes the rows in the order it draws them and gets back where a header goes. The order is
//! never changed (drag-reorder and Shift-range depend on it), and a list the user reordered by hand, which is not
//! newest-first, gets no headers at all instead of headers that repeat.

use std::time::SystemTime;

use jiff::{Timestamp, ZonedDateTime};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Recency {
    Today,
    Yesterday,
    Week,
    Older,
}

impl Recency {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Today => "sb-today",
            Self::Yesterday => "sb-yesterday",
            Self::Week => "sb-week",
            Self::Older => "sb-older",
        }
    }
}

/// The bucket of `t` by calendar day in `now`'s time zone. A moment in the future counts as today.
pub(super) fn bucket(now: &ZonedDateTime, t: SystemTime) -> Recency {
    let Ok(ts) = Timestamp::try_from(t) else { return Recency::Older };
    let days = ts.to_zoned_datetime(now.time_zone().clone()).date().until(now.date()).map_or(i32::MAX, |s| s.get_days());
    match days {
        ..=0 => Recency::Today,
        1 => Recency::Yesterday,
        2..=6 => Recency::Week,
        _ => Recency::Older,
    }
}

/// `(index, bucket)`: draw a header before row `index`. `at` is each row's last activity (`None`: never active, which
/// is new, so it counts as now). Empty unless the rows are newest-first and span at least two buckets.
pub(super) fn headers(now: &ZonedDateTime, at: &[Option<SystemTime>]) -> Vec<(usize, Recency)> {
    let b: Vec<Recency> = at.iter().map(|t| t.map_or(Recency::Today, |t| bucket(now, t))).collect();
    if b.windows(2).any(|w| w[0] > w[1]) || b.first() == b.last() {
        return vec![];
    }
    let mut out = vec![];
    for (i, r) in b.iter().enumerate() {
        if i == 0 || b[i - 1] != *r {
            out.push((i, *r));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn now() -> ZonedDateTime {
        "2026-12-14T15:00:00+00:00[UTC]".parse().unwrap()
    }

    fn at_now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(now().timestamp().as_second() as u64)
    }

    fn ago(h: u64) -> Option<SystemTime> {
        Some(at_now() - Duration::from_secs(h * 3600))
    }

    #[test]
    fn buckets_follow_the_calendar_day_not_24h_windows() {
        assert_eq!(bucket(&now(), ago(1).unwrap()), Recency::Today);
        assert_eq!(bucket(&now(), ago(15).unwrap()), Recency::Today, "00:00 today");
        assert_eq!(bucket(&now(), ago(16).unwrap()), Recency::Yesterday, "23:00 yesterday is 16 h ago");
        assert_eq!(bucket(&now(), ago(24 * 6).unwrap()), Recency::Week);
        assert_eq!(bucket(&now(), ago(24 * 9).unwrap()), Recency::Older);
        assert_eq!(bucket(&now(), at_now() + Duration::from_secs(3600)), Recency::Today);
    }

    #[test]
    fn a_header_goes_where_the_bucket_changes() {
        let rows = [None, ago(1), ago(20), ago(30), ago(24 * 10)];
        assert_eq!(headers(&now(), &rows), vec![(0, Recency::Today), (2, Recency::Yesterday), (4, Recency::Older)]);
    }

    #[test]
    fn one_bucket_or_a_hand_made_order_gets_no_headers() {
        assert!(headers(&now(), &[ago(1), ago(2)]).is_empty());
        assert!(headers(&now(), &[ago(24 * 10), ago(1)]).is_empty(), "oldest first is the user's own order");
        assert!(headers(&now(), &[]).is_empty());
    }
}
