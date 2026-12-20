//! The window's regions as views of their own (card #803, the next step of #776). gpui marks a view's ancestors dirty when it notifies
//! (`Window::mark_view_dirty`), so `Moe::render` still runs when the caret blinks; what a region view buys is that the *other* regions
//! stay behind `.cached` and are not built again. The chat is one: it is sized by its flex style alone, so it can be cached. The composer
//! stays in the frame: its height comes from its content (a cached view's style cannot say it) and its `max_h` is a share of the
//! column's height, which an auto-height view around it would change.
//!
//! A region holds the shell's entity and builds its tree inside `shell.update`, so the element is made by the same `Ui` functions as
//! before. It observes the shell: whatever notifies the shell rebuilds the regions; the caret's blink does not notify the shell.

use gpui::component::v_flex;
use gpui::{Context, Entity, IntoElement, Pixels, Render, StyleRefinement, Subscription, Window, prelude::*};

use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;
use crate::Ui;

/// The chat column's transcript (or the hero, or the loading note).
pub struct ChatRegion<V: 'static> {
    shell: Entity<V>,
    pal: Pal,
    gutter: Pixels,
    _sub: Subscription,
}

impl<V: ShellActions + ShellReads> Render for ChatRegion<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (p, gutter) = (self.pal, self.gutter);
        let el = self.shell.update(cx, |shell, scx| {
            let _held = shell.render_guard();
            let el = Ui::chat(shell, &p, gutter, scx);
            // An answer being revealed asks for its own frames (card #621): asked here, the region that draws it is the one to redraw.
            if shell.ui().reveal_pending.get() {
                window.request_animation_frame();
            }
            el
        });
        v_flex().size_full().child(el)
    }
}

/// The window's region views, made by the first frame and kept in the [`Ui`].
pub struct Regions<V: 'static> {
    pub chat: Entity<ChatRegion<V>>,
}

impl<V: 'static> Clone for Regions<V> {
    fn clone(&self) -> Self {
        Self { chat: self.chat.clone() }
    }
}

impl<V: ShellActions + ShellReads> Regions<V> {
    /// The regions of this window (made on the first call), told the palette and the gutter of this frame: a region is notified only when
    /// one of them changed.
    pub fn of(shell: &V, p: Pal, gutter: Pixels, cx: &mut Context<V>) -> Self {
        let existing = shell.ui().regions.borrow().as_ref().and_then(|b| b.downcast_ref::<Self>()).cloned();
        let regions = existing.unwrap_or_else(|| {
            let me = cx.entity();
            let made = Self {
                chat: cx.new(|rcx| ChatRegion { shell: me.clone(), pal: p, gutter, _sub: rcx.observe(&me, |_, _, rcx| rcx.notify()) }),
            };
            *shell.ui().regions.borrow_mut() = Some(Box::new(made.clone()));
            made
        });
        regions.chat.update(cx, |r, rcx| {
            if r.pal != p || r.gutter != gutter {
                (r.pal, r.gutter) = (p, gutter);
                rcx.notify();
            }
        });
        regions
    }

    /// The chat as a cached view: it fills what the flex column leaves, so its style is all the layout a cached frame needs.
    pub fn chat_view(&self) -> impl IntoElement + use<V> {
        self.chat.clone().cached(StyleRefinement::default().flex_1().min_h_0().w_full())
    }
}
