//! Settings → Connections: the ntfy topic URL for phone pushes (off while empty). The URL is a secret:
//! the field is masked, the value is validated before saving and never logged.

use gpui::{AppContext as _, Context, Entity, InteractiveElement as _, ParentElement as _, Styled as _, Window, div, px};
use gpui::component::button::Button;
use gpui::component::input::{Input, InputState};
use gpui::component::setting::SettingItem;
use gpui::component::{Sizable as _, h_flex, v_flex};
use moe_i18n::I18n;

use moe_host::push_url::{UrlError, valid_url};
use crate::app::Moe;
use crate::theme::Pal;

#[derive(Default)]
pub struct PushUi {
    pub(crate) input: Option<Entity<InputState>>,
    /// What the last save said: `None` before any.
    pub(crate) result: Option<Result<(), UrlError>>,
}

impl Moe {
    fn save_push(&mut self, cx: &mut Context<Self>) {
        let Some(input) = self.settings_shell.push_ui.input.clone() else { return };
        let text = input.read(cx).value().trim().to_string();
        let res = if text.is_empty() { Ok(None) } else { valid_url(&text).map(|()| Some(text)) };
        self.settings_shell.push_ui.result = Some(res.as_ref().map(|_| ()).map_err(|e| *e));
        if let Ok(url) = res {
            self.push_url = url;
            self.save_settings();
        }
        cx.notify();
    }
}

pub fn item(m: &mut Moe, i: &I18n, p: Pal, window: &mut Window, cx: &mut Context<Moe>) -> SettingItem {
    if m.settings_shell.push_ui.input.is_none() {
        let current = m.push_url.clone().unwrap_or_default();
        let placeholder = i.t("set-push-placeholder");
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).masked(true).placeholder(placeholder);
            s.set_value(current, window, cx);
            s
        });
        m.settings_shell.push_ui.input = Some(input);
    }
    let input = m.settings_shell.push_ui.input.clone().expect("created above");
    let status = match m.settings_shell.push_ui.result {
        None => None,
        Some(Ok(())) => Some((i.t("set-push-saved"), p.green)),
        Some(Err(UrlError::Shape)) => Some((i.t("set-push-bad-shape"), p.red)),
        Some(Err(UrlError::Insecure)) => Some((i.t("set-push-bad-http"), p.red)),
    };
    let (this, warn, save_t) = (cx.entity(), i.t("set-push-warning"), i.t("set-permissions-save"));
    SettingItem::new(
        i.t("set-push"),
        gpui::component::setting::SettingField::render(move |_, _, _| {
            let this = this.clone();
            let mut col = v_flex().debug_selector(|| "push-row".into()).w_full().gap(px(6.)).child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().flex_1().child(Input::new(&input).small()))
                    .child(div().debug_selector(|| "push-save".into()).child(Button::new("push-save").small().label(save_t.clone()).on_click(move |_, _, cx| this.update(cx, Moe::save_push)))),
            );
            if let Some((text, color)) = status.clone() {
                col = col.child(div().text_size(px(12.)).text_color(color).child(text));
            }
            col.child(div().text_size(px(12.)).text_color(p.subtle).child(warn.clone()))
        }),
    )
    .description(i.t("set-push-hint"))
    .layout(gpui::Axis::Vertical)
}
