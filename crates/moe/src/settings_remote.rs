//! Settings → Remote (card #546, ADR 0049 section 7.1, ADR 0064; the new look of card #749): the switch that accepts connections, the
//! paired devices with their scope, last access, scope change and revoke, the browser's Origin allowlist as read-only text (ADR 0101), and
//! the pairing panel (a one-time code with its QR and a countdown).
//!
//! The rules live in `moe_daemon`: [`Remote`] owns the listener, revoke and the scope change (`Auth::grant`, as `moe-daemon grant`), and a
//! pairing is the same [`PairingWindow`] that `moe-daemon pair` opens. This file is only the screen; it adds no way in. The listener is off
//! at every start. Turning it on asks the system for Touch ID or the password first (off the UI thread), and a cancel or a failure leaves
//! everything off. [`RemoteSection::lines`] is the whole text of the screen as data, so a headless test can read it.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use gpui::component::button::Button;
use gpui::component::switch::Switch;
use gpui::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui::{
    AnyElement, AppContext as _, ClipboardItem, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Task,
    Window, div, prelude::FluentBuilder as _, px,
};
use moe_core::ph;
use moe_daemon::auth::DeviceView;
use moe_daemon::cli::{PairingWindow, qr_modules};
use moe_daemon::policy::Scope;
use moe_daemon::remote::{EnableError, Remote};
use moe_host::settings::{remote_enabled, set_remote_enabled};
use moe_i18n::I18n;
use moe_ui::kit::icon;
use moe_ui::scale::{RAD_MD, RAD_SM, SP_1, SP_2, SP_3, SP_4, TXT_BASE, TXT_MD, TXT_SM};

use crate::theme::Pal;

/// What the last action said, shown under the switch until the next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Refused(RefusedWhy),
    Revoked { name: String, last: bool },
    RevokeFailed(String),
    Granted { name: String, scope: Scope },
    GrantFailed(String),
    PairFailed(String),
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
    pub name: String,
    /// "last access: …"
    pub seen: String,
    pub control: bool,
    /// The whole row as one line, for the test and for screen readers.
    pub text: String,
}

/// Where a pairing panel is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairState {
    /// The code is out and no device used it yet.
    Waiting,
    /// A device paired with it: its name and scope. The listener is closed.
    Paired { name: String, scope: Scope },
    /// Two minutes passed; the listener is closed.
    Expired,
}

/// The pairing panel: the scope picked, the open window (code, listener) and what happened.
pub struct Pairing {
    pub scope: Scope,
    window: Option<PairingWindow>,
    /// The code as it was shown, kept after the window closes so the panel does not jump.
    code: String,
    /// The QR of the window's URI: width and dark modules.
    qr: Option<(usize, Vec<bool>)>,
    expires_at_ms: u64,
    /// Devices that were paired before this code: a new id is the one that used it.
    known: HashSet<String>,
    pub state: PairState,
}

impl Pairing {
    #[cfg(test)]
    pub fn code(&self) -> &str {
        &self.code
    }

    #[cfg(test)]
    /// The listener's address while the window is open.
    pub fn addr(&self) -> Option<std::net::SocketAddr> {
        self.window.as_ref().map(PairingWindow::addr)
    }
}

/// `m:ss` until the code expires.
pub fn countdown(now_ms: u64, expires_at_ms: u64) -> String {
    let s = expires_at_ms.saturating_sub(now_ms).div_ceil(1000);
    format!("{}:{:02}", s / 60, s % 60)
}

/// The code in the panel: the groups of five with spaces, three to a line.
pub fn code_lines(code: &str) -> Vec<String> {
    let groups: Vec<&str> = code.split('-').collect();
    groups.chunks(3).map(|c| c.join(" ")).collect()
}

/// Reads the browser's Origin allowlist (ADR 0101) when the page draws. Read-only: the screen never writes it.
pub type OriginsFn = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// The allowlist the daemon itself reads: the environment plus `web.conf` in the data directory.
pub fn configured_origins() -> OriginsFn {
    let policy = moe_daemon::browser::configured(moe_db::data_dir());
    Arc::new(move || policy().origins)
}

