//! The window's own buttons stand in the column and go back to their row, whatever AppKit and Rune do to them meanwhile (card MOE-1372). The
//! window is never shown.

const NAME: &str = "the_buttons_stand_in_the_column_and_go_back_to_their_row";

#[cfg_attr(not(target_os = "macos"), allow(clippy::needless_return))] // there is more after it on a Mac
fn main() {
    let asked: Vec<String> = std::env::args().skip(1).collect();
    if asked.iter().any(|a| a == "--list") {
        // What nextest asks of a test with no harness; the second time it asks for the ignored ones.
        if cfg!(target_os = "macos") && !asked.iter().any(|a| a == "--ignored") {
            println!("{NAME}: test");
        }
        return;
    }
    #[cfg(target_os = "macos")]
    mac::check();
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::{Cell, OnceCell};
    use std::rc::Rc;

    use block2::RcBlock;
    use moe_app::lights::{Stand, places, stand};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Imp, Sel};
    use objc2::{MainThreadMarker, MainThreadOnly, sel};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSButton, NSView, NSWindow, NSWindowButton, NSWindowStyleMask};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    fn buttons(w: &NSWindow) -> [Retained<NSButton>; 3] {
        [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton].map(|b| w.standardWindowButton(b).unwrap())
    }

    fn bar(w: &NSWindow) -> Retained<NSView> {
        // SAFETY: a live view, on the main thread.
        #[allow(unsafe_code)]
        unsafe {
            buttons(w)[0].superview().unwrap()
        }
    }

    fn around(w: &NSWindow) -> Retained<NSView> {
        // SAFETY: the same.
        #[allow(unsafe_code)]
        unsafe {
            bar(w).superview().unwrap()
        }
    }

    thread_local! {
        /// Where Rune was told to put the row, whether it is putting it, and how many times the title bar was laid out.
        static SPOT: Cell<(f64, f64)> = const { Cell::new((21.0, 20.0)) };
        static PUTTING: Cell<bool> = const { Cell::new(false) };
        static LAID: Cell<u32> = const { Cell::new(0) };
    }

    /// Rune's own hook: after each layout of the bar, and of what holds it, the row goes to its place again. Without it a height that two
    /// want different looks right here, and in the app asks for another layout for ever, until AppKit throws.
    fn hold(w: &Retained<NSWindow>, view: &NSView) {
        let method = view.class().instance_method(sel!(layout)).unwrap();
        let first = Rc::new(OnceCell::<Imp>::new());
        let (window, held, was) = (w.clone(), std::ptr::from_ref(view).cast::<AnyObject>(), first.clone());
        let block = RcBlock::new(move |this: *mut AnyObject| {
            // SAFETY: what the method was, a `-(void)layout`.
            #[allow(unsafe_code)]
            unsafe {
                let was: unsafe extern "C-unwind" fn(*mut AnyObject, Sel) = std::mem::transmute(*was.get().unwrap());
                was(this, sel!(layout));
            }
            if this.cast_const() == held {
                LAID.set(LAID.get() + 1);
                as_rune(&window);
            }
        });
        // SAFETY: the block takes what a `-(void)layout` takes, and the runtime keeps it.
        #[allow(unsafe_code)]
        let set = unsafe { first.set(method.set_implementation(objc2::ffi::imp_implementationWithBlock(RcBlock::into_raw(block).cast()))) };
        set.unwrap();
    }

    /// What Rune does then, and when it is told another place: `rune-host/src/platform/macos/traffic_lights.rs`.
    fn as_rune(w: &NSWindow) {
        if PUTTING.replace(true) {
            return;
        }
        let (x, y) = SPOT.get();
        let (all, around) = (buttons(w), around(w));
        let apart = (all[1].frame().origin.x - all[0].frame().origin.x).abs();
        let mut frame = around.frame();
        frame.size.height = all[0].frame().size.height + 2.0 * y;
        frame.origin.y = w.frame().size.height - frame.size.height;
        around.setFrame(frame);
        for (n, b) in (0_u8..).zip(&all) {
            b.setFrameOrigin(NSPoint::new(x + f64::from(n) * apart, y));
        }
        PUTTING.set(false);
    }

    pub fn check() {
        let main = MainThreadMarker::new().unwrap();
        NSApplication::sharedApplication(main);
        let mask = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable | NSWindowStyleMask::FullSizeContentView;
        let size = |w, h| NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h));
        // SAFETY: on the main thread, and it is not released when it closes.
        #[allow(unsafe_code)]
        let w = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(main), size(900.0, 600.0), mask, NSBackingStoreType::Buffered, false);
            w.setReleasedWhenClosed(false);
            w
        };
        w.setTitlebarAppearsTransparent(true);
        for view in [bar(&w), around(&w)] {
            hold(&w, &view);
        }
        as_rune(&w);
        let at = Stand { middle: 27.0, top: 16.0, step: 22.0 };
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 0.6 && (a.1 - b.1).abs() < 0.6;
        let stands = |when: &str| {
            let (now, button) = (places().unwrap(), buttons(&w)[0].frame().size);
            println!("{when}: {now:?}, each {button:?}");
            for (n, is) in (0_u8..).zip(now) {
                let wanted = (f64::from(at.middle) - button.width / 2.0, f64::from(at.top) + f64::from(at.step) * f64::from(n));
                assert!(near(is, wanted), "{when}: button {n} is at {is:?}, not {wanted:?}");
            }
            assert!(around(&w).frame().size.height >= now[2].1 + button.height, "{when}: the last one is out of what holds it, and takes no press");
        };
        let settles = |when: &str| {
            (0..3).for_each(|_| w.layoutIfNeeded());
            let before = LAID.get();
            (0..10).for_each(|_| w.layoutIfNeeded());
            assert_eq!(LAID.get(), before, "{when}: the title bar asks for a layout after each layout");
        };
        settles("in a row");
        // What `TITLEBAR_COLUMN` tells it, in the same drawing that asks for the column.
        let column = || {
            stand(Some(at));
            SPOT.set((f64::from(at.middle), f64::from(at.top + at.step)));
            as_rune(&w);
        };
        column();
        stands("asked");
        settles("in the column");
        stands("after the layouts");
        w.setTitle(&NSString::from_str("another"));
        w.setFrame_display(size(1100.0, 700.0), false);
        w.layoutIfNeeded();
        as_rune(&w);
        settles("after a new size and another title");
        stands("after a new size and another title");
        stand(None);
        SPOT.set((21.0, 20.0));
        as_rune(&w);
        settles("in a row again");
        let [a, b, c] = places().unwrap();
        println!("in a row: {a:?} {b:?} {c:?}");
        assert!(near(a, (21.0, 20.0)) && b.0 - a.0 > 15.0 && ((c.0 - b.0) - (b.0 - a.0)).abs() < 0.6, "{a:?} {b:?} {c:?}");
        assert!((a.1 - b.1).abs() < 0.1 && (b.1 - c.1).abs() < 0.1);
        column();
        settles("again");
        stands("again");
    }
}
