//! Menu bar item of this interface: `native` draws an `NSStatusItem` from [`moe_app::tray`]'s model. gpui has no status-item API, so the
//! `AppKit` side is objc2, created and used on the main thread.

#![cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]

use gpui::{Global, WeakEntity};
pub use moe_app::tray::*;

use crate::app::Moe;

/// The running Moe view (a new one per window): set by main.rs whenever it opens the window.
pub struct CurrentMoe(pub WeakEntity<Moe>);
impl Global for CurrentMoe {}

impl Moe {
    pub fn tray_snapshot(&self) -> Snapshot {
        snapshot(self.sessions(), &self.cards_in_order(), self.i18n.lang)
    }
}

#[cfg(target_os = "macos")]
pub use native::install;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod native {
    use std::sync::Mutex;
    use std::time::Duration;

    use gpui::{App, AsyncApp};
    use moe_i18n::{I18n, Lang};
    use objc2::AnyThread as _;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
    use objc2_foundation::{NSData, NSObject, NSObjectProtocol, NSSize, NSString};

    use super::{Act, CurrentMoe, Entry, Model, Snapshot, act_at, sock_keys};

    /// Menu clicks (item tags), drained by the poll loop on the main thread.
    static CLICKS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "MoeTrayTarget"]
        struct Target;

        unsafe impl NSObjectProtocol for Target {}

        impl Target {
            #[unsafe(method(fire:))]
            fn fire(&self, sender: &NSMenuItem) {
                CLICKS.lock().unwrap().push(sender.tag());
            }
        }
    );

    struct Tray {
        item: Retained<NSStatusItem>,
        target: Retained<Target>,
        mtm: MainThreadMarker,
        shown: Option<Model>,
        last: Option<Snapshot>,
    }

    impl Tray {
        fn new(mtm: MainThreadMarker) -> Self {
            let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
            let target: Retained<Target> = unsafe { msg_send![mtm.alloc::<Target>(), init] };
            if let Some(button) = item.button(mtm) {
                let png = include_bytes!("../../../assets/moe-tray.png");
                if let Some(img) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png)) {
                    img.setSize(NSSize::new(18., 18.));
                    img.setTemplate(true);
                    button.setImage(Some(&img));
                }
            }
            Self { item, target, mtm, shown: None, last: None }
        }

        fn show(&mut self, m: &Model) {
            if self.shown.as_ref() == Some(m) {
                return;
            }
            if let Some(button) = self.item.button(self.mtm) {
                button.setTitle(&NSString::from_str(&if m.title.is_empty() { String::new() } else { format!(" {}", m.title) }));
            }
            let menu = NSMenu::new(self.mtm);
            menu.setAutoenablesItems(false);
            let mut acts = 0;
            for e in &m.entries {
                match e {
                    Entry::Separator => menu.addItem(&NSMenuItem::separatorItem(self.mtm)),
                    Entry::Header(t) => {
                        let it = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(self.mtm.alloc(), &NSString::from_str(t), None, &NSString::new()) };
                        it.setEnabled(false);
                        menu.addItem(&it);
                    }
                    Entry::Item(t, _) => {
                        let it = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(self.mtm.alloc(), &NSString::from_str(t), Some(sel!(fire:)), &NSString::new()) };
                        unsafe { it.setTarget(Some(&*self.target as &AnyObject)) };
                        it.setTag(acts);
                        acts += 1;
                        menu.addItem(&it);
                    }
                }
            }
            self.item.setMenu(Some(&menu));
            self.shown = Some(m.clone());
        }
    }

    /// Puts the item in the menu bar and keeps it current (every 500 ms) and clickable.
    pub fn install(cx: &mut App) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let mut tray = Tray::new(mtm);
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let moe = cx.update(|cx| cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()));
            let snap = match moe {
                Some(m) => cx.update(|cx| m.read(cx).tray_snapshot()),
                // Window closed: the agents still run under their holders.
                None => Snapshot { holders: sock_keys(&moe_acp::hold::run_dir()).iter().filter(|k| moe_acp::hold::alive(k)).count(), lang: tray.last.as_ref().map_or(Lang::En, |s| s.lang), ..Default::default() },
            };
            // Clicks belong to the menu that was on screen: resolve them before it is rebuilt.
            let clicks = std::mem::take(&mut *CLICKS.lock().unwrap());
            let acts: Vec<Act> = clicks.into_iter().filter_map(|tag| act_at(&tray.shown.as_ref()?.entries, tag)).collect();
            if tray.last.as_ref() != Some(&snap) {
                tray.show(&snap.model());
                tray.last = Some(snap.clone());
            }
            for a in acts {
                run(a, &snap, cx).await;
            }
        })
        .detach();
    }

    async fn run(a: Act, snap: &Snapshot, cx: &mut AsyncApp) {
        match a {
            Act::Open => {
                cx.update(crate::open_main_window);
            },
            Act::Focus(id) => {
                let () = cx.update(|cx| {
                    crate::open_main_window(cx);
                    if let Some(m) = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()) {
                        m.update(cx, |m, cx| m.select(id, cx));
                    }
                });
            }
            Act::QuitApp => cx.update(|cx| {
                crate::save_sessions(cx);
                cx.quit();
            }),
            Act::QuitAll => quit_all(snap, cx).await,
        }
    }

    async fn quit_all(snap: &Snapshot, cx: &mut AsyncApp) {
        let busy = snap.running();
        if busy > 0 && !confirm(snap, busy) {
            return;
        }
        // Loaded sessions stop like everywhere else; holders without a loaded session by their socket.
        let loaded = cx.update(|cx| {
            let moe = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade());
            moe.map_or_default(|m| {
                m.read(cx).stop_all_agents();
                m.read(cx).session_keys()
            })
        });
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::Builder::new().name("moe-holder-wait".into()).spawn(move || {
            super::end_agents(loaded);
            let _ = tx.send(());
        }).expect("thread spawn");
        let _ = rx.await;
        tracing::info!("quitting Moe and all agents from the menu bar");
        let () = cx.update(|cx| {
            crate::save_sessions(cx);
            cx.quit();
        });
    }

    fn confirm(snap: &Snapshot, busy: usize) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let i = I18n::new(snap.lang);
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&i.t("tray-confirm-title")));
        alert.setInformativeText(&NSString::from_str(&i.ta("tray-confirm-body", &[("n", busy.into())])));
        alert.addButtonWithTitle(&NSString::from_str(&i.t("tray-confirm-quit")));
        alert.addButtonWithTitle(&NSString::from_str(&i.t("tray-confirm-cancel")));
        NSApplication::sharedApplication(mtm).activate();
        alert.runModal() == NSAlertFirstButtonReturn
    }
}

