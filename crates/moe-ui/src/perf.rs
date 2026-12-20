//! Frame cost (card #772): how long the window's `render` takes and how often it runs. A frame has 16.7 ms at 60 Hz; the numbers here
//! (mean, p95, frames over the budget, renders per second) are what the debug × release comparison and the idle-render test read.
//! `MOE_FRAME_STATS=1` logs them once a second from the live app (tracing target `moe::perf`); off, a render costs two clock reads.

use std::cell::RefCell;
use std::time::Duration;

use crate::time::Instant;

/// One 60 Hz frame.
pub const BUDGET: Duration = Duration::from_micros(16_667);

/// What a run of frames cost.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Summary {
    pub frames: usize,
    pub mean_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    /// Frames slower than [`BUDGET`].
    pub over_budget: usize,
}

/// Summarises durations. Empty in, zeros out.
pub fn summarize(samples: &[Duration]) -> Summary {
    if samples.is_empty() {
        return Summary::default();
    }
    let mut ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.).collect();
    ms.sort_by(f64::total_cmp);
    // Nearest rank: the smallest value with at least 95 % of the samples at or below it.
    let rank = (ms.len() as f64 * 0.95).ceil() as usize;
    Summary {
        frames: ms.len(),
        mean_ms: ms.iter().sum::<f64>() / ms.len() as f64,
        p95_ms: ms[rank.clamp(1, ms.len()) - 1],
        max_ms: ms[ms.len() - 1],
        over_budget: samples.iter().filter(|d| **d > BUDGET).count(),
    }
}

/// Counts renders and times them; one per window (it lives in `Ui`).
#[derive(Default)]
pub struct FrameStats {
    inner: RefCell<Inner>,
}

#[derive(Default)]
struct Inner {
    renders: u64,
    samples: Vec<Duration>,
    window_start: Option<Instant>,
    log: bool,
    /// How many times each region's element tree was built (card #803): "chat", "composer".
    regions: std::collections::HashMap<&'static str, u64>,
}

impl FrameStats {
    /// Logs a summary every second from the live app when `MOE_FRAME_STATS=1`.
    pub fn from_env() -> Self {
        let s = Self::default();
        s.inner.borrow_mut().log = std::env::var_os("MOE_FRAME_STATS").is_some_and(|v| v == "1");
        s
    }

    /// Records one render that took `took`.
    pub fn record(&self, took: Duration) {
        let mut i = self.inner.borrow_mut();
        i.renders += 1;
        i.samples.push(took);
        if !i.log {
            // Bounded when nobody reads it: keep the last second's worth and then some.
            if i.samples.len() > 512 {
                i.samples.drain(..256);
            }
            return;
        }
        let now = Instant::now();
        let start = *i.window_start.get_or_insert(now);
        if now.duration_since(start) >= Duration::from_secs(1) {
            let s = summarize(&i.samples);
            tracing::info!(target: "moe::perf", renders = s.frames, mean_ms = s.mean_ms, p95_ms = s.p95_ms, max_ms = s.max_ms, over_16_7ms = s.over_budget, "renders in the last second");
            i.samples.clear();
            i.window_start = Some(now);
        }
    }

    /// One build of a region's element tree (the chat, the composer): a cached view that is not dirty does not count.
    pub fn count_region(&self, name: &'static str) {
        *self.inner.borrow_mut().regions.entry(name).or_default() += 1;
    }

    /// Builds of `name` since the window opened.
    pub fn region_builds(&self, name: &'static str) -> u64 {
        self.inner.borrow().regions.get(name).copied().unwrap_or(0)
    }

    /// Renders since the window opened.
    pub fn renders(&self) -> u64 {
        self.inner.borrow().renders
    }

    /// The samples held now (the last renders), for a test.
    pub fn summary(&self) -> Summary {
        summarize(&self.inner.borrow().samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn empty_is_zero() {
        assert_eq!(summarize(&[]), Summary::default());
    }

    #[test]
    fn summary_reads_mean_p95_and_the_slow_ones() {
        let mut v = vec![ms(5); 18];
        v.push(ms(20));
        v.push(ms(40));
        let s = summarize(&v);
        assert_eq!(s.frames, 20);
        assert_eq!(s.over_budget, 2);
        assert_eq!(s.max_ms, 40.);
        assert_eq!(s.p95_ms, 20., "19th of 20 sorted values");
        assert!((s.mean_ms - 7.5).abs() < 1e-9);
    }

    #[test]
    fn stats_count_every_render_and_stay_bounded() {
        let f = FrameStats::default();
        for _ in 0..2000 {
            f.record(ms(1));
        }
        assert_eq!(f.renders(), 2000);
        assert!(f.summary().frames <= 512);
    }
}

#[cfg(test)]
/// Card #776: what gpui does when a child view notifies. The ancestors are marked dirty with it (`Window::mark_view_dirty` walks the
/// dispatch tree up), so the parent's `render` runs again even with the child behind `.cached`: moving the caret or the spinner into a
/// view of its own does not take `Moe::render` out of the loop, it only keeps the siblings' paint cached. This test pins that fact.
mod ancestor_probe {
    use gpui::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext, Window, div, px};
    use std::{cell::Cell, rc::Rc};

    struct Leaf(Rc<Cell<u32>>);
    impl Render for Leaf {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            div().size(px(10.))
        }
    }
    struct Parent(Rc<Cell<u32>>, gpui::Entity<Leaf>);
    impl Render for Parent {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            div().size_full().child(self.1.clone().cached({ use gpui::Styled as _; gpui::StyleRefinement::default().w(px(10.)).h(px(10.)) }))
        }
    }

    #[gpui::test]
    fn a_child_views_notify_renders_its_parent_too(cx: &mut TestAppContext) {
        let (p, l) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (lc, pc) = (l.clone(), p.clone());
        let (view, vcx) = cx.add_window_view(move |_, cx| Parent(pc, cx.new(|_| Leaf(lc))));
        vcx.run_until_parked();
        let leaf = view.read_with(vcx, |p, _| p.1.clone());
        let (p0, l0) = (p.get(), l.get());
        leaf.update(vcx, |_, cx| cx.notify());
        vcx.run_until_parked();
        assert_eq!((p.get() - p0, l.get() - l0), (1, 1), "a child view's notify re-renders its parent too");
    }
}