pub struct RemoteSection {
    remote: Arc<Remote>,
    i18n: Arc<I18n>,
    origins: OriginsFn,
    asking: bool,
    notice: Option<Notice>,
    /// The preference as it was when the app started: "it was on before the last restart" (the listener itself is off).
    was_on_at_start: bool,
    pairing: Option<Pairing>,
    /// The one-second tick of an open pairing panel (countdown and "did a device use the code").
    _tick: Option<Task<()>>,
}

impl RemoteSection {
    pub fn new(remote: Arc<Remote>, i18n: Arc<I18n>, origins: OriginsFn) -> Self {
        Self { remote, i18n, origins, asking: false, notice: None, was_on_at_start: remote_enabled(), pairing: None, _tick: None }
    }

    pub fn set_i18n(&mut self, i18n: Arc<I18n>) {
        self.i18n = i18n;
    }

    pub fn is_on(&self) -> bool {
        self.remote.addr().is_some()
    }

    #[cfg(test)]
    pub fn pairing(&self) -> Option<&Pairing> {
        self.pairing.as_ref()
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
        let name = self.name_of(id);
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

    /// The scope badge: control ↔ read, through `Remote::grant` (the host's own grant, audited).
    pub fn toggle_scope(&mut self, id: &str, cx: &mut Context<Self>) {
        let name = self.name_of(id);
        let Some(now) = self.remote.devices().into_iter().find(|d| d.id == id).map(|d| d.scope) else { return };
        let to = if now == Scope::Control { Scope::Read } else { Scope::Control };
        self.notice = Some(match self.remote.grant(id, to) {
            Ok(d) => Notice::Granted { name, scope: d.scope },
            Err(e) => {
                tracing::warn!(device = id, error = ?e, "scope change from Settings failed");
                Notice::GrantFailed(name)
            }
        });
        cx.notify();
    }

    fn name_of(&self, id: &str) -> String {
        self.remote.devices().into_iter().find(|d| d.id == id).map_or_else(|| id.to_string(), |d| d.name)
    }

    /// "Pair device…": opens a pairing window with `scope` (control by default, as ADR 0064 says) and starts the panel's tick.
    pub fn open_pairing(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.pairing = None;
        match self.remote.open_pairing(scope) {
            Ok(window) => {
                let known = self.remote.devices().into_iter().map(|d| d.id).collect();
                let code = window.code().to_string();
                let qr = qr_modules(&window.uri());
                let expires_at_ms = window.expires_at_ms();
                self.pairing = Some(Pairing { scope, window: Some(window), code, qr, expires_at_ms, known, state: PairState::Waiting });
                self.notice = None;
                self.start_tick(cx);
            }
            Err(e) => {
                tracing::warn!(error = %e, "pairing window did not open");
                self.notice = Some(Notice::PairFailed(e));
            }
        }
        cx.notify();
    }

    /// The scope cards of the panel: a code is tied to its scope, so picking the other one makes a new code.
    pub fn pick_pair_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.pairing.as_ref().is_some_and(|p| p.scope != scope || p.state != PairState::Waiting) {
            self.open_pairing(scope, cx);
        }
    }

    /// "Cancel" or ×: closes the listener with the panel.
    pub fn close_pairing(&mut self, cx: &mut Context<Self>) {
        self.pairing = None;
        self._tick = None;
        cx.notify();
    }

