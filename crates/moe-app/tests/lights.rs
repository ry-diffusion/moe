//! The window's own buttons stand in the column and go back to their row, whatever AppKit and Rune do to them meanwhile (card MOE-1372). The
//! window is never shown.

const NAME: &str = "the_buttons_stand_in_the_column_and_go_back_to_their_row";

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
    use moe_app::lights::{Stand, places, stand};
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSButton, NSView, NSWindow, NSWindowButton, NSWindowStyleMask};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    fn buttons(w: &NSWindow) -> [Retained<NSButton>; 3] {
        [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton].map(|b| w.standardWindowButton(b).unwrap())
    }

    fn around(w: &NSWindow) -> Retained<NSView> {
        // SAFETY: live views, on the main thread.
        #[allow(unsafe_code)]
        unsafe {
            buttons(w)[0].superview().unwrap().superview().unwrap()
        }
    }

    /// What Rune does after each layout of the title bar: `rune-host/src/platform/macos/traffic_lights.rs`.
    fn as_rune(w: &NSWindow, (x, y): (f64, f64)) {
        let (all, around) = (buttons(w), around(w));
        let apart = (all[1].frame().origin.x - all[0].frame().origin.x).abs();
        let mut frame = around.frame();
        frame.size.height = all[0].frame().size.height + 2.0 * y;
        frame.origin.y = w.frame().size.height - frame.size.height;
        around.setFrame(frame);
        for (n, b) in (0_u8..).zip(&all) {
            b.setFrameOrigin(NSPoint::new(x + f64::from(n) * apart, y));
        }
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
        as_rune(&w, (21.0, 20.0));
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
        stand(Some(at));
        stands("asked");
        as_rune(&w, (21.0, 20.0));
        stands("after Rune put its row");
        w.setTitle(&NSString::from_str("another"));
        w.setFrame_display(size(1100.0, 700.0), false);
        w.layoutIfNeeded();
        as_rune(&w, (21.0, 20.0));
        stands("after a new size and another title");
        stand(None);
        as_rune(&w, (21.0, 20.0));
        let [a, b, c] = places().unwrap();
        println!("in a row: {a:?} {b:?} {c:?}");
        assert!(near(a, (21.0, 20.0)) && b.0 - a.0 > 15.0 && ((c.0 - b.0) - (b.0 - a.0)).abs() < 0.6, "{a:?} {b:?} {c:?}");
        assert!((a.1 - b.1).abs() < 0.1 && (b.1 - c.1).abs() < 0.1);
        stand(Some(at));
        stands("again");
    }
}