#[cfg(windows)]
pub use windows_tray::install;

#[cfg(windows)]
mod windows_tray {
    use std::time::Duration;

    use gpui::{App, AsyncApp};
    use moe_i18n::{I18n, Lang};

    use super::{Act, CurrentMoe, Entry, Model, Snapshot, act_at, sock_keys};
    use crate::platform::windows_tray as native;

    fn to_menu_items(m: &Model) -> Vec<native::MenuItem> {
        let mut tag = 0isize;
        m.entries
            .iter()
            .map(|e| match e {
                Entry::Separator => native::MenuItem::Separator,
                Entry::Header(t) => native::MenuItem::Header(t.clone()),
                Entry::Item(t, _) => {
                    let cur = tag;
                    tag += 1;
                    native::MenuItem::Item(t.clone(), cur)
                }
            })
            .collect()
    }

    pub fn install(cx: &mut App) {
        native::start();
        let mut shown: Option<Model> = None;
        let mut last: Option<Snapshot> = None;
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let moe = cx.update(|cx| cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()));
            let snap = match moe {
                Some(m) => cx.update(|cx| m.read(cx).tray_snapshot()),
                None => Snapshot {
                    holders: sock_keys(&moe_acp::hold::run_dir()).iter().filter(|k| moe_acp::hold::alive(k)).count(),
                    lang: last.as_ref().map_or(Lang::En, |s| s.lang),
                    ..Default::default()
                },
            };
            let clicks = native::take_clicks();
            let acts: Vec<Act> = clicks
                .into_iter()
                .filter_map(|tag| act_at(&shown.as_ref()?.entries, tag))
                .collect();
            if last.as_ref() != Some(&snap) {
                let model = snap.model();
                let tip = if model.title.is_empty() {
                    "Moe".to_string()
                } else {
                    format!("Moe — {}", model.title)
                };
                native::update(&tip, to_menu_items(&model));
                shown = Some(model);
                last = Some(snap.clone());
            }
            for a in acts {
                run(a, &snap, cx).await;
            }
        })
        .detach();
    }

    async fn run(a: Act, snap: &Snapshot, cx: &mut AsyncApp) {
        match a {
            Act::Open => {
                cx.update(crate::open_main_window);
            }
            Act::Focus(id) => {
                let () = cx.update(|cx| {
                    crate::open_main_window(cx);
                    if let Some(m) = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade()) {
                        m.update(cx, |m, cx| m.select(id, cx));
                    }
                });
            }
            Act::QuitApp => cx.update(|cx| {
                crate::save_sessions(cx);
                crate::platform::shutdown_tray();
                cx.quit();
            }),
            Act::QuitAll => quit_all(snap, cx).await,
        }
    }

    async fn quit_all(snap: &Snapshot, cx: &mut AsyncApp) {
        let busy = snap.running();
        if busy > 0 {
            let i = I18n::new(snap.lang);
            let title = i.t("tray-confirm-title");
            let body = i.ta("tray-confirm-body", &[("n", busy.into())]);
            if !native::confirm_dialog(&title, &body) {
                return;
            }
        }
        let loaded = cx.update(|cx| {
            let moe = cx.try_global::<CurrentMoe>().and_then(|g| g.0.upgrade());
            moe.map_or_default(|m| {
                m.read(cx).stop_all_agents();
                m.read(cx).session_keys()
            })
        });
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::Builder::new().name("moe-holder-wait".into()).spawn(move || {
            super::end_agents(loaded);
            let _ = tx.send(());
        }).expect("thread spawn");
        let _ = rx.await;
        tracing::info!("quitting Moe and all agents from the Windows tray");
        let () = cx.update(|cx| {
            crate::save_sessions(cx);
            crate::platform::shutdown_tray();
            cx.quit();
        });
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn install(_: &mut gpui::App) {}
