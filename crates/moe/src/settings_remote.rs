//! Settings → General → "Remote access" (card #546, ADR 0049 section 7.1, ADR 0064): turn the embedded daemon's `/v1` listener on and off,
//! list the paired devices and revoke them.
//!
//! The rules live in `moe_daemon::remote::Remote`, the same code `moe-daemon run --listen` uses; this file is only the screen. The listener
//! is off at every start. Turning it on asks the system for Touch ID or the password first (off the UI thread), and a cancel or a failure
//! leaves everything off. [`RemoteSection::lines`] is the whole text of the screen as data, so a headless test can read it.

use std::sync::Arc;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{Sizable as _, h_flex, v_flex};
use gpui::component::Disableable as _;
use gpui::{AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use moe_daemon::auth::DeviceView;
use moe_daemon::policy::Scope;
use moe_daemon::remote::{EnableError, Remote};
use moe_host::settings::{remote_enabled, set_remote_enabled};
use moe_i18n::I18n;

use crate::theme::Pal;

/// What the last action said, shown under the switch until the next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Refused(RefusedWhy),
    Revoked { name: String, last: bool },
    RevokeFailed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusedWhy {
    Unavailable,
    AlreadyOn,
    NoDevice,
    Cancelled,
    AuthFailed(String),
    Bind(String),
}

impl From<EnableError> for RefusedWhy {
    fn from(e: EnableError) -> Self {
        match e {
            EnableError::Unavailable => Self::Unavailable,
            EnableError::AlreadyOn => Self::AlreadyOn,
            EnableError::NoDevice => Self::NoDevice,
            EnableError::Cancelled => Self::Cancelled,
            EnableError::AuthFailed(w) => Self::AuthFailed(w),
            EnableError::Bind(w) => Self::Bind(w),
        }
    }
}

/// One row of the device list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceRow {
    pub id: String,
    pub text: String,
    pub control: bool,
}

pub struct RemoteSection {
    remote: Arc<Remote>,
    i18n: Arc<I18n>,
    asking: bool,
    notice: Option<Notice>,
    /// The preference as it was when the app started: "it was on before the last restart" (the listener itself is off).
    was_on_at_start: bool,
}

impl RemoteSection {
    pub fn new(remote: Arc<Remote>, i18n: Arc<I18n>) -> Self {
        Self { remote, i18n, asking: false, notice: None, was_on_at_start: remote_enabled() }
    }

    pub fn set_i18n(&mut self, i18n: Arc<I18n>) {
        self.i18n = i18n;
    }

    pub fn is_on(&self) -> bool {
        self.remote.addr().is_some()
    }

