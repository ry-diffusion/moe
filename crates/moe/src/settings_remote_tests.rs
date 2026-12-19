//! Settings → Remote, headless (cards #546 and #749). Temporary databases under the temp dir; the real data directory is never opened.
//! Every device and address here is made up.

use std::net::{IpAddr, Ipv4Addr, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::remote::{LocalAuth, LocalAuthResult};
use moe_i18n::Lang;
use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use tungstenite::Message;
use tungstenite::client::IntoClientRequest as _;

use super::*;

/// The stored preference is one value per process: the tests that touch it run one at a time.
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

/// A device pairs the way a phone does: over the pairing listener's WebSocket, with the code the panel shows.
fn pair_over_the_wire(addr: std::net::SocketAddr, code: &str, name: &str) -> moe_proto::pair::Paired {
    let tcp = TcpStream::connect(addr).unwrap();
    tcp.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    let (mut ws, _) = tungstenite::client(format!("ws://{addr}/v1/pair"), tcp).unwrap();
    ws.send(Message::Binary(PairFrame { pair: PairRequest { code: code.to_string(), name: name.into() } }.to_wire().unwrap().into())).unwrap();
    loop {
        if let Message::Binary(b) = ws.read().unwrap() {
            return PairedFrame::from_wire(&b).unwrap().paired;
        }
    }
}

fn frame(vcx: &mut gpui::VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.run_until_parked();
}

fn click(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    frame(vcx);
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    frame(vcx);
}

fn has(lines: &[String], needle: &str) -> bool {
    lines.iter().any(|l| l.contains(needle))
}

fn origins(list: &[&str]) -> OriginsFn {
    let list: Vec<String> = list.iter().map(|s| (*s).to_string()).collect();
    Arc::new(move || list.clone())
}

fn rig(name: &str, prompt: LocalAuthResult) -> (moe_tmp::TempPath, Arc<Auth>, Arc<Remote>, Arc<Fake>) {
    let dir = moe_tmp::TempPath::dir(name);
    let auth = Auth::new(moe_db::Db::open(&dir.path().join("moe.db")).unwrap(), system_clock(), AuthConfig::default(), None);
    let prompt = Arc::new(Fake(Mutex::new(prompt), AtomicUsize::new(0)));
    let remote = Remote::new(auth.clone(), moe_host::hub::Hub::default(), Arc::new(Vec::new), 0, prompt.clone(), true);
    (dir, auth, remote, prompt)
}

/// The whole story of the switch in a headless window: off by default, the refusals, the prompt, on, the device list, revoke, off.
#[gpui::test]
fn the_section_turns_on_and_off_lists_devices_and_revokes(cx: &mut gpui::TestAppContext) {
    let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.update(gpui::component::init);
    let (_dir, auth, remote, prompt) = rig("settings-remote-546", LocalAuthResult::Cancelled);
    let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote.clone(), Arc::new(I18n::new(Lang::En)), origins(&[])));
    let lines = |vcx: &mut gpui::VisualTestContext| section.read_with(vcx, |s, _| s.lines());

    // Off by default; the screen says that a control device can run commands here, and that nobody is paired.
    let l = lines(vcx);
    assert!(has(&l, "Only on this computer (127.0.0.1)"), "{l:?}");
    assert!(has(&l, "can run commands on this machine") && has(&l, "No paired devices."), "{l:?}");

    // No device: a clear message, and the prompt is not even shown.
    section.update(vcx, RemoteSection::turn_on);
    vcx.run_until_parked();
    let l = lines(vcx);
    assert!(has(&l, "No device is paired") && !section.read_with(vcx, |s, _| s.is_on()), "{l:?}");
    assert_eq!(prompt.1.load(Ordering::SeqCst), 0);

    // A device is paired; the prompt is cancelled: nothing turns on, and the preference is not saved as on.
    let token = pair(&auth, "Celular");
    section.update(vcx, RemoteSection::turn_on);
    vcx.run_until_parked();
    let l = lines(vcx);
    assert!(has(&l, "Authentication was cancelled. Nothing was turned on."), "{l:?}");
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
    assert!(has(&l, "Open on 127.0.0.1:"), "{l:?}");
    assert!(has(&l, "Celular · Control · "), "{l:?}");
    assert!(remote_enabled());
    let addr = remote.addr().unwrap();
    let mut ws = open(addr, &token);

    // Revoking the only device closes its socket now, and the listener with it.
    let id = section.read_with(vcx, |s, _| s.rows()[0].id.clone());
    section.update(vcx, |s, cx| s.revoke(&id, cx));
    assert!(closed(&mut ws), "the revoked device lost its open connection");
    let l = lines(vcx);
    assert!(!section.read_with(vcx, |s, _| s.is_on()) && has(&l, "Revoked Celular") && has(&l, "No paired devices."), "{l:?}");
    assert!(!remote_enabled());

    // Turn on again with a second device, then off: the sockets close and the port stops answering.
    let token = pair(&auth, "Tablet da sala");
    section.update(vcx, RemoteSection::turn_on);
    vcx.run_until_parked();
    let addr = remote.addr().expect("on again");
    let mut ws = open(addr, &token);
    section.update(vcx, RemoteSection::turn_off);
    assert!(closed(&mut ws));
    assert!(!section.read_with(vcx, |s, _| s.is_on()));
    assert!(TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(500)).is_err());
    assert!(!remote_enabled());
    frame(vcx);
}

