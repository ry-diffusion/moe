//! Settings → "Connect to another Moe" (card #604, ADR 0049 section 9 phase D). Debug builds only: the remote client is off by default and
//! ships when the security review of the remote path passes.
//!
//! The screen holds a [`RemoteView`] (the native WebSocket transport and the mirrors it feeds) and draws what the view says: the link, the
//! host's sessions with the transcript of the one picked, the board's cards per lane, and a box to send or steer. It reads only through the
//! client, never through this process's own Host, so the same drawing would serve a local one.
//!
//! The token is typed into a masked field, moved into a `Secret` when "Connect" is pressed, and the field is emptied at once. Nothing here
//! saves the address or the token, and nothing logs them. [`ConnectSection::lines`] is the whole text of the screen as data, for the test.

use std::sync::Arc;
use std::time::Duration;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::{Input, InputState};
use gpui::component::{Sizable as _, h_flex, v_flex};
use gpui::{AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px};
use moe_host::remote_view::{Action, Outcome, RemoteView};
use moe_host::ws_client::{Link, Refusal, Secret, WsConfig};
use moe_i18n::I18n;
use moe_proto::ErrorCode;

use crate::theme::Pal;

/// What the last action said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    Done(Action),
    Failed(ErrorCode, String),
}

pub struct ConnectSection {
    i18n: Arc<I18n>,
    address: Entity<InputState>,
    token: Entity<InputState>,
    message: Entity<InputState>,
    view: Option<RemoteView>,
    selected: Option<String>,
    note: Option<Note>,
}

impl ConnectSection {
    pub fn new(i18n: Arc<I18n>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (a, t, m) = (i18n.t("set-connect-address"), i18n.t("set-connect-token"), i18n.t("set-connect-message"));
        let address = cx.new(|cx| InputState::new(window, cx).placeholder(a));
        let token = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t));
        let message = cx.new(|cx| InputState::new(window, cx).placeholder(m));
        Self { i18n, address, token, message, view: None, selected: None, note: None }
    }

    pub fn set_i18n(&mut self, i18n: Arc<I18n>) {
        self.i18n = i18n;
    }

    /// "Connect": builds the client from the two fields and empties the token field.
    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let addr = self.address.read(cx).value().trim().to_string();
        let token = Secret::new(self.token.read(cx).value().trim().to_string());
        self.token.update(cx, |s, cx| s.set_value("", window, cx));
        if addr.is_empty() || token.is_empty() {
            return;
        }
        self.note = None;
        self.selected = None;
        self.view = Some(RemoteView::connect(WsConfig::new(addr, token), None));
        // The view is pulled every quarter of a second while it exists: a view that nobody looks at costs a channel read.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let alive = this.update(cx, Self::pump).unwrap_or(false);
                if !alive {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.view = None;
        self.selected = None;
        self.note = None;
        cx.notify();
    }

    /// Folds in what arrived; false once there is nothing to pump.
    fn pump(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.view.as_mut() else { return false };
        let (arrived, outcomes) = view.pump();
        if let Some(o) = outcomes.into_iter().last() {
            self.note = Some(match o {
                Outcome::Done(a) => Note::Done(a),
                Outcome::Failed { code, detail, .. } => Note::Failed(code, detail),
            });
        }
        if !arrived.is_empty() {
            cx.notify();
        }
        true
    }

    fn select(&mut self, key: &str, cx: &mut Context<Self>) {
        self.selected = Some(key.to_string());
        cx.notify();
    }

    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), Some(key)) = (self.view.as_mut(), self.selected.clone()) else { return };
        let text = self.message.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.message.update(cx, |s, cx| s.set_value("", window, cx));
        match action {
            Action::Send => view.send_message(&key, &text),
            Action::Steer => view.steer(&key, &text),
        };
        cx.notify();
    }

    fn link_text(&self) -> String {
        let i = &self.i18n;
        let addr = || match self.view.as_ref().map(RemoteView::transport) {
            Some(moe_host::hub::Transport::WebSocket(w)) => w.addr().to_string(),
            _ => String::new(),
        };
        match self.view.as_ref().and_then(RemoteView::link) {
            None | Some(Link::Stopped) => i.t("set-connect-state-none"),
            Some(Link::Connecting) => i.t("set-connect-state-connecting"),
            Some(Link::Connected { .. }) => i.ta("set-connect-state-on", &[("addr", addr().into())]),
            Some(Link::Reconnecting { attempt, .. }) => i.ta("set-connect-state-retry", &[("n", i64::from(attempt).into())]),
            Some(Link::Refused(Refusal::Token)) => i.t("set-connect-refused-token"),
            Some(Link::Refused(Refusal::Protocol(w))) => i.ta("set-connect-refused-protocol", &[("why", w.into())]),
            Some(Link::Refused(Refusal::Other(w))) => i.ta("set-connect-refused-other", &[("why", w.into())]),
        }
    }

    /// Plain words for what the host answered; the host's own text is only for the log (no jargon on screen).
    fn note_text(&self, n: &Note) -> String {
        let i = &self.i18n;
        match n {
            Note::Done(Action::Send) => i.t("set-connect-sent"),
            Note::Done(Action::Steer) => i.t("set-connect-steered"),
            Note::Failed(ErrorCode::NotAvailable, _) => i.t("set-connect-unavailable"),
            Note::Failed(ErrorCode::Forbidden | ErrorCode::Unauthorized, _) => i.t("set-connect-forbidden"),
            Note::Failed(ErrorCode::NotFound, _) => i.t("set-connect-notfound"),
            Note::Failed(_, why) => i.ta("set-connect-failed", &[("why", why.clone().into())]),
        }
    }

    fn board_text(&self) -> Option<String> {
        let counts = self.view.as_ref()?.lane_counts();
        Some(counts.into_iter().map(|(l, n)| format!("{} {n}", l.code())).collect::<Vec<_>>().join(" · "))
    }

    /// Every line of text the screen shows, top to bottom (the test reads this; `render` draws the same strings).
    #[cfg(test)]
    pub fn lines(&mut self) -> Vec<String> {
        let mut v = vec![self.link_text()];
        if let Some(n) = &self.note {
            v.push(self.note_text(n));
        }
        if let Some(view) = self.view.as_mut() {
            let rows: Vec<String> = view.sessions().iter().map(|s| format!("{} · {:?}", s.title, s.status)).collect();
            v.push(self.i18n.t("set-connect-sessions"));
            if rows.is_empty() {
                v.push(self.i18n.t("set-connect-sessions-none"));
            }
            v.extend(rows);
            if let Some(key) = self.selected.clone() {
                v.extend(view.transcript(&key));
            }
        }
        if let Some(b) = self.board_text() {
            v.push(self.i18n.t("set-connect-board"));
            v.push(b);
        }
        v
    }
}

