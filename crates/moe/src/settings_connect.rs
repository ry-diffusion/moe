//! Settings → "Connect to another Moe" (card #604, ADR 0049 section 9 phase D). Debug builds only: the remote client is off by default and
//! ships when the security review of the remote path passes.
//!
//! The screen holds a [`RemoteView`] (the native WebSocket transport and the mirrors it feeds) and draws what the view says: the link, the
//! host's sessions with the transcript of the one picked, the board's cards per lane, and a box to send or steer. It reads only through the
//! client, never through this process's own Host, so the same drawing would serve a local one.
//!
//! The token is typed into a masked field, moved into a `Secret` when "Connect" is pressed, and the field is emptied at once. After the
//! host accepts it, the token goes to the [`TokenStore`] (Keychain / Secret Service, else a strict `0600` file; card #542, ADR 0091) under
//! the address, so the next "Connect" with an empty token field reuses it. A refused token, or "Forget this device", deletes it. The
//! address is not saved, and nothing logs the token. [`ConnectSection::lines`] is the whole text of the screen as data, for the test.

use std::sync::Arc;
use std::time::Duration;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::{Input, InputState};
use gpui::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui::{AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px};
use moe_host::remote_view::{Action, Outcome, RemoteView};
use moe_host::token_store::{StoreError, TokenStore};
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

/// What the secret store said last, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreNote {
    /// Kept in "keychain" or "file".
    Saved(&'static str),
    Forgotten,
    /// The token the host refused was deleted from this device: pair again.
    PairAgain,
    Failed(StoreError),
}

pub struct ConnectSection {
    i18n: Arc<I18n>,
    tokens: Arc<TokenStore>,
    /// The address and the typed token of the connection in progress, kept until the host accepts it and the token can be saved.
    unsaved: Option<(String, Secret)>,
    /// The address of the connection in progress, for "forget" and for a refusal.
    addr: String,
    store_note: Option<StoreNote>,
    address: Entity<InputState>,
    token: Entity<InputState>,
    message: Entity<InputState>,
    view: Option<RemoteView>,
    selected: Option<String>,
    note: Option<Note>,
}

impl ConnectSection {
    /// The other Moe this screen links to, for the composer's "where the session runs" (card #749): its address and whether the link is up.
    /// `None` before an address was used.
    pub fn machine(&self) -> Option<(String, moe_ui::composer::MachineState)> {
        use moe_ui::composer::MachineState;
        if self.addr.is_empty() {
            return None;
        }
        let state = match self.view.as_ref().and_then(RemoteView::link) {
            Some(Link::Connected { .. }) => MachineState::Connected,
            Some(Link::Connecting | Link::Reconnecting { .. }) => MachineState::Connecting,
            _ => MachineState::Disconnected,
        };
        Some((self.addr.clone(), state))
    }