/// Card #749: a device pairs with the code of the panel (the same window as `moe-daemon pair`), then its scope is changed and it is
/// revoked from the list. A live session of the device sees the new scope at once; after revoke its token is refused.
#[gpui::test]
fn a_device_pairs_from_the_panel_and_its_scope_changes_and_it_is_revoked(cx: &mut gpui::TestAppContext) {
    let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.update(gpui::component::init);
    let (_dir, auth, remote, _) = rig("settings-remote-749", LocalAuthResult::Approved);
    let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote.clone(), Arc::new(I18n::new(Lang::PtBr)), origins(&[])));
    let lines = |vcx: &mut gpui::VisualTestContext| section.read_with(vcx, |s, _| s.lines());

    // "Pair device…" opens the panel with Control picked, a code and a two-minute countdown.
    click(vcx, "remote-pair");
    let (code, addr) = section.read_with(vcx, |s, _| s.pairing().map(|p| (p.code().to_string(), p.addr().expect("the listener is open")))).expect("the panel is open");
    let l = lines(vcx);
    assert!(has(&l, "Parear aparelho") && has(&l, "aguardando o código") && (has(&l, "expira em 2:00") || has(&l, "expira em 1:59")), "{l:?}");
    assert!(addr.ip().is_loopback(), "the pairing listener is loopback only: {addr}");
    assert_eq!(code.len(), 31);
    // Picking Read makes a new code tied to that scope; the old listener closes.
    click(vcx, "pair-scope-read");
    let (code, new_addr, scope) = section.read_with(vcx, |s, _| s.pairing().map(|p| (p.code().to_string(), p.addr().unwrap(), p.scope))).unwrap();
    assert_eq!(scope, Scope::Read);
    assert!(TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(500)).is_err() || new_addr == addr);
    click(vcx, "pair-scope-control");
    let code = section.read_with(vcx, |s, _| s.pairing().map(|p| p.code().to_string())).unwrap_or(code);
    let addr = section.read_with(vcx, |s, _| s.pairing().and_then(Pairing::addr)).unwrap();

    // A device uses the code over the wire; the panel's tick sees it and closes the listener.
    let paired = pair_over_the_wire(addr, &code, "Tablet da sala");
    assert_eq!(paired.scope, "control");
    section.update(vcx, |s, cx| {
        s.check_pairing();
        cx.notify();
    });
    let l = lines(vcx);
    assert!(has(&l, "Tablet da sala entrou com o escopo Controle."), "{l:?}");
    assert!(TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(500)).is_err(), "the pairing listener closed after the code was used");
    click(vcx, "pair-cancel");
    assert!(section.read_with(vcx, |s, _| s.pairing().is_none()));

    // The list shows it with Control; a live session of it reads control.
    let l = lines(vcx);
    assert!(has(&l, "Tablet da sala · Controle · "), "{l:?}");
    let session = auth.authenticate(IpAddr::V4(Ipv4Addr::LOCALHOST), Some(&format!("Bearer {}", paired.token))).expect("the paired token is accepted");
    assert_eq!(session.scope_now().ok(), Some(Scope::Control));

    // The badge changes the scope through the host's grant: the store and the live session read Read now.
    click(vcx, "remote-scope-0");
    assert!(has(&lines(vcx), "Tablet da sala agora tem o escopo Leitura."));
    assert_eq!(auth.devices()[0].scope, Scope::Read);
    assert_eq!(session.scope_now().ok(), Some(Scope::Read), "a live session sees the new scope");
    assert!(moe_daemon::policy::refusal(Scope::Read, &moe_proto::Command::Steer { session_id: "s".into(), message: "x".into() }).is_some(), "and a read device is refused a write");
    click(vcx, "remote-scope-0");
    assert_eq!(auth.devices()[0].scope, Scope::Control);

    // Revoke from the list: the store forgets it, the live session is closed and the token no longer opens anything.
    click(vcx, "remote-revoke-0");
    assert!(has(&lines(vcx), "Tablet da sala revogado."));
    assert_eq!(auth.devices().len(), 0);
    assert!(session.is_closed() || session.scope_now().is_err(), "the live session ended with the revoke");
    assert!(auth.authenticate(IpAddr::V4(Ipv4Addr::LOCALHOST), Some(&format!("Bearer {}", paired.token))).is_err(), "the revoked token is refused");
}

