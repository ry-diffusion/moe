//! Coming back to the last chat (card #625): the screen and the scroll of the last run are a small setting (`last_view`), written when
//! the screen changes and, debounced, when the reader scrolls: never at quit (#506). At launch, once the sessions are in, the session
//! (or board) is opened again if it still exists and is not archived; otherwise the window opens as it always did.

use std::time::Duration;

use gpui::{Context, ListOffset, px};
use moe_ui::last_view::{LastView, ScrollMark};
use moe_ui::nav::Screen;

use super::*;

/// How long a scroll must rest before it is written down.
const SCROLL_SETTLE: Duration = Duration::from_millis(800);

impl Moe {
    /// Writes what is on screen (and, for a chat, where it is scrolled) to the `last_view` setting. Nothing is written before the
    /// launch has been restored: a window that opened on the new chat must not erase what the last run left.
    pub(crate) fn save_last_view(&self) {
        if !self.launched {
            return;
        }
        let screen = self.current_screen();
        let scroll = match (&screen, &self.scroll_mark) {
            (Screen::Session(k), Some((mk, m))) if k == mk => Some(*m),
            _ => None,
        };
        moe_host::store::set_setting("last view", LAST_VIEW_KEY, &LastView { screen, scroll }.encode());
    }

    /// The chat on screen is scrolled to `mark`: remembers it and writes it once the reader stops for a moment.
    pub(crate) fn note_scroll(&mut self, key: &str, mark: ScrollMark, cx: &mut Context<Self>) {
        if self.scroll_mark.as_ref().is_some_and(|(k, m)| k == key && *m == mark) {
            return;
        }
        self.scroll_mark = Some((key.to_string(), mark));
        if self.scroll_save_pending {
            return;
        }
        self.scroll_save_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SCROLL_SETTLE).await;
            this.update(cx, |this, _| {
                this.scroll_save_pending = false;
                this.save_last_view();
            })
            .ok();
        })
        .detach();
    }

    /// After the launch load: shows the screen the last run ended on, if it is still there.
    pub(super) fn restore_last_view(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.restore_view.take() else { return };
        // The user already went somewhere while the sessions loaded: that wins.
        if self.current_screen() != Screen::NewChat {
            return;
        }
        match &view.screen {
            Screen::Session(key) => {
                let Some((id, archived)) = self.sessions().by_key(key).map(|s| (s.id(), s.archived())) else {
                    tracing::info!(key, "last chat is gone; opening as usual");
                    return;
                };
                if archived {
                    tracing::info!(key, "last chat is archived; opening as usual");
                    return;
                }
                self.show(id, cx);
                self.restore_scroll = view.scroll.map(|m| (id, m));
            }
            Screen::Board(project) => self.show_board(project.clone(), cx),
            Screen::NewChat | Screen::Create => {}
        }
        self.sync_tab();
    }

    /// The restored chat's rows are built: scrolls to where the reader was, unless the transcript grew meanwhile (then the end is where
    /// the news is) or they were at the end.
    pub(crate) fn apply_restore_scroll(&mut self, sid: u64, rows: &[(usize, usize)], items: usize) {
        let Some((want, mark)) = self.restore_scroll else { return };
        if want != sid {
            return;
        }
        self.restore_scroll = None;
        if mark.follow || mark.items != items {
            return;
        }
        let Some(ix) = rows.iter().position(|&(start, end)| start <= mark.item && mark.item < end.max(start + 1)) else { return };
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(mark.offset) });
    }

    /// Where the list is now, in transcript items (the rows' absolute start), for [`Self::note_scroll`].
    pub(crate) fn scroll_mark_of(&self, rows: &[(usize, usize)], items: usize) -> Option<ScrollMark> {
        let top = self.list.logical_scroll_top();
        let &(item, _) = rows.get(top.item_ix)?;
        Some(ScrollMark { item, offset: f32::from(top.offset_in_item), items, follow: self.list.is_following_tail() })
    }
}