    pub fn new(i18n: Arc<I18n>, tokens: Arc<TokenStore>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (t, m) = (i18n.t("set-connect-token-placeholder"), i18n.t("set-connect-message"));
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("127.0.0.1:7777"));
        // The buttons are enabled by the address.
        cx.observe(&address, |_, _, cx| cx.notify()).detach();
        let token = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(t));
        let message = cx.new(|cx| InputState::new(window, cx).placeholder(m));
        Self { i18n, tokens, unsaved: None, addr: String::new(), store_note: None, address, token, message, view: None, selected: None, note: None }
    }

    pub fn set_i18n(&mut self, i18n: Arc<I18n>) {
        self.i18n = i18n;
    }

    /// "Connect": builds the client from the two fields and empties the token field.
    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let addr = self.address.read(cx).value().trim().to_string();
        let typed = Secret::new(self.token.read(cx).value().trim().to_string());
        self.token.update(cx, |s, cx| s.set_value("", window, cx));
        if addr.is_empty() {
            return;
        }
        self.store_note = None;
        // An empty field means "use the one saved for this address".
        let token = if typed.is_empty() {
            match self.tokens.get(&addr) {
                Ok(Some(saved)) => saved,
                Ok(None) => {
                    self.store_note = Some(StoreNote::PairAgain);
                    cx.notify();
                    return;
                }
                Err(e) => {
                    self.store_note = Some(StoreNote::Failed(e));
                    cx.notify();
                    return;
                }
            }
        } else {
            self.unsaved = Some((addr.clone(), typed.clone()));
            typed
        };
        self.addr.clone_from(&addr);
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
        self.unsaved = None;
        self.view = None;
        self.selected = None;
        self.note = None;
        cx.notify();
    }

    /// Unpair on this device: deletes the saved token (every store) and closes the connection. The host still lists the device until it
    /// revokes it; this device can no longer present the token.
    pub fn forget(&mut self, cx: &mut Context<Self>) {
        let addr = self.address_text(cx);
        self.store_note = Some(match self.tokens.delete(&addr) {
            Ok(()) => StoreNote::Forgotten,
            Err(e) => StoreNote::Failed(e),
        });
        self.unsaved = None;
        self.view = None;
        self.selected = None;
        self.note = None;
        cx.notify();
    }

    fn address_text(&self, cx: &Context<Self>) -> String {
        let typed = self.address.read(cx).value().trim().to_string();
        if typed.is_empty() { self.addr.clone() } else { typed }
    }

    /// The token is kept only once the host accepted it, and deleted as soon as the host refuses it (revoked, expired or unknown).
    fn settle_token(&mut self) {
        match self.view.as_ref().and_then(RemoteView::link) {
            Some(Link::Connected { .. }) => {
                if let Some((addr, token)) = self.unsaved.take() {
                    self.store_note = Some(match self.tokens.set(&addr, &token) {
                        Ok(kept) => StoreNote::Saved(kept),
                        Err(e) => StoreNote::Failed(e),
                    });
                }
            }
            Some(Link::Refused(Refusal::Token)) => {
                self.unsaved = None;
                if self.store_note != Some(StoreNote::PairAgain) {
                    self.store_note = Some(match self.tokens.delete(&self.addr) {
                        Ok(()) => StoreNote::PairAgain,
                        Err(e) => StoreNote::Failed(e),
                    });
                }
            }
            _ => {}
        }
    }

    fn store_text(&self, n: &StoreNote) -> String {
        let i = &self.i18n;
        match n {
            StoreNote::Saved("keychain") => i.t("set-connect-saved-keychain"),
            StoreNote::Saved(_) => i.t("set-connect-saved-file"),
            StoreNote::Forgotten => i.t("set-connect-forgotten"),
            StoreNote::PairAgain => i.t(moe_host::token_store::pair_again_key()),
            StoreNote::Failed(StoreError::Permissions(_)) => i.ta("set-connect-store-error", &[("why", i.t("set-connect-store-open").into())]),
            StoreNote::Failed(e) => i.ta("set-connect-store-error", &[("why", e.to_string().into())]),
        }
    }

    /// Folds in what arrived; false once there is nothing to pump.
    fn pump(&mut self, cx: &mut Context<Self>) -> bool {
        self.settle_token();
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
        Some(counts.into_iter().map(|(l, n)| format!("{} {n}", self.i18n.t(&format!("lane-{}", l.code())))).collect::<Vec<_>>().join(" · "))
    }

    /// Every line of text the screen shows, top to bottom (the test reads this; `render` draws the same strings).
    #[cfg(test)]
    pub fn lines(&mut self) -> Vec<String> {
        let mut v = vec![self.link_text()];
        if let Some(n) = &self.note {
            v.push(self.note_text(n));
        }
        if let Some(n) = &self.store_note {
            v.push(self.store_text(n));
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

/// A field with its name above it.
fn labelled(label: String, input: &Entity<InputState>, p: Pal) -> gpui::Div {
    v_flex().flex_1().min_w_0().gap(px(6.)).child(div().text_size(px(12.)).text_color(p.muted).child(label)).child(Input::new(input).small())
}

impl Render for ConnectSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let i = self.i18n.clone();
        let this = cx.entity();
        let link = self.view.as_ref().and_then(RemoteView::link);
        // A refused link goes back to the form: the reason is on the status line and the address is still there to correct.
        let linked = self.view.is_some() && !matches!(link, Some(Link::Refused(_) | Link::Stopped));
        let dot = match link {
            Some(Link::Connected { .. }) => p.green,
            Some(Link::Connecting | Link::Reconnecting { .. }) => p.amber,
            Some(Link::Refused(_)) => p.red,
            None | Some(Link::Stopped) => p.subtle,
        };
        let small = |text: String, color: gpui::Hsla| div().text_size(px(12.)).text_color(color).child(text);
        let can_forget = !self.address_text(cx).is_empty();
        let forget = {
            let this = this.clone();
            Button::new("connect-forget").small().ghost().label(i.t("set-connect-forget")).disabled(!can_forget).on_click(move |_, _, cx| this.update(cx, Self::forget))
        };
        let status = h_flex()
            .debug_selector(|| "connect-status".into())
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .items_center()
            .child(div().size(px(8.)).flex_none().rounded_full().bg(dot))
            .child(div().min_w_0().text_size(px(13.)).child(self.link_text()));
        let mut col = v_flex().debug_selector(|| "connect-card".into()).w_full().gap(px(14.)).p(px(16.)).rounded(px(10.)).border_1().border_color(p.border).bg(p.card);
        if linked {
            let stop = this.clone();
            col = col.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(status)
                    .child(forget)
                    .child(Button::new("connect-stop").small().label(i.t("set-connect-stop")).on_click(move |_, _, cx| stop.update(cx, Self::disconnect))),
            );
        } else {
            let go = this.clone();
            col = col
                .child(
                    h_flex()
                        .gap(px(12.))
                        .items_start()
                        .child(labelled(i.t("set-connect-address"), &self.address, p).debug_selector(|| "connect-address".into()))
                        .child(labelled(i.t("set-connect-token"), &self.token, p).debug_selector(|| "connect-token".into())),
                )
                .child(small(i.t("set-connect-token-hint"), p.subtle))
                .child(
                    h_flex().gap(px(8.)).items_center().child(status).child(forget).child(
                        div()
                            .debug_selector(|| "connect-go".into())
                            .child(Button::new("connect-go").small().primary().label(i.t("set-connect-go")).disabled(!can_forget).on_click(move |_, window, cx| go.update(cx, |s, cx| s.connect(window, cx)))),
                    ),
                );
        }
        if let Some(n) = self.store_note.clone() {
            let color = if matches!(n, StoreNote::Saved(_) | StoreNote::Forgotten) { p.green } else { p.red };
            col = col.child(small(self.store_text(&n), color));
        }
        if let Some(n) = self.note.clone() {
            let color = if matches!(n, Note::Done(_)) { p.green } else { p.red };
            col = col.child(small(self.note_text(&n), color));
        }
        if !linked {
            return col;
        }
        let heading = |text: String| div().pt(px(14.)).border_t_1().border_color(p.border).text_size(px(12.)).text_color(p.muted).child(text);
        let selected = self.selected.clone();
        if let Some(view) = self.view.as_mut() {
            col = col.child(heading(i.t("set-connect-sessions")));
            let sessions: Vec<(String, String, String)> = view.sessions().iter().map(|s| (s.session_id.clone(), s.title.clone(), format!("{:?}", s.status))).collect();
            if sessions.is_empty() {
                col = col.child(small(i.t("set-connect-sessions-none"), p.subtle));
            }
            let mut list = v_flex().gap(px(2.));
            for (n, (key, title, state)) in sessions.into_iter().enumerate() {
                let (this, on) = (this.clone(), selected.as_deref() == Some(key.as_str()));
                let mut row = h_flex()
                    .id(("connect-session", n))
                    .gap(px(8.))
                    .items_center()
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).child(title))
                    .child(small(state, p.subtle).flex_none())
                    .on_click(move |_, _, cx| this.update(cx, |s, cx| s.select(&key, cx)));
                if on {
                    row = row.bg(p.sel);
                }
                list = list.child(row);
            }
            col = col.child(list);
            if let Some(key) = selected {
                for line in view.transcript(&key) {
                    col = col.child(small(line, p.muted));
                }
                let (send, steer) = (this.clone(), this.clone());
                col = col.child(
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .child(div().flex_1().min_w_0().child(Input::new(&self.message).small()))
                        .child(Button::new("connect-steer").small().label(i.t("set-connect-steer")).on_click(move |_, window, cx| steer.update(cx, |s, cx| s.act(Action::Steer, window, cx))))
                        .child(Button::new("connect-send").small().primary().label(i.t("set-connect-send")).on_click(move |_, window, cx| send.update(cx, |s, cx| s.act(Action::Send, window, cx)))),
                );
            }
        }
        if let Some(b) = self.board_text() {
            col = col.child(heading(i.t("set-connect-board"))).child(small(b, p.muted));
        }
        col
    }
}