/// The origins are listed as text only (ADR 0101): no field, no remove, no add, in both themes. An empty list says the browser is closed.
#[gpui::test]
fn the_origin_allowlist_is_read_only_text(cx: &mut gpui::TestAppContext) {
    let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.update(gpui::component::init);
    let (_dir, _auth, remote, _) = rig("settings-remote-749-origins", LocalAuthResult::Approved);
    let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote.clone(), Arc::new(I18n::new(Lang::PtBr)), origins(&["https://moe.example.com", "https://notebook.example.com"])));
    let l = section.read_with(vcx, |s, _| s.lines());
    assert!(has(&l, "https://moe.example.com") && has(&l, "https://notebook.example.com") && has(&l, "Só leitura aqui"), "{l:?}");
    for dark in [false, true] {
        vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
        frame(vcx);
        assert!(vcx.debug_bounds("remote-origins").is_some(), "the list is drawn (dark={dark})");
        for sel in ["origin-remove-0", "origin-add", "origin-input"] {
            assert!(vcx.debug_bounds(sel).is_none(), "{sel} is never drawn: the allowlist is not edited here");
        }
    }
    let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote, Arc::new(I18n::new(Lang::En)), origins(&[])));
    assert!(has(&section.read_with(vcx, |s, _| s.lines()), "No origin: no browser gets in."));
}