    /// "Turn on…": the system prompt runs on a background thread; the answer comes back here. Nothing is bound before it passes.
    pub fn turn_on(&mut self, cx: &mut Context<Self>) {
        if self.asking || self.is_on() {
            return;
        }
        self.asking = true;
        self.notice = None;
        let remote = self.remote.clone();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { remote.enable() }).await;
            this.update(cx, |s, cx| s.enabled(result.map(|_| ()), cx)).ok();
        })
        .detach();
        cx.notify();
    }

    fn enabled(&mut self, result: Result<(), EnableError>, cx: &mut Context<Self>) {
        self.asking = false;
        match result {
            Ok(()) => {
                set_remote_enabled(true);
                self.was_on_at_start = false;
            }
            Err(e) => self.notice = Some(Notice::Refused(e.into())),
        }
        cx.notify();
    }

    /// "Turn off": closes the listener and every open socket before returning.
    pub fn turn_off(&mut self, cx: &mut Context<Self>) {
        self.remote.disable();
        set_remote_enabled(false);
        self.was_on_at_start = false;
        self.notice = None;
        cx.notify();
    }

    /// "Revoke": the device's hash is deleted and its open sockets close in the same step.
    pub fn revoke(&mut self, id: &str, cx: &mut Context<Self>) {
        let name = self.remote.devices().into_iter().find(|d| d.id == id).map_or_else(|| id.to_string(), |d| d.name);
        let was_on = self.is_on();
        self.notice = Some(match self.remote.revoke(id) {
            Ok(_) => {
                let last = was_on && !self.is_on();
                if last {
                    set_remote_enabled(false);
                }
                Notice::Revoked { name, last }
            }
            Err(e) => {
                tracing::warn!(device = id, error = ?e, "revoke from Settings failed");
                Notice::RevokeFailed(name)
            }
        });
        cx.notify();
    }

    fn device_text(&self, d: &DeviceView, now: i64) -> String {
        let i = &self.i18n;
        let scope = i.t(match d.scope {
            Scope::Control => "set-remote-scope-control",
            Scope::Read => "set-remote-scope-read",
        });
        let seen = if d.last_seen <= 0 || d.last_seen == d.created_at && d.last_addr.is_none() {
            i.t("set-remote-seen-never")
        } else {
            i.ta("set-remote-seen", &[("ago", ago(now - d.last_seen).into())])
        };
        i.ta("set-remote-device", &[("name", d.name.clone().into()), ("scope", scope.into()), ("seen", seen.into())])
    }

    pub fn rows(&self) -> Vec<DeviceRow> {
        let now = moe_db::now();
        self.remote.devices().iter().map(|d| DeviceRow { id: d.id.clone(), text: self.device_text(d, now), control: d.scope == Scope::Control }).collect()
    }

    fn notice_text(&self, n: &Notice) -> String {
        let i = &self.i18n;
        match n {
            Notice::Refused(RefusedWhy::Unavailable) => i.t("set-remote-unavailable"),
            Notice::Refused(RefusedWhy::AlreadyOn) => i.t("set-remote-already-on"),
            Notice::Refused(RefusedWhy::NoDevice) => i.t("set-remote-no-device"),
            Notice::Refused(RefusedWhy::Cancelled) => i.t("set-remote-cancelled"),
            Notice::Refused(RefusedWhy::AuthFailed(w)) => i.ta("set-remote-auth-failed", &[("why", w.clone().into())]),
            Notice::Refused(RefusedWhy::Bind(w)) => i.ta("set-remote-bind-failed", &[("why", w.clone().into())]),
            Notice::Revoked { name, last: false } => i.ta("set-remote-revoked", &[("name", name.clone().into())]),
            Notice::Revoked { name, last: true } => i.ta("set-remote-revoked-last", &[("name", name.clone().into())]),
            Notice::RevokeFailed(name) => i.ta("set-remote-revoke-failed", &[("name", name.clone().into())]),
        }
    }

    /// The state line: on with its address, or off.
    fn state_line(&self) -> String {
        match self.remote.addr() {
            Some(a) => self.i18n.ta("set-remote-state-on", &[("addr", a.to_string().into())]),
            None => self.i18n.t("set-remote-state-off"),
        }
    }

    /// What goes between the state and the warning: the prompt wait, the "was on before the restart" hint, the last action's result.
    fn notes(&self) -> Vec<String> {
        let i = &self.i18n;
        let mut v = Vec::new();
        if self.asking {
            v.push(i.t("set-remote-asking"));
        }
        if self.was_on_at_start && !self.is_on() {
            v.push(i.t("set-remote-was-on"));
        }
        if let Some(n) = &self.notice {
            v.push(self.notice_text(n));
        }
        v
    }

    #[cfg(test)]
    /// Every line of text the section shows, top to bottom (the headless test reads this; `render` draws the same strings).
    pub fn lines(&self) -> Vec<String> {
        let i = &self.i18n;
        let mut v = vec![self.state_line()];
        v.extend(self.notes());
        v.push(i.t("set-remote-warning"));
        v.push(i.t("set-remote-devices"));
        let rows = self.rows();
        if rows.is_empty() {
            v.push(i.t("set-remote-devices-none"));
        }
        v.extend(rows.into_iter().map(|r| r.text));
        v
    }
}

