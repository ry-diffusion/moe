//! Card #626 spike: a debug window that shows an animated avatar and cycles the bot states.
//!
//! Off unless `MOE_AVATAR_LAB=<path to a local .inp model>` is set (the model lives outside the
//! repo, never committed). `MOE_AVATAR_LAB_BIN` overrides the `avatar-lab` helper
//! (spikes/avatar-lab, a separate crate so the workspace lockfile does not move). The helper
//! renders offscreen and streams PNG frames; this view only decodes them into an image.
//! Pauses the helper when the window loses focus or reduce-motion is on, so CPU/GPU sit at ~0.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{ActiveTheme as _, h_flex, v_flex};
use gpui::{App, AppContext as _, Bounds, Context, Image, ImageFormat, IntoElement, ObjectFit, ParentElement as _, Render, Styled as _, Window, WindowOptions, div, img, prelude::*, px, size};
use moe_ui::motion::Motion;

const STATES: [(&str, &str); 5] = [("idle", "Parado"), ("thinking", "Pensando"), ("speaking", "Falando"), ("happy", "Feliz"), ("sad", "Triste")];

/// Opens the lab window when the debug flag is set; a no-op otherwise.
pub fn open_if_flagged(cx: &mut App) {
    let Ok(model) = std::env::var("MOE_AVATAR_LAB") else { return };
    let bin = std::env::var("MOE_AVATAR_LAB_BIN").unwrap_or_else(|_| "spikes/avatar-lab/target/debug/avatar-lab".into());
    let bounds = Bounds::centered(None, size(px(360.), px(470.)), cx);
    let opened = cx.open_window(WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(bounds)), ..Default::default() }, move |window, cx| {
        cx.new(|cx| AvatarLab::new(&bin, &model, window, cx))
    });
    cx.spawn(async move |_| {
        if let Err(e) = opened.await {
            tracing::warn!(error = %e, "avatar lab window did not open");
        }
    })
    .detach();
}

struct AvatarLab {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    frame: Option<Arc<Image>>,
    state: usize,
    frames: u32,
    paused: bool,
    status: String,
}

impl AvatarLab {
    fn new(bin: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<Vec<u8>>();
        let mut this = Self { child: None, stdin: None, frame: None, state: 0, frames: 0, paused: false, status: String::new() };
        match Command::new(bin).arg(model).arg("256").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(mut child) => {
                this.stdin = child.stdin.take();
                let mut out = BufReader::new(child.stdout.take().expect("piped"));
                this.child = Some(child);
                std::thread::spawn(move || {
                    loop {
                        let mut head = [0u8; 8];
                        if out.read_exact(&mut head).is_err() || &head[..4] != b"MOEF" {
                            break;
                        }
                        let mut png = vec![0u8; u32::from_le_bytes(head[4..8].try_into().expect("4 bytes")) as usize];
                        if out.read_exact(&mut png).is_err() || tx.unbounded_send(png).is_err() {
                            break;
                        }
                    }
                    let _ = out.fill_buf();
                });
            }
            Err(e) => this.status = format!("could not start {bin}: {e}"),
        }
        cx.spawn(async move |view, cx| {
            while let Some(png) = rx.next().await {
                // Drop frames that piled up while the UI was busy: only the latest matters.
                let mut latest = png;
                while let Ok(n) = rx.try_recv() {
                    latest = n;
                }
                if view
                    .update(cx, |v, cx| {
                        v.frame = Some(Arc::new(Image::from_bytes(ImageFormat::Png, latest)));
                        v.frames += 1;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // Focus lost / regained: pause or resume the helper. A paused helper does no GPU work.
        cx.observe_window_activation(window, |this, window, cx| {
            let want = window.is_window_active() && !Motion::reduce(cx);
            this.set_paused(!want);
            cx.notify();
        })
        .detach();
        this.set_paused(Motion::reduce(cx));
        this
    }

    fn send(&mut self, line: &str) {
        if let Some(w) = &mut self.stdin {
            let _ = writeln!(w, "{line}").and_then(|_| w.flush());
        }
    }

    fn set_paused(&mut self, paused: bool) {
        if paused != self.paused {
            self.paused = paused;
            self.send(if paused { "pause" } else { "resume" });
        }
    }

    fn set_state(&mut self, i: usize, cx: &mut Context<Self>) {
        self.state = i;
        self.send(&format!("state {}", STATES[i].0));
        cx.notify();
    }
}

impl Drop for AvatarLab {
    fn drop(&mut self) {
        self.send("quit");
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Render for AvatarLab {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fg = cx.theme().muted_foreground;
        let status = if self.status.is_empty() {
            format!("{} · {} quadros{}", STATES[self.state].1, self.frames, if self.paused { " · em pausa" } else { "" })
        } else {
            self.status.clone()
        };
        v_flex()
            .size_full()
            .p_3()
            .gap_3()
            .child(div().size(px(256.)).mx_auto().when_some(self.frame.clone(), |d, f| d.child(img(f).size_full().object_fit(ObjectFit::Contain))))
            .child(h_flex().gap_2().flex_wrap().justify_center().children(STATES.iter().enumerate().map(|(i, (_, label))| {
                let b = Button::new(("avatar-state", i)).label(*label).on_click(cx.listener(move |this, _, _, cx| this.set_state(i, cx)));
                if i == self.state { b.primary() } else { b }
            })))
            .child(div().text_xs().text_color(fg).mx_auto().child(status))
    }
}