/// Both themes draw the list and the panel with the same geometry; the QR stays black on white.
#[gpui::test]
fn the_list_and_the_panel_draw_the_same_in_light_and_dark(cx: &mut gpui::TestAppContext) {
    let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.update(gpui::component::init);
    let (_dir, auth, remote, _) = rig("settings-remote-749-themes", LocalAuthResult::Approved);
    pair(&auth, "Celular");
    pair(&auth, "Navegador do notebook");
    auth.grant("Navegador do notebook", "read", &moe_daemon::auth::Actor::Host).unwrap();
    let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote, Arc::new(I18n::new(Lang::PtBr)), origins(&["https://moe.example.com"])));
    let mut seen = Vec::new();
    for dark in [false, true] {
        vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
        section.update(vcx, RemoteSection::close_pairing);
        frame(vcx);
        let list: Vec<_> = ["remote-switch", "remote-pair", "remote-device-0", "remote-device-1", "remote-scope-0", "remote-scope-1", "remote-revoke-1", "remote-origins"]
            .iter()
            .map(|sel| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn (dark={dark})")))
            .collect();
        section.update(vcx, |s, cx| s.open_pairing(Scope::Control, cx));
        frame(vcx);
        let panel: Vec<_> = ["pair-panel", "pair-scope-control", "pair-scope-read", "pair-qr", "pair-code", "pair-copy", "pair-status", "pair-cancel", "pair-again"]
            .iter()
            .map(|sel| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn (dark={dark})")))
            .collect();
        seen.push((list, panel));
    }
    assert_eq!(seen[0], seen[1], "light and dark lay the section out the same");
    let rows = section.read_with(vcx, |s, _| s.rows());
    assert_eq!(rows.iter().filter(|r| r.control).count(), 1, "one device is read, one is control: {rows:?}");
    section.update(vcx, RemoteSection::close_pairing);
}

#[test]
fn the_countdown_and_the_code_lines_read_as_the_design_shows() {
    assert_eq!(countdown(0, 120_000), "2:00");
    assert_eq!(countdown(18_000, 120_000), "1:42");
    assert_eq!(countdown(119_500, 120_000), "0:01");
    assert_eq!(countdown(130_000, 120_000), "0:00");
    assert_eq!(code_lines("EXMP2-L0CAL-7QK4M-9TZ3A-B6W8H-X"), vec!["EXMP2 L0CAL 7QK4M", "9TZ3A B6W8H X"]);
}

#[gpui::test]
fn the_texts_exist_in_both_languages_and_a_new_start_is_off_with_a_hint(cx: &mut gpui::TestAppContext) {
    let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cx.update(gpui::component::init);
    let (_dir, auth, remote, _) = rig("settings-remote-546-pt", LocalAuthResult::Approved);
    pair(&auth, "Tablet da sala");
    // The preference says "on" from the last run; a new section is still off and says so.
    moe_host::settings::set_remote_enabled(true);
    let (section, vcx) = cx.add_window_view(|_, _| RemoteSection::new(remote.clone(), Arc::new(I18n::new(Lang::PtBr)), origins(&[])));
    let l = section.read_with(vcx, |s, _| s.lines());
    assert!(has(&l, "Só neste computador (127.0.0.1)"), "{l:?}");
    assert!(has(&l, "Estava ligado antes do último reinício") && has(&l, "pode executar comandos nesta máquina"), "{l:?}");
    assert!(has(&l, "sem uso por 30 dias, o aparelho é removido") && has(&l, "Tablet da sala · Controle · último acesso: agora"), "{l:?}");
    assert!(remote.addr().is_none(), "a stored 'on' opens nothing");
    for lang in [Lang::En, Lang::PtBr] {
        let i = I18n::new(lang);
        for id in [
            "set-remote", "set-remote-page", "set-remote-hint", "set-remote-warning", "set-remote-pair", "set-remote-conn", "set-remote-accept", "set-remote-state-on", "set-remote-state-off",
            "set-remote-asking", "set-remote-was-on", "set-remote-no-device", "set-remote-cancelled", "set-remote-auth-failed", "set-remote-bind-failed", "set-remote-unavailable",
            "set-remote-already-on", "set-remote-devices", "set-remote-idle", "set-remote-devices-none", "set-remote-scope-control", "set-remote-scope-read", "set-remote-badge-control",
            "set-remote-badge-read", "set-remote-make-read", "set-remote-make-control", "set-remote-seen-never", "set-remote-seen", "set-remote-ago-now", "set-remote-ago-min",
            "set-remote-ago-h", "set-remote-ago-yesterday", "set-remote-ago-days", "set-remote-revoke", "set-remote-revoked", "set-remote-revoked-last", "set-remote-revoke-failed",
            "set-remote-granted", "set-remote-grant-failed", "set-remote-pair-failed", "set-remote-origins", "set-remote-origins-d", "set-remote-origins-none", "set-remote-origins-edit",
            "set-pair-title", "set-pair-hint", "set-pair-what", "set-pair-control", "set-pair-control-d", "set-pair-read", "set-pair-read-d", "set-pair-point", "set-pair-copy",
            "set-pair-expires", "set-pair-name", "set-pair-name-d", "set-pair-none-yet", "set-pair-waiting", "set-pair-done", "set-pair-expired", "set-pair-later", "set-pair-cancel",
            "set-pair-again",
        ] {
            assert_ne!(i.t(id), id, "{id} missing in {}", lang.code());
        }
    }
    frame(vcx);
    moe_host::settings::set_remote_enabled(false);
}