/// `3 min`-style age for the list, with no extra translation keys: the number and a unit letter read the same in both languages.
fn ago(secs: i64) -> String {
    match secs.max(0) {
        s @ 0..=59 => format!("{s}s"),
        s @ 60..=3599 => format!("{}m", s / 60),
        s @ 3600..=86_399 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

impl Render for RemoteSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let i = self.i18n.clone();
        let this = cx.entity();
        let mut switch = Button::new("remote-switch").small().disabled(self.asking);
        switch = if self.is_on() { switch.label(i.t("set-remote-turn-off")) } else { switch.primary().label(i.t("set-remote-turn-on")) };
        let toggle = {
            let this = this.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                this.update(cx, |s, cx| if s.is_on() { s.turn_off(cx) } else { s.turn_on(cx) });
            }
        };
        let mut col = v_flex().w_full().gap(px(6.)).child(h_flex().gap(px(8.)).items_center().child(div().flex_1().child(self.state_line())).child(switch.on_click(toggle)));
        for t in self.notes() {
            col = col.child(div().text_size(px(12.)).text_color(p.subtle).child(t));
        }
        col = col.child(div().text_size(px(12.)).text_color(p.red).child(i.t("set-remote-warning")));
        col = col.child(div().text_size(px(13.)).child(i.t("set-remote-devices")));
        let rows = self.rows();
        if rows.is_empty() {
            col = col.child(div().text_size(px(12.)).text_color(p.subtle).child(i.t("set-remote-devices-none")));
        }
        for (n, r) in rows.into_iter().enumerate() {
            let (this, id) = (this.clone(), r.id.clone());
            let revoke = Button::new(("remote-revoke", n)).small().label(i.t("set-remote-revoke")).on_click(move |_, _, cx| {
                let id = id.clone();
                this.update(cx, move |s, cx| s.revoke(&id, cx));
            });
            col = col.child(h_flex().gap(px(8.)).items_center().child(div().flex_1().text_size(px(12.)).child(r.text)).child(revoke));
        }
        col
    }
}