    fn start_tick(&mut self, cx: &mut Context<Self>) {
        self._tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(open) = this.update(cx, |s, cx| {
                    s.check_pairing();
                    cx.notify();
                    s.pairing.as_ref().is_some_and(|p| p.state == PairState::Waiting)
                }) else {
                    return;
                };
                if !open {
                    return;
                }
            }
        }));
    }

    /// Did a new device use the code, or did it expire? Either way the listener closes, as `moe-daemon pair` does.
    pub fn check_pairing(&mut self) {
        let now = self.remote.now_ms();
        let devices = self.remote.devices();
        let Some(p) = self.pairing.as_mut().filter(|p| p.state == PairState::Waiting) else { return };
        if let Some(d) = devices.iter().find(|d| !p.known.contains(&d.id)) {
            tracing::info!(device = %d.id, "a device paired from the Settings panel");
            p.state = PairState::Paired { name: d.name.clone(), scope: d.scope };
            p.window = None;
        } else if now >= p.expires_at_ms {
            p.state = PairState::Expired;
            p.window = None;
        }
    }

    fn seen_text(&self, d: &DeviceView, now: i64) -> String {
        let i = &self.i18n;
        if d.last_seen <= 0 || d.last_seen == d.created_at && d.last_addr.is_none() {
            return i.t("set-remote-seen-never");
        }
        let secs = (now - d.last_seen).max(0);
        let when = match secs {
            0..=119 => i.t("set-remote-ago-now"),
            120..=3599 => i.ta("set-remote-ago-min", &[("n", (secs / 60).into())]),
            3600..=86_399 => i.ta("set-remote-ago-h", &[("n", (secs / 3600).into())]),
            86_400..=172_799 => i.t("set-remote-ago-yesterday"),
            _ => i.ta("set-remote-ago-days", &[("n", (secs / 86_400).into())]),
        };
        i.ta("set-remote-seen", &[("when", when.into())])
    }

    fn scope_text(&self, s: Scope) -> String {
        self.i18n.t(match s {
            Scope::Control => "set-remote-scope-control",
            Scope::Read => "set-remote-scope-read",
        })
    }

    pub fn rows(&self) -> Vec<DeviceRow> {
        let now = moe_db::now();
        self.remote
            .devices()
            .iter()
            .map(|d| {
                let seen = self.seen_text(d, now);
                let text = format!("{} · {} · {}", d.name, self.scope_text(d.scope), seen);
                DeviceRow { id: d.id.clone(), name: d.name.clone(), seen, control: d.scope == Scope::Control, text }
            })
            .collect()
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
            Notice::Granted { name, scope } => i.ta("set-remote-granted", &[("name", name.clone().into()), ("scope", self.scope_text(*scope).into())]),
            Notice::GrantFailed(name) => i.ta("set-remote-grant-failed", &[("name", name.clone().into())]),
            Notice::PairFailed(why) => i.ta("set-remote-pair-failed", &[("why", why.clone().into())]),
        }
    }

    /// The switch's second line: where it listens when on, the rule when off.
    fn state_line(&self) -> String {
        match self.remote.addr() {
            Some(a) => self.i18n.ta("set-remote-state-on", &[("addr", a.to_string().into())]),
            None => self.i18n.t("set-remote-state-off"),
        }
    }

    /// What goes between the switch and the list: the prompt wait, the "was on before the restart" hint, the last action's result.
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

    fn pair_status(&self, p: &Pairing) -> String {
        let i = &self.i18n;
        match &p.state {
            PairState::Waiting => format!("{} · {}", i.t("set-pair-none-yet"), i.t("set-pair-waiting")),
            PairState::Paired { name, scope } => i.ta("set-pair-done", &[("name", name.clone().into()), ("scope", self.scope_text(*scope).into())]),
            PairState::Expired => i.t("set-pair-expired"),
        }
    }

    #[cfg(test)]
    fn pair_lines(&self, p: &Pairing) -> Vec<String> {
        let i = &self.i18n;
        let mut v = vec![i.t("set-pair-title"), i.t("set-pair-hint"), i.t("set-pair-what"), i.t("set-pair-control"), i.t("set-pair-control-d"), i.t("set-pair-read"), i.t("set-pair-read-d")];
        if p.state == PairState::Waiting {
            v.push(i.t("set-pair-point"));
            v.extend(code_lines(&p.code));
            v.push(i.ta("set-pair-expires", &[("left", countdown(self.remote.now_ms(), p.expires_at_ms).into())]));
            v.push(i.t("set-pair-name"));
            v.push(i.t("set-pair-name-d"));
        }
        v.push(self.pair_status(p));
        v.push(i.t("set-pair-later"));
        v.push(i.t("set-pair-cancel"));
        v.push(i.t("set-pair-again"));
        v
    }

    #[cfg(test)]
    /// Every line of text the section shows, top to bottom (the headless test reads this; `render` draws the same strings).
    pub fn lines(&self) -> Vec<String> {
        let i = &self.i18n;
        if let Some(p) = &self.pairing {
            return self.pair_lines(p);
        }
        let mut v = vec![i.t("set-remote-pair"), i.t("set-remote-conn"), i.t("set-remote-accept"), self.state_line()];
        v.extend(self.notes());
        v.push(i.t("set-remote-warning"));
        v.push(i.t("set-remote-devices"));
        v.push(i.ta("set-remote-idle", &[("days", self.remote.idle_days().into())]));
        let rows = self.rows();
        if rows.is_empty() {
            v.push(i.t("set-remote-devices-none"));
        }
        for r in rows {
            v.push(r.text);
            v.push(i.t("set-remote-revoke"));
        }
        v.push(i.t("set-remote-origins"));
        v.push(i.t("set-remote-origins-d"));
        let origins = (self.origins)();
        if origins.is_empty() {
            v.push(i.t("set-remote-origins-none"));
        }
        v.extend(origins);
        v.push(i.t("set-remote-origins-edit"));
        v
    }

    fn group_title(title: String, hint: Option<String>, p: &Pal) -> impl IntoElement {
        h_flex()
            .w_full()
            .justify_between()
            .gap(px(SP_3))
            .pt(px(SP_3))
            .pb(px(SP_1))
            .child(div().text_size(px(TXT_MD)).font_weight(FontWeight::MEDIUM).text_color(p.muted).child(title))
            .when_some(hint, |d, h| d.child(div().min_w_0().truncate().text_size(px(TXT_SM)).text_color(p.subtle).child(h)))
    }

    fn card(p: &Pal) -> gpui::Div {
        v_flex().w_full().rounded(px(RAD_MD)).border_1().border_color(p.border).bg(p.card).px(px(SP_4))
    }

    fn scope_badge(&self, n: usize, control: bool, id: String, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let (bg, fg) = if control { (p.acc.opacity(0.16), p.acc) } else { (p.fill, p.subtle) };
        let label = self.scope_short(control);
        let tip = self.i18n.t(if control { "set-remote-make-read" } else { "set-remote-make-control" });
        div()
            .id(("remote-scope", n))
            .debug_selector(move || format!("remote-scope-{n}"))
            .px(px(7.))
            .py(px(2.))
            .rounded(px(RAD_SM))
            .bg(bg)
            .text_size(px(TXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .cursor_pointer()
            .hover(|s| s.opacity(0.8))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |s, _, _, cx| s.toggle_scope(&id, cx)))
            .child(label)
    }

    fn scope_short(&self, control: bool) -> String {
        self.i18n.t(if control { "set-remote-badge-control" } else { "set-remote-badge-read" })
    }

    fn render_main(&self, p: &Pal, mono: gpui::SharedString, cx: &mut Context<Self>) -> AnyElement {
        let i = self.i18n.clone();
        let on = self.is_on();
        let pair_btn = div().debug_selector(|| "remote-pair".into()).child(
            Button::new("remote-pair").small().label(i.t("set-remote-pair")).on_click(cx.listener(|s, _, _, cx| s.open_pairing(Scope::Control, cx))),
        );
        let switch = div().debug_selector(|| "remote-switch".into()).child(Switch::new("remote-switch").checked(on).disabled(self.asking).on_click(cx.listener(|s, v: &bool, _, cx| {
            if *v { s.turn_on(cx) } else { s.turn_off(cx) }
        })));
        let mut col = v_flex().w_full().gap(px(SP_1)).child(h_flex().w_full().justify_end().child(pair_btn));
        col = col.child(Self::group_title(i.t("set-remote-conn"), None, p)).child(
            Self::card(p).py(px(SP_3)).child(
                h_flex()
                    .gap(px(SP_3))
                    .items_center()
                    .child(v_flex().flex_1().min_w_0().child(div().text_size(px(TXT_BASE)).child(i.t("set-remote-accept"))).child(div().text_size(px(TXT_SM)).text_color(p.subtle).child(self.state_line())))
                    .child(switch),
            ),
        );
        for t in self.notes() {
            col = col.child(div().debug_selector(|| "remote-note".into()).text_size(px(TXT_SM)).text_color(p.muted).child(t));
        }
        col = col.child(div().text_size(px(TXT_SM)).text_color(p.red).child(i.t("set-remote-warning")));

        col = col.child(Self::group_title(i.t("set-remote-devices"), Some(i.ta("set-remote-idle", &[("days", self.remote.idle_days().into())])), p));
        let rows = self.rows();
        let mut list = Self::card(p);
        if rows.is_empty() {
            list = list.child(div().py(px(SP_3)).text_size(px(TXT_MD)).text_color(p.subtle).child(i.t("set-remote-devices-none")));
        }
        let count = rows.len();
        for (n, r) in rows.into_iter().enumerate() {
            let id = r.id.clone();
            let revoke = div().debug_selector(move || format!("remote-revoke-{n}")).child(
                Button::new(("remote-revoke", n)).small().label(i.t("set-remote-revoke")).on_click(cx.listener(move |s, _, _, cx| s.revoke(&id, cx))),
            );
            let badge = self.scope_badge(n, r.control, r.id.clone(), p, cx);
            list = list.child(
                h_flex()
                    .debug_selector(move || format!("remote-device-{n}"))
                    .gap(px(SP_3))
                    .py(px(SP_2))
                    .items_center()
                    .when(n + 1 < count, |d| d.border_b_1().border_color(p.line))
                    .child(icon(ph!("laptop"), 16., p.muted))
                    .child(v_flex().flex_1().min_w_0().child(div().truncate().text_size(px(TXT_BASE)).child(r.name)).child(div().text_size(px(TXT_SM)).text_color(p.subtle).child(r.seen)))
                    .child(badge)
                    .child(revoke),
            );
        }
        col = col.child(list);

        // The browser's allowlist is shown, never edited here (ADR 0101; web.conf is the operator's file).
        col = col.child(Self::group_title(i.t("set-remote-origins"), Some(i.t("set-remote-origins-d")), p));
        let origins = (self.origins)();
        let mut olist = Self::card(p).debug_selector(|| "remote-origins".into());
        if origins.is_empty() {
            olist = olist.child(div().py(px(SP_3)).text_size(px(TXT_MD)).text_color(p.subtle).child(i.t("set-remote-origins-none")));
        }
        let ocount = origins.len();
        for (n, o) in origins.into_iter().enumerate() {
            olist = olist.child(
                h_flex()
                    .gap(px(SP_3))
                    .py(px(SP_2))
                    .items_center()
                    .when(n + 1 < ocount, |d| d.border_b_1().border_color(p.line))
                    .child(icon(ph!("shield"), 13., p.subtle))
                    .child(div().min_w_0().truncate().font_family(mono.clone()).text_size(px(TXT_MD)).child(o)),
            );
        }
        col = col.child(olist).child(div().text_size(px(TXT_SM)).text_color(p.subtle).child(i.t("set-remote-origins-edit")));
        col.into_any_element()
    }

    fn scope_card(&self, scope: Scope, picked: bool, p: &Pal, cx: &mut Context<Self>) -> impl IntoElement {
        let i = &self.i18n;
        let (title, desc, key) = match scope {
            Scope::Control => (i.t("set-pair-control"), i.t("set-pair-control-d"), "control"),
            Scope::Read => (i.t("set-pair-read"), i.t("set-pair-read-d"), "read"),
        };
        h_flex()
            .id(key)
            .debug_selector(move || format!("pair-scope-{key}"))
            .flex_1()
            .items_start()
            .gap(px(SP_2))
            .p(px(SP_3))
            .rounded(px(RAD_MD))
            .border_1()
            .border_color(if picked { p.text } else { p.border })
            .when(picked, |d| d.bg(p.hover))
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, _, cx| s.pick_pair_scope(scope, cx)))
            // The radio is drawn, not an icon: a ring, filled in the middle when picked.
            .child(
                div()
                    .flex_none()
                    .mt(px(2.))
                    .size(px(14.))
                    .rounded_full()
                    .border_1()
                    .border_color(if picked { p.text } else { p.subtle })
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(picked, |d| d.child(div().size(px(6.)).rounded_full().bg(p.text))),
            )
            .child(v_flex().min_w_0().child(div().text_size(px(TXT_BASE)).child(title)).child(div().text_size(px(TXT_SM)).text_color(p.subtle).child(desc)))
    }

    fn qr(&self, pr: &Pairing) -> AnyElement {
        // The QR is drawn black on white whatever the theme: a camera reads it best that way.
        let Some((w, dark)) = pr.qr.as_ref() else { return div().into_any_element() };
        let cell = (150. / *w as f32).floor().max(1.);
        let mut grid = v_flex();
        for row in dark.chunks(*w) {
            grid = grid.child(h_flex().children(row.iter().map(|d| div().size(px(cell)).when(*d, |c| c.bg(gpui::black())))));
        }
        div().debug_selector(|| "pair-qr".into()).flex_none().p(px(SP_2)).rounded(px(RAD_SM)).bg(gpui::white()).child(grid).into_any_element()
    }

    fn render_pairing(&self, pr: &Pairing, p: &Pal, mono: gpui::SharedString, cx: &mut Context<Self>) -> AnyElement {
        let i = self.i18n.clone();
        let close = div().id("pair-close").debug_selector(|| "pair-close".into()).cursor_pointer().on_click(cx.listener(|s, _, _, cx| s.close_pairing(cx))).child(icon(ph!("x"), 14., p.subtle));
        let mut col = v_flex()
            .debug_selector(|| "pair-panel".into())
            .w_full()
            .gap(px(SP_3))
            .p(px(SP_4))
            .rounded(px(RAD_MD))
            .border_1()
            .border_color(p.border)
            .bg(p.card)
            .shadow(p.card_shadow())
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .child(v_flex().child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(i.t("set-pair-title"))).child(div().text_size(px(TXT_MD)).text_color(p.muted).child(i.t("set-pair-hint"))))
                    .child(close),
            )
            .child(div().text_size(px(TXT_MD)).text_color(p.muted).child(i.t("set-pair-what")))
            .child(h_flex().gap(px(SP_2)).child(self.scope_card(Scope::Control, pr.scope == Scope::Control, p, cx)).child(self.scope_card(Scope::Read, pr.scope == Scope::Read, p, cx)));
        if pr.state == PairState::Waiting {
            let code = pr.code.clone();
            let copy = div()
                .id("pair-copy")
                .debug_selector(|| "pair-copy".into())
                .cursor_pointer()
                .tooltip({
                    let t = i.t("set-pair-copy");
                    move |window, cx| gpui::component::tooltip::Tooltip::new(t.clone()).build(window, cx)
                })
                .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(code.clone())))
                .child(icon(ph!("copy-simple"), 14., p.subtle));
            let code_box = h_flex()
                .debug_selector(|| "pair-code".into())
                .items_center()
                .justify_between()
                .gap(px(SP_2))
                .p(px(SP_3))
                .rounded(px(RAD_MD))
                .bg(p.code_bg)
                .child(v_flex().font_family(mono).text_size(px(TXT_BASE)).children(code_lines(&pr.code)))
                .child(copy);
            let left = countdown(self.remote.now_ms(), pr.expires_at_ms);
            col = col.child(
                h_flex().gap(px(SP_4)).items_start().child(self.qr(pr)).child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(SP_2))
                        .child(div().text_size(px(TXT_MD)).child(i.t("set-pair-point")))
                        .child(code_box)
                        .child(h_flex().gap(px(SP_1)).items_center().text_size(px(TXT_SM)).text_color(p.muted).child(icon(ph!("clock"), 12., p.muted)).child(i.ta("set-pair-expires", &[("left", left.into())])))
                        .child(v_flex().child(div().text_size(px(TXT_MD)).child(i.t("set-pair-name"))).child(div().text_size(px(TXT_SM)).text_color(p.subtle).child(i.t("set-pair-name-d")))),
                ),
            );
        }
        let dot = match &pr.state {
            PairState::Waiting => p.amber,
            PairState::Paired { .. } => p.green,
            PairState::Expired => p.subtle,
        };
        col = col
            .child(
                h_flex()
                    .debug_selector(|| "pair-status".into())
                    .gap(px(SP_2))
                    .items_center()
                    .p(px(SP_3))
                    .rounded(px(RAD_MD))
                    .border_1()
                    .border_color(p.border)
                    .child(icon(ph!("laptop"), 15., p.muted))
                    .child(div().flex_1().min_w_0().text_size(px(TXT_BASE)).child(self.pair_status(pr)))
                    .child(div().size(px(7.)).rounded_full().bg(dot)),
            )
            .child(div().text_size(px(TXT_SM)).text_color(p.subtle).child(i.t("set-pair-later")))
            .child(
                h_flex()
                    .justify_end()
                    .gap(px(SP_2))
                    .child(div().debug_selector(|| "pair-cancel".into()).child(Button::new("pair-cancel").small().label(i.t("set-pair-cancel")).on_click(cx.listener(|s, _, _, cx| s.close_pairing(cx)))))
                    .child({
                        let scope = pr.scope;
                        div().debug_selector(|| "pair-again".into()).child(Button::new("pair-again").small().label(i.t("set-pair-again")).on_click(cx.listener(move |s, _, _, cx| s.open_pairing(scope, cx))))
                    }),
            );
        col.into_any_element()
    }
}

