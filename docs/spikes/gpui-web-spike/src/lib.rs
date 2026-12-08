//! SPIKE: Button + Input + a text list in gpui-kit, native and wasm32 (web platform).
use gpui::component::button::Button;
use gpui::component::input::{Input, InputState};
use gpui::component::Root;
use gpui::prelude::*;
use gpui::*;

struct Demo {
    input: Entity<InputState>,
    items: Vec<SharedString>,
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = self.input.clone();
        div()
            .size_full()
            .p_4()
            .gap_2()
            .flex()
            .flex_col()
            .child(div().child("Moe web spike"))
            .child(Input::new(&self.input))
            .child(Button::new("add").label("Add").on_click(cx.listener(move |this, _, window, cx| {
                let text = input.read(cx).value().to_string();
                if !text.is_empty() {
                    this.items.push(text.into());
                    input.update(cx, |i, cx| i.set_value("", window, cx));
                    cx.notify();
                }
            })))
            .child(div().id("list").flex_1().overflow_y_scroll().children(self.items.iter().enumerate().map(|(i, t)| div().child(format!("{i}: {t}")))))
    }
}

#[cfg(target_family = "wasm")]
fn assets() -> gpui::assets::Assets {
    gpui::assets::Assets::new("") // wasm Assets fetch icons/*.svg from this endpoint on demand
}
#[cfg(not(target_family = "wasm"))]
fn assets() -> gpui::assets::Assets {
    gpui::assets::Assets
}

pub fn run() {
    gpui::application().with_assets(assets()).run(|cx: &mut App| {
        gpui::component::init(cx);
        // The web platform has no system fonts: bundle one (Moe's own Atkinson, OFL).
        let r = cx.text_system().add_fonts(vec![
            std::borrow::Cow::Borrowed(include_bytes!("../../../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf").as_slice()),
            std::borrow::Cow::Borrowed(include_bytes!("../../../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf").as_slice()),
        ]);
        assert!(r.is_ok());
        gpui::component::Theme::global_mut(cx).font_family = "Atkinson Hyperlegible Next".into();
        let opened = cx.open_window(WindowOptions::default(), |window, cx| {
            let view = cx.new(|cx| Demo {
                input: cx.new(|cx| InputState::new(window, cx).placeholder("type, then Add")),
                items: (0..200).map(|i| format!("row {i} ação 日本語 😀").into()).collect(),
            });
            cx.new(|cx| Root::new(view, window, cx))
        });
        cx.spawn(async move |_| {
            let _ = opened.await;
        })
        .detach();
        cx.activate(true);
    });
}

#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui::platform::web_init();
    run();
}