/// The Settings item: the section as an entity, created once, whose texts follow the language of the window.
pub fn item(w: &mut crate::settings_window::SettingsWindow, i: &Arc<I18n>, cx: &mut Context<crate::settings_window::SettingsWindow>) -> gpui::component::setting::SettingItem {
    use gpui::component::setting::{SettingField, SettingItem};
    let view = match w.remote_ui_mut().clone() {
        Some(v) => {
            v.update(cx, |s, _| s.set_i18n(i.clone()));
            Some(v)
        }
        None => match w.main_handle().read(cx).remote() {
            Ok(remote) => {
                let v = cx.new(|_| RemoteSection::new(remote, i.clone()));
                *w.remote_ui_mut() = Some(v.clone());
                Some(v)
            }
            Err(e) => {
                tracing::warn!(error = %e, "remote access section unavailable");
                None
            }
        },
    };
    let (title, hint, broken) = (i.t("set-remote"), i.t("set-remote-hint"), i.t("set-remote-unavailable"));
    SettingItem::new(
        title,
        SettingField::render(move |_, _, _| match view.clone() {
            Some(v) => div().w_full().child(v).into_any_element(),
            None => div().text_size(px(12.)).child(broken.clone()).into_any_element(),
        }),
    )
    .description(hint)
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, TcpStream};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use moe_daemon::auth::{Auth, AuthConfig, system_clock};
    use moe_daemon::remote::{LocalAuth, LocalAuthResult};
    use moe_i18n::Lang;
    use tungstenite::client::IntoClientRequest as _;
    use tungstenite::Message;

    use super::*;

    /// The stored preference is one value per process: the two tests that touch it run one at a time.
    static PREFERENCE: Mutex<()> = Mutex::new(());

    struct Fake(Mutex<LocalAuthResult>, AtomicUsize);

    impl LocalAuth for Fake {
        fn confirm(&self, _: &str) -> LocalAuthResult {
            self.1.fetch_add(1, Ordering::SeqCst);
            self.0.lock().unwrap().clone()
        }
    }

    fn pair(auth: &Arc<Auth>, name: &str) -> String {
        let (code, _) = auth.issue_code(Scope::Control).unwrap();
        auth.pair(IpAddr::V4(Ipv4Addr::LOCALHOST), &code.expose(), name).unwrap().token.expose().to_string()
    }

    fn open(addr: std::net::SocketAddr, token: &str) -> tungstenite::WebSocket<TcpStream> {
        let tcp = TcpStream::connect(addr).unwrap();
        tcp.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
        let mut req = format!("ws://{addr}/v1").into_client_request().unwrap();
        req.headers_mut().insert("Authorization", format!("Bearer {token}").parse().unwrap());
        tungstenite::client(req, tcp).expect("upgrade").0
    }

    fn closed(ws: &mut tungstenite::WebSocket<TcpStream>) -> bool {
        loop {
            match ws.read() {
                Ok(Message::Close(_)) | Err(_) => return true,
                Ok(_) => {}
            }
        }
    }

    fn has(lines: &[String], needle: &str) -> bool {
        lines.iter().any(|l| l.contains(needle))
    }

    /// The whole story of the section in a headless window: off by default, the refusals, the prompt, on, the device list, revoke, off.
    /// Temporary database (a file under the temp dir); the real data directory is never opened.
    #[gpui::test]
    fn the_section_turns_on_and_off_lists_devices_and_revokes(cx: &mut gpui::TestAppContext) {
        let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        cx.update(gpui::component::init);
        let dir = moe_tmp::TempPath::dir("settings-remote-546");
        let auth = Auth::new(moe_db::Db::open(&dir.path().join("moe.db")).unwrap(), system_clock(), AuthConfig::default(), None);
        let prompt = Arc::new(Fake(Mutex::new(LocalAuthResult::Cancelled), AtomicUsize::new(0)));
        let remote = Remote::new(auth.clone(), moe_host::hub::Hub::default(), Arc::new(Vec::new), 0, prompt.clone(), true);
        let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote.clone(), Arc::new(I18n::new(Lang::En))));
        let lines = |vcx: &mut gpui::VisualTestContext| section.read_with(vcx, |s, _| s.lines());

        // Off by default; the screen says that a control device can run commands here, and that nobody is paired.
        let l = lines(vcx);
        assert_eq!(l[0], "Off");
        assert!(has(&l, "can run commands on this machine") && has(&l, "No paired devices."), "{l:?}");

        // No device: a clear message, and the prompt is not even shown.
        section.update(vcx, RemoteSection::turn_on);
        vcx.run_until_parked();
        let l = lines(vcx);
        assert!(has(&l, "No device is paired") && l[0] == "Off", "{l:?}");
        assert_eq!(prompt.1.load(Ordering::SeqCst), 0);

        // A device is paired; the prompt is cancelled: nothing turns on, and the preference is not saved as on.
        let token = pair(&auth, "phone");
        section.update(vcx, RemoteSection::turn_on);
        vcx.run_until_parked();
        let l = lines(vcx);
        assert!(has(&l, "Authentication was cancelled. Nothing was turned on.") && l[0] == "Off", "{l:?}");
        assert!(!section.read_with(vcx, |s, _| s.is_on()) && !remote_enabled());
        assert_eq!(prompt.1.load(Ordering::SeqCst), 1);
        // A failure of the prompt says why, and also leaves it off.
        *prompt.0.lock().unwrap() = LocalAuthResult::Failed("no passcode set".into());
        section.update(vcx, RemoteSection::turn_on);
        vcx.run_until_parked();
        assert!(has(&lines(vcx), "no passcode set"));
        assert!(!section.read_with(vcx, |s, _| s.is_on()));

        // Approved: on, loopback, listed with its scope; the preference is saved.
        *prompt.0.lock().unwrap() = LocalAuthResult::Approved;
        section.update(vcx, RemoteSection::turn_on);
        vcx.run_until_parked();
        let l = lines(vcx);
        assert!(l[0].starts_with("On, listening on 127.0.0.1:"), "{l:?}");
        assert!(has(&l, "phone · control: can run commands on this machine"), "{l:?}");
        assert!(remote_enabled());
        let addr = remote.addr().unwrap();
        let mut ws = open(addr, &token);

        // Revoking the only device closes its socket now, and the listener with it.
        let id = section.read_with(vcx, |s, _| s.rows()[0].id.clone());
        section.update(vcx, |s, cx| s.revoke(&id, cx));
        assert!(closed(&mut ws), "the revoked device lost its open connection");
        let l = lines(vcx);
        assert!(l[0] == "Off" && has(&l, "Revoked phone") && has(&l, "No paired devices."), "{l:?}");
        assert!(!remote_enabled());

        // Turn on again with a second device, then off: the sockets close and the port stops answering.
        let token = pair(&auth, "laptop");
        section.update(vcx, RemoteSection::turn_on);
        vcx.run_until_parked();
        let addr = remote.addr().expect("on again");
        let mut ws = open(addr, &token);
        section.update(vcx, RemoteSection::turn_off);
        assert!(closed(&mut ws));
        assert_eq!(lines(vcx)[0], "Off");
        assert!(TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(500)).is_err());
        assert!(!remote_enabled());
        // A frame draws.
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0);
    }

    #[gpui::test]
    fn the_texts_exist_in_both_languages_and_a_new_start_is_off_with_a_hint(cx: &mut gpui::TestAppContext) {
        let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        cx.update(gpui::component::init);
        let dir = moe_tmp::TempPath::dir("settings-remote-546-pt");
        let auth = Auth::new(moe_db::Db::open(&dir.path().join("moe.db")).unwrap(), system_clock(), AuthConfig::default(), None);
        pair(&auth, "tablet");
        let prompt = Arc::new(Fake(Mutex::new(LocalAuthResult::Approved), AtomicUsize::new(0)));
        let remote = Remote::new(auth, moe_host::hub::Hub::default(), Arc::new(Vec::new), 0, prompt, true);
        // The preference says "on" from the last run; a new section is still off and says so.
        moe_host::settings::set_remote_enabled(true);
        let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote.clone(), Arc::new(I18n::new(Lang::PtBr))));
        let l = section.read_with(vcx, |s, _| s.lines());
        assert_eq!(l[0], "Desligado");
        assert!(has(&l, "Estava ligado antes do último reinício") && has(&l, "pode executar comandos nesta máquina"), "{l:?}");
        assert!(remote.addr().is_none(), "a stored 'on' opens nothing");
        for lang in [Lang::En, Lang::PtBr] {
            let i = I18n::new(lang);
            for id in [
                "set-remote", "set-remote-hint", "set-remote-warning", "set-remote-state-on", "set-remote-state-off", "set-remote-turn-on", "set-remote-turn-off", "set-remote-asking", "set-remote-was-on",
                "set-remote-no-device", "set-remote-cancelled", "set-remote-auth-failed", "set-remote-bind-failed", "set-remote-unavailable", "set-remote-already-on", "set-remote-devices", "set-remote-devices-none",
                "set-remote-device", "set-remote-scope-control", "set-remote-scope-read", "set-remote-seen-never", "set-remote-seen", "set-remote-revoke", "set-remote-revoked", "set-remote-revoked-last",
                "set-remote-revoke-failed",
            ] {
                assert_ne!(i.t(id), id, "{id} missing in {}", lang.code());
            }
        }
        assert_eq!(vcx.update(gpui::Window::simulate_next_frame), 0);
        moe_host::settings::set_remote_enabled(false);
    }
}