impl Render for ConnectSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let i = self.i18n.clone();
        let this = cx.entity();
        let connected = self.view.is_some();
        let mut col = v_flex().w_full().gap(px(6.));
        if connected {
            let stop = this.clone();
            col = col.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(div().flex_1().child(self.link_text()))
                    .child(Button::new("connect-stop").small().label(i.t("set-connect-stop")).on_click(move |_, _, cx| stop.update(cx, Self::disconnect))),
            );
        } else {
            let go = this.clone();
            col = col
                .child(Input::new(&self.address).small())
                .child(h_flex().gap(px(8.)).items_center().child(div().flex_1().child(Input::new(&self.token).small())).child(Button::new("connect-go").small().primary().label(i.t("set-connect-go")).on_click(move |_, window, cx| go.update(cx, |s, cx| s.connect(window, cx)))))
                .child(div().text_size(px(12.)).text_color(p.subtle).child(self.link_text()));
        }
        if let Some(n) = self.note.clone() {
            let color = if matches!(n, Note::Done(_)) { p.green } else { p.red };
            col = col.child(div().text_size(px(12.)).text_color(color).child(self.note_text(&n)));
        }
        let selected = self.selected.clone();
        if let Some(view) = self.view.as_mut() {
            col = col.child(div().text_size(px(13.)).child(i.t("set-connect-sessions")));
            let sessions: Vec<(String, String)> = view.sessions().iter().map(|s| (s.session_id.clone(), format!("{} · {:?}", s.title, s.status))).collect();
            if sessions.is_empty() {
                col = col.child(div().text_size(px(12.)).text_color(p.subtle).child(i.t("set-connect-sessions-none")));
            }
            for (n, (key, text)) in sessions.into_iter().enumerate() {
                let (this, k) = (this.clone(), key.clone());
                let mut row = div().id(("connect-session", n)).text_size(px(12.)).cursor_pointer().child(text).on_click(move |_, _, cx| {
                    let k = k.clone();
                    this.update(cx, move |s, cx| s.select(&k, cx));
                });
                if selected.as_deref() == Some(key.as_str()) {
                    row = row.text_color(p.green);
                }
                col = col.child(row);
            }
            if let Some(key) = selected {
                for line in view.transcript(&key) {
                    col = col.child(div().text_size(px(12.)).text_color(p.subtle).child(line));
                }
                let (send, steer) = (this.clone(), this.clone());
                col = col.child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(div().flex_1().child(Input::new(&self.message).small()))
                        .child(Button::new("connect-send").small().primary().label(i.t("set-connect-send")).on_click(move |_, window, cx| send.update(cx, |s, cx| s.act(Action::Send, window, cx))))
                        .child(Button::new("connect-steer").small().label(i.t("set-connect-steer")).on_click(move |_, window, cx| steer.update(cx, |s, cx| s.act(Action::Steer, window, cx)))),
                );
            }
        }
        if let Some(b) = self.board_text() {
            col = col.child(div().text_size(px(13.)).child(i.t("set-connect-board"))).child(div().text_size(px(12.)).text_color(p.subtle).child(b));
        }
        col
    }
}