impl Render for RemoteSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let mono = cx.theme().mono_font_family.clone();
        let body = match self.pairing.take() {
            Some(pr) => {
                let el = self.render_pairing(&pr, &p, mono, cx);
                self.pairing = Some(pr);
                el
            }
            None => self.render_main(&p, mono, cx),
        };
        div().debug_selector(|| "remote-section".into()).w_full().text_color(p.text).child(body)
    }
}

/// The Settings item: the section as an entity, created once, whose texts follow the language of the window.
pub fn item(w: &mut crate::app::Moe, i: &Arc<I18n>, cx: &mut Context<crate::app::Moe>) -> gpui::component::setting::SettingItem {
    use gpui::component::setting::SettingItem;
    let view = match w.settings_shell.remote_ui.clone() {
        Some(v) => {
            v.update(cx, |s, _| s.set_i18n(i.clone()));
            Some(v)
        }
        None => match w.remote() {
            Ok(remote) => {
                let v = cx.new(|_| RemoteSection::new(remote, i.clone(), configured_origins()));
                w.settings_shell.remote_ui = Some(v.clone());
                Some(v)
            }
            Err(e) => {
                tracing::warn!(error = %e, "remote access section unavailable");
                None
            }
        },
    };
    let broken = i.t("set-remote-unavailable");
    // A whole page of its own (card #749): the item is the section, with no title row of the library's.
    SettingItem::render(move |_, _, _| match view.clone() {
        Some(v) => div().debug_selector(|| "remote-page".into()).w_full().child(v).into_any_element(),
        None => div().debug_selector(|| "remote-page".into()).text_size(px(12.)).child(broken.clone()).into_any_element(),
    })
    .keywords([i.t("set-remote"), i.t("set-remote-devices"), i.t("set-remote-pair")])
}

#[cfg(test)]
#[path = "settings_remote_tests.rs"]
mod tests;
