//! Card #698: what the Settings panel does today, locked before it moves to `moe_ui::settings`. Every switch of the General and Work pages
//! sets the field the old window set, every page draws, and opening the panel never opens the daemon listener (ADR 0077: it is off at every
//! start, whatever the stored preference says).

use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::component::setting::SelectIndex;
use gpui::component::WindowExt;
use moe_daemon::auth::{Auth, AuthConfig, system_clock};
use moe_daemon::remote::{LocalAuth, LocalAuthResult, Remote};

use super::moe_rooted;
use crate::app::Moe;

fn moe(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Moe>, &mut gpui::VisualTestContext) {
    let (m, vcx) = moe_rooted(cx);
    m.update(vcx, |m, _| {
        let _ = m.remote.set(Err("test".into()));
        m.i18n = moe_i18n::I18n::new(moe_i18n::Lang::En);
    });
    (m, vcx)
}

fn frame(vcx: &mut gpui::VisualTestContext) {
    vcx.run_until_parked();
    vcx.update(gpui::Window::simulate_next_frame);
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.run_until_parked();
}

fn open(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext) {
    vcx.update(|window, cx| m.update(cx, |m, cx| m.open_settings(window, cx)));
    frame(vcx);
}

fn page(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, ix: usize) {
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("the panel is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    state.update_in(vcx, |s, _, cx| s.set_selected_index(SelectIndex { page_ix: ix, group_ix: None }, cx));
    frame(vcx);
    assert_eq!(state.read_with(vcx, |s, _| s.selected_index().page_ix), ix);
}

fn click(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    vcx.simulate_click(at.center(), gpui::Modifiers::none());
    frame(vcx);
}

#[gpui::test]
fn every_switch_of_the_general_and_work_pages_sets_its_field(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    open(&m, vcx);
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("the panel is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    type Get = fn(&Moe) -> bool;
    // The label each switch carries (the search narrows the page to it, so the switch is on screen however long the page is).
    let switches: [(&'static str, &'static str, Get); 8] = [
        ("switch-set-notifications", "set-notifications", |m| m.notifications),
        ("switch-set-progress-in-header", "set-progress-in-header", |m| m.toasts.header()),
        ("switch-set-thinking", "set-thinking", |m| m.thinking_expanded),
        ("switch-set-blast-radius", "set-blast-radius", |m| m.feat_blast_radius),
        ("switch-set-auto-archive", "set-auto-archive", |m| m.auto_archive),
        ("switch-set-io-warning", "set-io-warning", |m| m.io_warning),
        ("switch-set-auto-continue", "set-auto-continue", |m| m.door_auto_continue()),
        ("switch-set-figcraft", "set-figcraft", |m| m.start_figcraft),
    ];
    let i = moe_i18n::I18n::new(moe_i18n::Lang::En);
    for (sel, label, get) in switches {
        state.update_in(vcx, |s, window, cx| s.set_query(i.t(label), window, cx));
        for _ in 0..30 {
            vcx.executor().advance_clock(std::time::Duration::from_millis(16));
            frame(vcx);
        }
        let before = m.read_with(vcx, |m, _| get(m));
        click(vcx, sel);
        assert_eq!(m.read_with(vcx, |m, _| get(m)), !before, "{sel} flips its field");
        click(vcx, sel);
        assert_eq!(m.read_with(vcx, |m, _| get(m)), before, "{sel} flips it back");
    }
}

#[gpui::test]
fn every_page_draws_and_the_panel_stays_open(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    open(&m, vcx);
    // General, Work, Engines, Bots, Rules, Plugins, Connections, Permissions.
    for ix in 0..8 {
        page(&m, vcx, ix);
        assert!(vcx.update(WindowExt::has_active_dialog), "page {ix} draws inside the panel");
    }
}

#[gpui::test]
fn the_appearance_control_sets_the_theme_and_saves(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    open(&m, vcx);
    for (sel, want) in [("appearance-dark", "dark"), ("appearance-light", "light"), ("appearance-system", "system")] {
        click(vcx, sel);
        assert_eq!(m.read_with(vcx, |m, _| m.appearance.clone()), want);
    }
}

struct Approve(AtomicUsize);

impl LocalAuth for Approve {
    fn confirm(&self, _: &str) -> LocalAuthResult {
        self.0.fetch_add(1, Ordering::SeqCst);
        LocalAuthResult::Approved
    }
}

/// ADR 0077: a stored "on" opens nothing. Opening Settings and visiting every page (the Connections page included) never binds the listener
/// and never shows the system prompt.
#[gpui::test]
fn opening_settings_leaves_the_listener_off(cx: &mut gpui::TestAppContext) {
    static PREFERENCE: Mutex<()> = Mutex::new(());
    let _one = PREFERENCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = moe_tmp::TempPath::dir("settings-698-listener");
    let auth = Auth::new(moe_db::Db::open(&dir.path().join("moe.db")).unwrap(), system_clock(), AuthConfig::default(), None);
    let prompt = Arc::new(Approve(AtomicUsize::new(0)));
    let remote = Remote::new(auth, moe_host::hub::Hub::default(), Arc::new(Vec::new), 0, prompt.clone(), true);
    let (m, vcx) = moe_rooted(cx);
    m.update(vcx, |m, _| {
        m.remote = std::cell::OnceCell::new();
        let _ = m.remote.set(Ok(remote.clone()));
    });
    moe_host::settings::set_remote_enabled(true);
    open(&m, vcx);
    for ix in 0..8 {
        page(&m, vcx, ix);
    }
    assert!(remote.addr().is_none(), "the listener is off at every start");
    assert_eq!(prompt.0.load(Ordering::SeqCst), 0, "no prompt was shown");
    moe_host::settings::set_remote_enabled(false);
}
