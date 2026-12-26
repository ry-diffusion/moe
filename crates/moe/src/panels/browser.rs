use std::rc::Rc;

use gpui::{Bounds, Context, Window};

use crate::app::Moe;

impl Moe {
    pub fn hide_browser(&mut self) {
        if let Some(w) = &self.panels.web {
            if self.panels.web_picking {
                w.stop_pick();
                self.panels.web_picking = false;
            }
            w.set_visible(false);
            self.panels.web_bounds.set(Bounds::default());
        }
    }

    // ---- Navegador ----------------------------------------------------------------------

    /// The pane is on screen: makes the webview when there is none and keeps the address bar on the page it shows.
    pub(crate) fn local_browser_prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if self.panels.web.is_none() {
            let url = self.panels.web_url.read(cx).value().to_string();
            // A placeholder rect: the pane's canvas moves the view onto the tile once painted.
            match moe_web::Web::new(&*window, moe_web::Rect { x: 0., y: 0., w: 1., h: 1. }, &url) {
                Ok(w) => {
                    tracing::info!(%url, "browser pane opened");
                    self.panels.web = Some(Rc::new(w));
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        if let Some(u) = self.panels.web.as_ref().and_then(|w| w.url())
            && u != "about:blank"
            && self.panels.web_url.read(cx).value() != u
            && !gpui::Focusable::focus_handle(self.panels.web_url.read(cx), cx).is_focused(window)
        {
            self.panels.web_url.update(cx, |s, cx| s.set_value(u, window, cx));
        }
        Ok(())
    }

    pub(crate) fn local_browser_nav(&mut self, to: moe_ui::browser::BrowserNav) {
        use moe_ui::browser::BrowserNav;
        if let Some(w) = &self.panels.web {
            match to {
                BrowserNav::Back => w.back(),
                BrowserNav::Forward => w.forward(),
                BrowserNav::Reload => w.reload(),
            }
        }
    }

    /// The webview's area was painted at `b`: the native view goes onto it.
    pub(crate) fn local_browser_place(&mut self, b: Bounds<gpui::Pixels>) {
        if let Some(w) = &self.panels.web {
            w.set_bounds(moe_web::Rect { x: f64::from(f32::from(b.left())), y: f64::from(f32::from(b.top())), w: f64::from(f32::from(b.size.width)), h: f64::from(f32::from(b.size.height)) });
            w.set_visible(true);
        }
    }

    /// Enter in the address bar.
    pub fn web_go(&mut self, cx: &mut Context<Self>) {
        let url = moe_web::normalize_url(self.panels.web_url.read(cx).value().trim());
        tracing::info!(%url, "browser go");
        if let Some(w) = &self.panels.web {
            if self.panels.web_picking {
                w.stop_pick();
                self.panels.web_picking = false;
            }
            if let Err(error) = w.load(&url) {
                tracing::warn!(%error, %url, "the page did not open");
            }
        }
        cx.notify();
    }

    /// Toggles interactive Pick Element mode in the embedded browser and inserts picked
    /// element metadata directly into the chat composer.
    pub fn toggle_web_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.panels.web.clone() else { return };
        if self.panels.web_picking {
            self.panels.web_picking = false;
            w.stop_pick();
            cx.notify();
            return;
        }
        let _ = w.take_picked();
        let _ = w.take_pick_cancelled();
        self.panels.web_picking = true;
        w.start_pick();
        cx.notify();

        let wh = window.window_handle();
        let picked_title = self.i18n.t("web-picked");
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
                let mut done = false;
                let res = this.update(cx, |this, cx| {
                    if !this.panels.web_picking {
                        done = true;
                        return;
                    }
                    let Some(web) = this.panels.web.clone() else {
                        this.panels.web_picking = false;
                        done = true;
                        return;
                    };
                    if web.take_pick_cancelled() {
                        this.panels.web_picking = false;
                        cx.notify();
                        done = true;
                        return;
                    }
                    let items = web.take_picked();
                    if items.is_empty() {
                        return;
                    }
                    this.panels.web_picking = false;
                    let snippet = items.iter().map(moe_web::PickedElement::format_for_composer).collect::<Vec<_>>().join("\n\n");
                    let preview = items.first().map(|el| format!("<{}> {}", el.tag, el.selector));
                    let _ = wh.update(cx, |_, window, cx| {
                        this.composer.update(cx, |st, cx| {
                            let cur = st.value().to_string();
                            let next = if cur.trim().is_empty() { snippet.clone() } else { format!("{cur}\n\n{snippet}") };
                            st.set_value(next, window, cx);
                            st.focus(window, cx);
                        });
                    });
                    this.notify(
                        "web-picked",
                        moe_core::notice::Notification {
                            title: picked_title.clone(),
                            body: preview,
                            color: moe_core::notice::Color::Green,
                            progress: moe_core::notice::Progress::None,
                            sticky: false,
                            buttons: vec![],
                        },
                    );
                    cx.notify();
                    done = true;
                });
                if res.is_err() || done {
                    break;
                }
            }
        })
        .detach();
    }
}