/// The Settings item: the section as an entity, created once.
pub fn item(w: &mut crate::settings_window::SettingsWindow, i: &Arc<I18n>, window: &mut Window, cx: &mut Context<crate::settings_window::SettingsWindow>) -> gpui::component::setting::SettingItem {
    use gpui::component::setting::{SettingField, SettingItem};
    let view = if let Some(v) = w.connect_ui_mut().clone() {
        v.update(cx, |s, _| s.set_i18n(i.clone()));
        v
    } else {
        let v = cx.new(|cx| ConnectSection::new(i.clone(), window, cx));
        *w.connect_ui_mut() = Some(v.clone());
        v
    };
    SettingItem::new(i.t("set-connect"), SettingField::render(move |_, _, _| div().w_full().child(view.clone()).into_any_element())).description(i.t("set-connect-hint"))
}

#[cfg(test)]
mod tests {
    use moe_i18n::Lang;

    use super::*;

    /// The screen starts disconnected, says why a connection was refused in plain words, and words a typed `not_available` the way the
    /// orchestrator asked ("not possible remotely yet", no jargon), in both languages. No daemon is needed: the address is not one.
    #[gpui::test]
    fn the_screen_starts_off_and_speaks_plainly(cx: &mut gpui::TestAppContext) {
        cx.update(gpui::component::init);
        for (lang, none, unavailable) in [(Lang::En, "Not connected", "That is not possible remotely yet."), (Lang::PtBr, "Sem conexão", "Ainda não dá para fazer isso remotamente.")] {
            let i18n = Arc::new(I18n::new(lang));
            let (section, vcx) = cx.add_window_view(|window, cx| ConnectSection::new(i18n.clone(), window, cx));
            assert_eq!(section.update(vcx, |s, _| s.lines()), vec![none.to_string()]);
            let text = section.update(vcx, |s, _| s.note_text(&Note::Failed(ErrorCode::NotAvailable, "send_message: not available in the daemon yet".into())));
            assert_eq!(text, unavailable);
            assert!(!text.contains("daemon") && !text.contains("not_available"), "no jargon: {text}");
            // A token the host refuses is said in words, and the token field is empty after pressing Connect.
            section.update_in(vcx, |s, window, cx| {
                s.address.update(cx, |a, cx| a.set_value("not an address", window, cx));
                s.token.update(cx, |t, cx| t.set_value("secret-token-xyz", window, cx));
                s.connect(window, cx);
                assert_eq!(s.token.read(cx).value().as_ref(), "", "the token leaves the field at once");
            });
            let end = std::time::Instant::now() + Duration::from_secs(10);
            loop {
                let lines = section.update(vcx, |s, cx| {
                    s.pump(cx);
                    s.lines()
                });
                if lines[0].contains("not an address") {
                    assert!(!lines.iter().any(|l| l.contains("secret-token-xyz")));
                    break;
                }
                assert!(std::time::Instant::now() < end, "never refused: {lines:?}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}
