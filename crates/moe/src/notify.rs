//! macOS notifications and the Dock badge of this interface, by the rule of [`moe_app::notify`]: `native` talks to
//! `UNUserNotificationCenter` and the Dock tile. Polled like the tray.

#![cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]

pub use moe_app::notify::*;

use crate::app::Moe;

impl Moe {
    pub fn notify_input(&self, focused: bool) -> Input {
        let autopilot = |id| self.project_of(id).is_some_and(|p| moe_host::orchestra::autopilot_enabled(&p, self.coordinator(&p).is_some()));
        input(self.sessions(), &self.cards_in_order(), (self.notifications, focused), self.current_id().filter(|_| self.board.is_none()), None, autopilot)
    }
}

/// A macOS notification right now (Autopilot's batch, disk and build news); elsewhere only logged.
pub fn post(n: &Note) {
    tracing::info!(title = %n.title, body = %n.body, "notifying the user");
    #[cfg(target_os = "macos")]
    native::send(n);
}

#[cfg(target_os = "macos")]
pub use native::install;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod native {
    use std::sync::Mutex;
    use std::time::Duration;

    use block2::{DynBlock, RcBlock};
    use gpui::App;
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, ProtocolObject};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSBundle, NSError, NSObject, NSObjectProtocol, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSound, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };

    use super::{Note, State, Target, step};
    use crate::tray::CurrentMoe;

    /// Notification clicks (request ids), drained by the poll loop on the main thread.
    static CLICKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "MoeNotifyDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            // Only raised for what is not on screen, so show it even though Moe is the active app.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(&self, _: &UNUserNotificationCenter, _: &UNNotification, done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
                done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List | UNNotificationPresentationOptions::Sound,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(&self, _: &UNUserNotificationCenter, r: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
                CLICKS.lock().unwrap().push(r.notification().request().identifier().to_string());
                done.call(());
            }
        }
    );

    /// `UNUserNotificationCenter` aborts without an app bundle (`cargo run`).
    fn bundled() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    fn setup(mtm: MainThreadMarker) -> Option<Retained<Delegate>> {
        if !bundled() {
            tracing::info!("not running from an app bundle: no macOS notifications (the Dock badge still works)");
            return None;
        }
        let delegate: Retained<Delegate> = unsafe { msg_send![mtm.alloc::<Delegate>(), init] };
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let done = RcBlock::new(|ok: Bool, err: *mut NSError| {
            tracing::info!(granted = ok.as_bool(), error = ?unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string()), "notification permission");
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge | UNAuthorizationOptions::Sound, &done);
        Some(delegate)
    }

    pub(super) fn send(n: &Note) {
        // Same guard as `setup`: a Moe started while bundle.sh rewrites the app has no bundle id and aborted here.
        if !bundled() {
            return;
        }
        let c = UNMutableNotificationContent::new();
        c.setTitle(&NSString::from_str(&n.title));
        c.setBody(&NSString::from_str(&n.body));
        c.setSound(Some(&UNNotificationSound::defaultSound()));
        // The target's id replaces an older notification for the same session or card.
        let req = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&n.target.id()), &c, None);
        let done = RcBlock::new(|err: *mut NSError| {
            if let Some(e) = unsafe { err.as_ref() } {
                tracing::warn!(error = %e.localizedDescription(), "notification not delivered");
            }
        });
        UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&req, Some(&done));
    }

    /// Polls Moe twice a second: notifies on changes, keeps the Dock badge and routes clicks.
    pub fn install(cx: &mut App) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let delegate = setup(mtm);
        let (mut st, mut shown) = (State::default(), 0usize);
        let mut push = crate::push::State::default();
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let clicks = std::mem::take(&mut *CLICKS.lock().unwrap());
            let input = cx.update(|cx| {
                let focused = cx.active_window().is_some();
                cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()).map(|m| m.read(cx).notify_input(focused))
            });
            let Some(input) = input else { continue };
            let (notes, badge) = step(&mut st, &input);
            crate::push::tick(&mut push, &input.needs_you.iter().map(|c| (c.id, format!("{} {}", c.code, c.title))).collect::<Vec<_>>());
            if delegate.is_some() {
                notes.iter().for_each(send);
            }
            if badge != shown {
                shown = badge;
                let label = (badge > 0).then(|| NSString::from_str(&badge.to_string()));
                NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
            }
            for t in clicks.iter().filter_map(|id| Target::parse(id)) {
                cx.update(|cx| {
                    crate::open_main_window(cx);
                    if let Some(m) = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()) {
                        m.update(cx, |m, cx| match t {
                            Target::Session(id) => {
                                m.select(id, cx);
                            }
                            Target::Card(id) => m.open_card_ref(id, cx),
                            Target::Lid => {}
                        });
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(windows)]
pub use windows_notify::install;

#[cfg(windows)]
mod windows_notify {
    use std::time::Duration;

    use gpui::App;

    use super::{State, Target, step};
    use crate::platform::windows_tray;
    use crate::tray::CurrentMoe;

    /// Polls Moe twice a second: raises Windows tray notifications on changes and routes clicks.
    pub fn install(cx: &mut App) {
        let mut st = State::default();
        let mut push = crate::push::State::default();
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let clicks = windows_tray::take_notification_clicks();
            let input = cx.update(|cx| {
                let focused = cx.active_window().is_some();
                cx.try_global::<CurrentMoe>()
                    .and_then(|g| g.0.upgrade())
                    .map(|m| m.read(cx).notify_input(focused))
            });
            if let Some(input) = input {
                let (notes, _badge) = step(&mut st, &input);
                crate::push::tick(&mut push, &input.needs_you.iter().map(|c| (c.id, format!("{} {}", c.code, c.title))).collect::<Vec<_>>());
                for n in &notes {
                    windows_tray::show_balloon(&n.title, &n.body, &n.target.id());
                }
            }
            for t in clicks.iter().filter_map(|id| Target::parse(id)) {
                cx.update(|cx| {
                    crate::open_main_window(cx);
                    if let Some(m) = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()) {
                        m.update(cx, |m, cx| match t {
                            Target::Session(id) => {
                                m.select(id, cx);
                            }
                            Target::Card(id) => m.open_card_ref(id, cx),
                            Target::Lid => {}
                        });
                    }
                });
            }
        })
        .detach();
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn install(_: &mut gpui::App) {}
