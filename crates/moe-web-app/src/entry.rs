//! The wasm entry (ADR 0099): fonts, theme, the window, and the socket to a daemon.

use std::borrow::Cow;

use futures::StreamExt as _;
use gpui::component::Root;
use gpui::prelude::*;
use gpui::{App, WindowOptions};
use wasm_bindgen::prelude::*;

use crate::WebShell;

/// Starts the app on the page's canvas, reading the daemon at `url` (`ws://host:port/v1/ws`). The device is authenticated by its cookie (ADR 0101).
#[wasm_bindgen]
pub fn start(url: String) -> Result<(), JsValue> {
    console_error_panic_hook::set_once();
    gpui::platform::web_init();
    let (client, socket) = crate::socket::connect(&url)?;
    let host = crate::host_of(&url);
    let (wake_tx, mut wake_rx) = futures::channel::mpsc::unbounded::<()>();
    client.on_wake(move || {
        let _ = wake_tx.unbounded_send(());
    });
    // Moved into the app, so the socket lives as long as the page.
    let keep = socket;
    gpui::application().with_assets(gpui::assets::Assets::new("")).run(move |cx: &mut App| {
        let _keep = &keep;
        gpui::component::init(cx);
        moe_ui::platform::install(cx, crate::web_platform::WebPlatform);
        if let Err(e) = cx.text_system().add_fonts(crate::FONTS.iter().map(|f| Cow::Borrowed(*f)).collect()) {
            tracing::warn!(error = %e, "bundled fonts not loaded");
        }
        gpui::component::Theme::global_mut(cx).font_family = "Atkinson Hyperlegible Next".into();
        let slot: std::rc::Rc<std::cell::RefCell<Option<gpui::Entity<WebShell>>>> = std::rc::Rc::default();
        let into = slot.clone();
        let opened = cx.open_window(WindowOptions::default(), move |window, cx| {
            moe_ui::theme::apply_theme_with(None, Some(window), cx);
            let v = cx.new(|cx| {
                let mut shell = WebShell::new(Box::new(client), window, cx);
                if let Some(h) = host {
                    shell.set_host(h);
                }
                shell
            });
            *into.borrow_mut() = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        });
                cx.spawn(async move |cx| {
            let _ = opened.await;
            let Some(view) = slot.borrow().clone() else { return };
            // Every wake (a frame arrived, a command was queued) pumps the shell; the shell redraws only if something changed.
            while wake_rx.next().await.is_some() {
                view.update(cx, |shell, cx| {
                    shell.pump(cx);
                });
            }
        })
        .detach();
        cx.activate(true);
    });
    Ok(())
}
