//! The window's own three buttons one under the other, in a column narrower than the three in a row (card MOE-1372).
//!
//! AppKit puts them back in a row whenever it lays the title bar out, and Rune then puts that row in its place, measuring how far apart they
//! are from where it finds them. So they are moved in the notice AppKit sends for each frame that changes. In the middle of its own layout
//! AppKit lets go of what is asked for the view it is moving; Rune comes right after that layout, and its notices are the ones that count.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSApplication, NSButton, NSView, NSViewFrameDidChangeNotification, NSWindow, NSWindowButton, NSWindowStyleMask};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint};

/// Where they stand, in points of the window: the middle of the column, the top of the first, and from one to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub middle: f32,
    pub top: f32,
    pub step: f32,
}

struct Lights {
    window: Weak<NSWindow>,
    buttons: [Retained<NSButton>; 3],
    bar: Retained<NSView>,
    /// What clips the bar and gives it its height.
    around: Retained<NSView>,
    stand: Cell<Option<Stand>>,
    /// The row, as it was: how far apart, how far down, and the height it needs.
    row: Cell<(f64, f64, f64)>,
    moving: Cell<bool>,
    told: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
}

thread_local! {
    static LIGHTS: RefCell<Option<Rc<Lights>>> = const { RefCell::new(None) };
}

/// Stands them in the column, or puts them back in a row. Called at each drawing, so the same again costs nothing.
pub fn stand(at: Option<Stand>) {
    let now = LIGHTS.with_borrow(Clone::clone).filter(|l| l.window.load().is_some());
    let lights = match now {
        Some(l) => l,
        None if at.is_none() => return,
        None => {
            let Some(l) = Lights::find() else { return };
            LIGHTS.with_borrow_mut(|had| *had = Some(l.clone()));
            l
        }
    };
    if lights.stand.replace(at) != at {
        match at {
            Some(_) => lights.place(),
            None => lights.lay(),
        }
        tracing::debug!(?at, places = ?lights.places(), "the window's buttons were moved");
    }
}

/// Where each one is now, from the top left of the window.
pub fn places() -> Option<[(f64, f64); 3]> {
    LIGHTS.with_borrow(|l| l.as_ref().map(|l| l.places()))
}

impl Lights {
    fn find() -> Option<Rc<Self>> {
        let app = NSApplication::sharedApplication(MainThreadMarker::new()?);
        app.windows().iter().find_map(|w| Self::of(&w))
    }

    fn of(window: &NSWindow) -> Option<Rc<Self>> {
        let [close, mini, zoom] = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton].map(|b| window.standardWindowButton(b));
        let buttons = [close?, mini?, zoom?];
        // SAFETY: the views are alive and this is the main thread.
        #[allow(unsafe_code)]
        let (bar, around) = unsafe {
            let bar = buttons[0].superview()?;
            let around = bar.superview()?;
            (bar, around)
        };
        let [first, second] = [&buttons[0], &buttons[1]].map(|b| b.frame().origin);
        let row = (second.x - first.x, first.y, around.frame().size.height);
        if row.0 <= 0.0 {
            return None;
        }
        let lights = Rc::new(Self { window: Weak::from_retained(&window.retain()), buttons, bar, around, stand: Cell::new(None), row: Cell::new(row), moving: Cell::new(false), told: RefCell::default() });
        let center = NSNotificationCenter::defaultCenter();
        let views = lights.buttons.iter().map(|b| -> &NSView { b }).chain([&*lights.around]);
        for view in views {
            view.setPostsFrameChangedNotifications(true);
            let of = Rc::downgrade(&lights);
            let moved = RcBlock::new(move |_: NonNull<NSNotification>| {
                if let Some(l) = of.upgrade() {
                    l.place();
                }
            });
            // SAFETY: with no queue the block runs where the notice is sent, which for a view is this thread. It goes away in `drop`.
            #[allow(unsafe_code)]
            let told = unsafe { center.addObserverForName_object_queue_usingBlock(Some(NSViewFrameDidChangeNotification), Some(view), None, &moved) };
            lights.told.borrow_mut().push(told);
        }
        Some(lights)
    }

    /// The window, when the buttons are in it: in full screen the system has them in a bar of its own.
    fn window(&self) -> Option<Retained<NSWindow>> {
        self.window.load().filter(|w| !w.styleMask().contains(NSWindowStyleMask::FullScreen))
    }

    fn place(&self) {
        let (Some(at), Some(window)) = (self.stand.get(), self.window()) else { return };
        if self.moving.replace(true) {
            return;
        }
        let size = self.buttons[0].frame().size;
        let [middle, top, step] = [at.middle, at.top, at.step].map(f64::from);
        // A press out of what holds them does not reach them.
        self.reach(&window, top * 2.0 + step * 2.0 + size.height);
        for (n, b) in (0_u8..).zip(&self.buttons) {
            self.put(b, middle - size.width / 2.0, top + step * f64::from(n));
        }
        self.moving.set(false);
    }

    fn lay(&self) {
        let Some(window) = self.window() else { return };
        self.moving.set(true);
        let (apart, y, height) = self.row.get();
        self.reach(&window, height);
        let x = self.buttons[0].frame().origin.x;
        for (n, b) in (0_u8..).zip(&self.buttons) {
            b.setFrameOrigin(NSPoint::new(x + apart * f64::from(n), y));
        }
        self.moving.set(false);
        // Rune knows where the row goes, and now finds them apart again.
        self.bar.setNeedsLayout(true);
    }

    fn reach(&self, window: &NSWindow, height: f64) {
        let mut frame = self.around.frame();
        frame.size.height = height;
        frame.origin.y = window.frame().size.height - height;
        if self.around.frame() != frame {
            self.around.setFrame(frame);
        }
    }

    fn put(&self, b: &NSButton, x: f64, top: f64) {
        let frame = b.frame();
        let y = if self.bar.isFlipped() { top } else { self.bar.frame().size.height - top - frame.size.height };
        if (frame.origin.x, frame.origin.y) != (x, y) {
            b.setFrameOrigin(NSPoint::new(x, y));
        }
    }

    fn places(&self) -> [(f64, f64); 3] {
        let high = self.window.load().map_or(0.0, |w| w.frame().size.height);
        self.buttons.each_ref().map(|b| {
            let r = b.convertRect_toView(b.bounds(), None);
            (r.origin.x, high - r.origin.y - r.size.height)
        })
    }
}

impl Drop for Lights {
    fn drop(&mut self) {
        let center = NSNotificationCenter::defaultCenter();
        for told in self.told.borrow().iter() {
            // SAFETY: what `addObserverForName` gave.
            #[allow(unsafe_code)]
            unsafe {
                center.removeObserver(told.as_ref());
            }
        }
    }
}