/// The Keychain / Secret Service, then a `0600` file in Moe's data directory.
fn system_store() -> TokenStore {
    TokenStore::system(&moe_db::data_dir())
}

/// The Settings item: the section as an entity, created once.
pub fn item(w: &mut crate::app::Moe, i: &Arc<I18n>, window: &mut Window, cx: &mut Context<crate::app::Moe>) -> gpui::component::setting::SettingItem {
    use gpui::component::setting::{SettingField, SettingItem};
    let view = if let Some(v) = w.settings_shell.connect_ui.clone() {
        v.update(cx, |s, _| s.set_i18n(i.clone()));
        v
    } else {
        let v = cx.new(|cx| ConnectSection::new(i.clone(), Arc::new(system_store()), window, cx));
        w.settings_shell.connect_ui = Some(v.clone());
        v
    };
    SettingItem::new(i.t("set-connect"), SettingField::render(move |_, _, _| div().w_full().child(view.clone()).into_any_element())).description(i.t("set-connect-hint")).layout(gpui::Axis::Vertical)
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
        let tmp = moe_tmp::TempPath::dir("connect-542-a");
        for (lang, none, unavailable) in [(Lang::En, "Not connected", "That is not possible remotely yet."), (Lang::PtBr, "Sem conexão", "Ainda não dá para fazer isso remotamente.")] {
            let i18n = Arc::new(I18n::new(lang));
            let (section, vcx) = cx.add_window_view(|window, cx| ConnectSection::new(i18n.clone(), Arc::new(TokenStore::file_only(tmp.path().join("secrets"))), window, cx));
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

    const TOKEN: &str = "tok-0123456789abcdefghijklmnopqrstuvwxyzABCDEFG";

    /// Waits (with a ceiling) until the section's link line satisfies `done`, pumping as the screen's own timer does.
    fn wait_link(section: &Entity<ConnectSection>, vcx: &mut gpui::VisualTestContext, done: impl Fn(&mut ConnectSection) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            if section.update(vcx, |s, cx| {
                s.pump(cx);
                done(s)
            }) {
                return;
            }
            assert!(std::time::Instant::now() < end, "the link never got there");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A typed token is kept only after the host accepts it; the next Connect with an empty field reuses it; "Forget" deletes it. The host
    /// is the daemon's own server on a loopback port, the store a file in a temporary directory (never the Keychain).
    #[gpui::test]
    fn a_token_is_saved_once_accepted_reused_and_forgotten(cx: &mut gpui::TestAppContext) {
        use moe_daemon::auth::{Auth, AuthConfig, system_clock};
        use moe_daemon::net::{self, Config, Role};
        use moe_daemon::policy::Scope;
        cx.update(gpui::component::init);
        let tmp = moe_tmp::TempPath::dir("connect-542-b");
        let auth = Auth::new(moe_db::Db::memory().unwrap(), system_clock(), AuthConfig::default(), None);
        let (code, _) = auth.issue_code(Scope::Read).unwrap();
        let paired = auth.pair(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), &code.expose(), "t").unwrap();
        let token = paired.token.expose().to_string();
        let srv = net::start(moe_host::hub::Hub::default(), 0, Config::new(auth.clone(), Role::Main)).unwrap();
        let addr = srv.addr().to_string();
        let store = Arc::new(TokenStore::file_only(tmp.path().join("secrets")));
        let (section, vcx) = cx.add_window_view(|window, cx| ConnectSection::new(Arc::new(I18n::new(Lang::En)), store.clone(), window, cx));

        section.update_in(vcx, |s, window, cx| {
            s.address.update(cx, |a, cx| a.set_value(addr.clone(), window, cx));
            s.token.update(cx, |t, cx| t.set_value(token.clone(), window, cx));
            s.connect(window, cx);
        });
        assert_eq!(store.get(&addr).unwrap(), None, "nothing is saved before the host accepts the token");
        wait_link(&section, vcx, |s| matches!(s.view.as_ref().and_then(RemoteView::link), Some(Link::Connected { .. })) && s.store_note.is_some());
        assert_eq!(store.get(&addr).unwrap().unwrap().expose(), token);
        assert!(section.update(vcx, |s, _| s.lines()).iter().any(|l| l.contains("private file")), "it says where it kept the token");

        // Disconnect, then Connect again with the field empty: the saved token is used.
        section.update(vcx, ConnectSection::disconnect);
        section.update_in(vcx, ConnectSection::connect);
        wait_link(&section, vcx, |s| matches!(s.view.as_ref().and_then(RemoteView::link), Some(Link::Connected { .. })));

        // Forget: gone from the store, the screen says to pair again.
        section.update(vcx, ConnectSection::forget);
        assert_eq!(store.get(&addr).unwrap(), None);
        let lines = section.update(vcx, |s, _| s.lines());
        assert!(lines.iter().any(|l| l.contains("Pair this device again")), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains(&token)));
    }

    /// A token the host refuses (here: a host that answers 401) is deleted from the store and the screen asks to pair again, in both languages.
    #[gpui::test]
    fn a_refused_token_is_deleted_and_the_screen_asks_to_pair_again(cx: &mut gpui::TestAppContext) {
        use std::io::{Read as _, Write as _};
        cx.update(gpui::component::init);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten().take(20) {
                let mut stream = stream;
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            }
        });
        for (lang, expect) in [(Lang::En, "Pair this device again"), (Lang::PtBr, "Pareie este dispositivo de novo")] {
            let tmp = moe_tmp::TempPath::dir("connect-542-c");
            let store = Arc::new(TokenStore::file_only(tmp.path().join("secrets")));
            store.set(&addr, &Secret::new(TOKEN)).unwrap();
            let (section, vcx) = cx.add_window_view(|window, cx| ConnectSection::new(Arc::new(I18n::new(lang)), store.clone(), window, cx));
            section.update_in(vcx, |s, window, cx| {
                s.address.update(cx, |a, cx| a.set_value(addr.clone(), window, cx));
                s.connect(window, cx);
            });
            wait_link(&section, vcx, |s| s.store_note == Some(StoreNote::PairAgain));
            assert_eq!(store.get(&addr).unwrap(), None, "the refused token is gone from the store");
            let lines = section.update(vcx, |s, _| s.lines());
            assert!(lines.iter().any(|l| l.contains(expect)), "{lines:?}");
            assert!(!lines.iter().any(|l| l.contains(TOKEN)));
            // Connect with nothing typed and nothing saved: the same words, no connection made.
            section.update_in(vcx, ConnectSection::connect);
            assert!(section.update(vcx, |s, _| s.lines()).iter().any(|l| l.contains(expect)));
        }
    }
}
