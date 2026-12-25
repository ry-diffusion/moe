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

type Get = fn(&Moe) -> bool;

/// Some switches post to the host actor and read the answer from its snapshot, which lands a moment later (longer on a loaded
/// machine): wait for it, up to 10 s, instead of reading once.
fn reads_as(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, get: Get, want: bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if m.read_with(vcx, |m, _| get(m)) == want {
            return true;
        }
        if std::time::Instant::now() > end {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        frame(vcx);
    }
}

#[gpui::test]
fn every_switch_of_the_general_and_work_pages_sets_its_field(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    open(&m, vcx);
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("the panel is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    // The label each switch carries (the search narrows the page to it, so the switch is on screen however long the page is).
    let switches: [(&'static str, &'static str, Get); 11] = [
        // Card #771: the group column, off by default; the window follows at once.
        ("switch-set-group-column", "set-group-column", |m| m.ui.group_column),
        // Card #855: the full tasks line, off by default (the compact item).
        ("switch-set-tasks-full", "set-tasks-full", |m| m.ui.tasks_full),
        ("switch-set-notifications", "set-notifications", |m| m.notifications),
        ("switch-set-progress-in-header", "set-progress-in-header", |m| m.toasts.header()),
        ("switch-set-thinking", "set-thinking", |m| m.thinking_expanded),
        ("switch-set-blast-radius", "set-blast-radius", |m| m.blast_radius.load(std::sync::atomic::Ordering::Relaxed)),
        ("switch-set-auto-archive", "set-auto-archive", |m| m.auto_archive),
        ("switch-set-io-warning", "set-io-warning", |m| m.io_warning),
        ("switch-set-auto-continue", "set-auto-continue", |m| m.door_auto_continue()),
        ("switch-set-figcraft", "set-figcraft", |m| m.start_figcraft),
        // Card #824: run_task, on by default.
        ("switch-set-run-task", "set-run-task", |_| moe_host::run_task::enabled()),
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
        assert!(reads_as(&m, vcx, get, !before), "{sel} flips its field");
        click(vcx, sel);
        assert!(reads_as(&m, vcx, get, before), "{sel} flips it back");
    }
}

#[gpui::test]
fn every_page_draws_and_the_panel_stays_open(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    open(&m, vcx);
    // General, Work, Engines, Bots, Rules, Plugins, Remote (card #749), Connections, Machines, Permissions, Advanced.
    for ix in 0..11 {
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
        m.remote = crate::local_channel::SharedRemote::default();
        let _ = m.remote.set(Ok(remote.clone()));
    });
    moe_host::settings::set_remote_enabled(true);
    open(&m, vcx);
    for ix in 0..11 {
        page(&m, vcx, ix);
    }
    assert!(remote.addr().is_none(), "the listener is off at every start");
    assert_eq!(prompt.0.load(Ordering::SeqCst), 0, "no prompt was shown");
    moe_host::settings::set_remote_enabled(false);
}

// ---- Render tests, in light and dark ----

fn theme(vcx: &mut gpui::VisualTestContext, dark: bool) {
    vcx.update(|w, cx| moe_ui::theme::apply_theme_with(Some(if dark { "dark" } else { "light" }), Some(w), cx));
    for _ in 0..3 {
        frame(vcx);
    }
}

/// The page index and one control each page draws (the debug selector it is found by).
const PAGES: [(usize, &str, &str); 10] = [
    (0, "general", "appearance-dark"),
    (1, "work", "switch-set-thinking"),
    (2, "engines", "cli-claude"),
    (3, "bots", "bot-add"),
    (4, "rules", "rules-body"),
    (5, "plugins", "open-plugins"),
    (6, "remote", "remote-page"),
    (7, "connections", "push-row"),
    (8, "machines", "machines-card"),
    (9, "permissions", "perm-rules"),
];

/// Narrows the open page to the rows that match `query` (the Engines page is longer than the panel, and the library draws only what fits).
fn search(m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext, query: &str) {
    let view = m.read_with(vcx, |m, _| m.settings_view.clone()).and_then(|w| w.upgrade()).expect("the panel is open");
    let state = view.read_with(vcx, |v, _| v.state.clone());
    let query = query.to_string();
    state.update_in(vcx, |s, window, cx| s.set_query(query, window, cx));
}

/// A moe whose panel is open, with motion off (the dialog's slide would move the first frame) and the CLI probe settled.
fn opened(cx: &mut gpui::TestAppContext) -> (gpui::Entity<Moe>, &mut gpui::VisualTestContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    open(&m, vcx);
    for _ in 0..10 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        frame(vcx);
    }
    (m, vcx)
}

fn settle_page(vcx: &mut gpui::VisualTestContext) {
    for _ in 0..30 {
        vcx.executor().advance_clock(std::time::Duration::from_millis(16));
        frame(vcx);
    }
}

#[gpui::test]
fn every_page_draws_its_controls_with_the_same_geometry_in_light_and_dark(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = opened(cx);
    for (ix, name, sel) in PAGES {
        let mut seen = Vec::new();
        for dark in [false, true] {
            theme(vcx, dark);
            search(&m, vcx, if ix == 2 { "Claude" } else { "" });
            page(&m, vcx, ix);
            settle_page(vcx);
            let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{name}: {sel} is drawn (dark={dark})"));
            seen.push(at);
        }
        assert_eq!(seen[0], seen[1], "{name}: light and dark lay the page out the same");
    }
}

#[gpui::test]
fn the_pages_draw_in_both_languages(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = opened(cx);
    for lang in [moe_i18n::Lang::PtBr, moe_i18n::Lang::En] {
        m.update(vcx, |m, cx| {
            m.i18n = moe_i18n::I18n::new(lang);
            cx.notify();
        });
        for (ix, name, sel) in PAGES {
            search(&m, vcx, if ix == 2 { "Claude" } else { "" });
            page(&m, vcx, ix);
            settle_page(vcx);
            assert!(vcx.debug_bounds(sel).is_some(), "{name} draws in {}", lang.code());
        }
    }
}

// ---- A device that cannot serve the native rows (the browser) ----

/// On such a device the Engines status and the Connections rows are disabled lines with a warning, never a panic, and nothing native runs.
#[gpui::test]
fn native_rows_draw_disabled_with_a_warning_where_the_device_has_none(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| moe_ui::motion::Motion::set_reduce(cx, true));
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, _| m.settings_shell.native = false);
    open(&m, vcx);
    for dark in [false, true] {
        theme(vcx, dark);
        for (ix, name, native_sel, query) in [(2, "engines", "cli-claude", "CLI"), (6, "remote", "remote-page", ""), (7, "connections", "push-row", ""), (8, "machines", "machines-card", "")] {
            search(&m, vcx, query);
            page(&m, vcx, ix);
            settle_page(vcx);
            assert!(vcx.debug_bounds("native-only").is_some(), "{name}: a disabled row says it is native only (dark={dark})");
            assert!(vcx.debug_bounds(native_sel).is_none(), "{name}: the native row is not drawn (dark={dark})");
        }
    }
    // The pages that need nothing native are the same as ever.
    search(&m, vcx, "");
    page(&m, vcx, 0);
    assert!(vcx.debug_bounds("appearance-dark").is_some());
    // And the words exist in both languages.
    for lang in [moe_i18n::Lang::En, moe_i18n::Lang::PtBr] {
        assert_ne!(moe_i18n::I18n::new(lang).t("set-native-only"), "set-native-only");
    }
}

// ---- The panel's reads and writes, as the shell serves them (the keys and effects are the old window's) ----

use moe_ui::settings::{BotField, SettingKey};
use moe_ui::shell::{ShellActions as _, ShellReads as _};

#[gpui::test]
fn a_pick_in_a_dropdown_sets_the_field_the_old_window_set(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    // The first option of each list that is not the current value.
    let other = |m: &Moe, key: &SettingKey| m.setting_options(key).into_iter().map(|(v, _)| v).find(|v| *v != m.setting_text(key)).expect("another option");
    let orch = m.read_with(vcx, |m, _| other(m, &SettingKey::Orchestrator));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::Orchestrator, orch.clone(), cx));
    assert_eq!(m.read_with(vcx, |m, _| m.level.code().to_string()), orch);
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::Orchestrator)), orch);

    let engine = m.read_with(vcx, |m, _| other(m, &SettingKey::DefaultEngine));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::DefaultEngine, engine.clone(), cx));
    assert_eq!(m.read_with(vcx, |m, _| m.agent.code().to_string()), engine);

    let display = m.read_with(vcx, |m, _| other(m, &SettingKey::ThinkingDisplay));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::ThinkingDisplay, display.clone(), cx));
    super::settle(&m, vcx);
    assert_eq!(m.read_with(vcx, |m, _| m.thinking_display().to_string()), display);

    // The language needs the window it re-draws.
    vcx.update(|window, cx| m.update(cx, |m, cx| m.set_setting_text_in(&SettingKey::Language, "pt-BR".into(), window, cx)));
    assert_eq!(m.read_with(vcx, |m, _| m.i18n.lang), moe_i18n::Lang::PtBr);
    vcx.update(|window, cx| m.update(cx, |m, cx| m.set_setting_text_in(&SettingKey::Language, "en".into(), window, cx)));
    assert_eq!(m.read_with(vcx, |m, _| m.i18n.lang), moe_i18n::Lang::En);
    // Unknown values change nothing.
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::Orchestrator, "nope".into(), cx));
    assert_eq!(m.read_with(vcx, |m, _| m.level.code().to_string()), orch);
}

#[gpui::test]
fn the_role_picks_are_stored_cached_and_the_worker_model_follows_its_engine(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::OrchAgent)), "", "no pick: the default");
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::OrchAgent, "codex".into(), cx));
    assert_eq!(moe_host::orchestra::global_pick("orch_agent").as_deref(), Some("codex"));
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::OrchAgent)), "codex");
    // Picking an engine clears the model that belonged to the old one.
    assert_eq!(moe_host::orchestra::global_pick("orch_model"), None);
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::OrchAgent, String::new(), cx));
    assert_eq!(moe_host::orchestra::global_pick("orch_agent"), None);
    // The worker model row shows only once the workers have an engine of their own.
    assert!(!m.read_with(vcx, |m, _| m.settings_worker_model_shown()));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::WorkerAgent, "claude".into(), cx));
    assert_eq!(moe_host::orchestra::global_pick("worker_agent").as_deref(), Some("claude"));
    assert!(m.read_with(vcx, |m, _| m.settings_worker_model_shown()));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::WorkerAgent, String::new(), cx));
    assert!(!m.read_with(vcx, |m, _| m.settings_worker_model_shown()));
}

#[gpui::test]
fn the_signature_and_the_notices_write_through_the_host(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let project = std::path::PathBuf::from("/nonexistent/698-project");
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::SignMode(None))), "none");
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::SignMode(Some(project.clone())))), "follow");
    // The project row also offers "follow"; the global one does not.
    let has_follow = |m: &Moe, p: Option<std::path::PathBuf>| m.setting_options(&SettingKey::SignMode(p)).iter().any(|(v, _)| v == "follow");
    assert!(m.read_with(vcx, |m, _| has_follow(m, Some(project.clone()))) && !m.read_with(vcx, |m, _| has_follow(m, None)));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::SignMode(None), "custom".into(), cx));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::SignCommit, "Co-Authored-By: Me <me@x>".into(), cx));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::SignPr, "made with Moe".into(), cx));
    assert_eq!(m.read_with(vcx, |m, _| (m.setting_text(&SettingKey::SignMode(None)), m.setting_text(&SettingKey::SignCommit), m.setting_text(&SettingKey::SignPr))), ("custom".into(), "Co-Authored-By: Me <me@x>".into(), "made with Moe".into()));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::SignMode(Some(project.clone())), "agent".into(), cx));
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::SignMode(Some(project.clone())))), "agent");
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::SignMode(Some(project.clone())), "follow".into(), cx));
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::SignMode(None), "none".into(), cx));

    let key = SettingKey::Notices(project.clone());
    let before = m.read_with(vcx, |m, _| m.setting_flag(&key));
    m.update(vcx, |m, cx| m.set_setting_flag(&key, !before, cx));
    assert_eq!(m.read_with(vcx, |m, _| m.setting_flag(&key)), !before);
    assert_eq!(moe_host::orchestra::notices::batching_enabled(&project), !before);
    m.update(vcx, |m, cx| m.set_setting_flag(&key, before, cx));
}

#[gpui::test]
fn the_bots_are_added_renamed_and_deleted_through_the_host(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let custom = |m: &Moe| m.settings_bots().custom.len();
    assert_eq!(m.read_with(vcx, |m, _| custom(m)), 0);
    let name = m.read_with(vcx, |m, _| m.settings_bots().next_name);
    assert_eq!(name, "Bot1");
    m.update(vcx, |m, cx| m.settings_bot_add(name, cx));
    super::settle(&m, vcx);
    assert_eq!(m.read_with(vcx, |m, _| custom(m)), 1);
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::Bot(0, BotField::Name))), "Bot1");
    // An engine and an account: choosing an engine starts on its default account; the board tools switch.
    // Each edit is read back from what the Host published, so one at a time.
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::Bot(0, BotField::Engine), "codex".into(), cx));
    super::settle(&m, vcx);
    m.update(vcx, |m, cx| m.set_setting_flag(&SettingKey::Bot(0, BotField::Board), true, cx));
    super::settle(&m, vcx);
    m.update(vcx, |m, cx| m.set_setting_text(&SettingKey::Bot(0, BotField::Instructions), "be brief".into(), cx));
    super::settle(&m, vcx);
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::Bot(0, BotField::Engine))), "codex");
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::Bot(0, BotField::Account))), "default");
    assert!(m.read_with(vcx, |m, _| m.setting_flag(&SettingKey::Bot(0, BotField::Board))));
    assert_eq!(m.read_with(vcx, |m, _| m.setting_text(&SettingKey::Bot(0, BotField::Instructions))), "be brief");
    assert!(m.read_with(vcx, |m, _| m.settings_bots().custom[0].has_engine));
    m.update(vcx, |m, cx| m.settings_bot_delete(0, cx));
    super::settle(&m, vcx);
    assert_eq!(m.read_with(vcx, |m, _| custom(m)), 0);
    // The two built-in bots are listed and read only.
    assert_eq!(m.read_with(vcx, |m, _| m.settings_bots().builtin.len()), 2);
}

#[gpui::test]
fn permission_rules_and_rules_files_go_through_the_shell(cx: &mut gpui::TestAppContext) {
    use moe_core::permrules::{PermRule, Verdict};
    let (m, vcx) = moe(cx);
    let rule = PermRule { verdict: Verdict::Allow, tool: "Bash".into(), pattern: Some("ls*".into()), project: None };
    m.update(vcx, |m, cx| m.settings_set_perm_rules(vec![rule.clone()], cx));
    super::settle(&m, vcx);
    assert_eq!(m.read_with(vcx, |m, _| m.settings_perm_rules()), vec![rule.clone()]);
    m.update(vcx, |m, cx| m.settings_set_perm_rules(Vec::new(), cx));
    super::settle(&m, vcx);
    assert_eq!(m.read_with(vcx, |m, _| m.settings_perm_rules()), Vec::new());

    // The Rules page lists the two global files first, and saves like the old window: a change on disk since it was opened is a conflict.
    let files = m.read_with(vcx, |m, _| m.settings_rule_files());
    assert!(files[0].path.ends_with(".claude/CLAUDE.md") && files[1].path.ends_with(".codex/AGENTS.md"));
    assert!(files[0].label.starts_with("Global · ~/"), "{}", files[0].label);
    let dir = moe_tmp::TempPath::dir("settings-698-rules");
    let file = dir.path().join("CLAUDE.md");
    assert_eq!(m.read_with(vcx, |m, _| m.settings_rule_read(&file)).unwrap(), None);
    assert_eq!(m.update(vcx, |m, _| m.settings_rule_save(&file, "one", None, false)).unwrap(), moe_ui::settings::Saved::Done);
    std::fs::write(&file, "other").unwrap();
    assert_eq!(m.update(vcx, |m, _| m.settings_rule_save(&file, "two", Some("one"), false)).unwrap(), moe_ui::settings::Saved::Conflict);
    assert_eq!(m.update(vcx, |m, _| m.settings_rule_save(&file, "two", Some("one"), true)).unwrap(), moe_ui::settings::Saved::Done);
    assert_eq!(m.read_with(vcx, |m, _| m.settings_rule_read(&file)).unwrap().as_deref(), Some("two"));
}

#[gpui::test]
fn the_panel_draws_again_only_when_what_it_shows_changed(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = moe(cx);
    let stamp = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| m.read_with(vcx, |m, _| m.settings_stamp());
    let before = stamp(&m, vcx);
    // Something the panel does not show (the sidebar's width) leaves it alone.
    m.update(vcx, |m, cx| {
        m.sidebar_anim += 1;
        cx.notify();
    });
    assert_eq!(stamp(&m, vcx), before);
    // A setting it shows moves it.
    m.update(vcx, |m, cx| m.set_setting_flag(&SettingKey::AutoArchive, !m.auto_archive, cx));
    assert_ne!(stamp(&m, vcx), before);
}

/// Scrolls the page until `sel` is in view, then clicks it: a click below the fold lands on nothing.
fn reach(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    for _ in 0..40 {
        let (page, at) = (vcx.debug_bounds("settings-page").expect("the page"), vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn")));
        if at.top() >= page.top() && at.bottom() <= page.bottom() {
            return click(vcx, sel);
        }
        let step = if at.bottom() > page.bottom() { -60. } else { 60. };
        vcx.simulate_event(gpui::ScrollWheelEvent { position: page.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(step))), ..Default::default() });
        settle_page(vcx);
    }
    panic!("{sel} never came into view: {:?} in {:?}", vcx.debug_bounds(sel), vcx.debug_bounds("settings-page"));
}

/// Card MOE-1160: a project's board on GitHub is set up on the Connections page. Nothing is sent while it is off, "switch on" is offered only
/// after the dry run, and what the Host refuses is said in the user's words.
#[gpui::test]
fn the_board_on_github_is_set_up_on_the_connections_page(cx: &mut gpui::TestAppContext) {
    let (m, vcx) = opened(cx);
    super::set_projects(&m, vcx, &["/nonexistent/proj-gh".into()]);
    search(&m, vcx, "");
    page(&m, vcx, 7);
    settle_page(vcx);
    assert!(vcx.debug_bounds("gh-form").is_none());
    reach(vcx, "gh-setup-proj-gh");
    let drawn = |vcx: &mut gpui::VisualTestContext, sel: &'static str| {
        (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            settle_page(vcx);
            vcx.debug_bounds(sel).is_some()
        })
    };
    // The buttons wait for what the Host has.
    assert!(drawn(vcx, "gh-state") && vcx.debug_bounds("gh-preview").is_some());
    assert!(vcx.debug_bounds("gh-on").is_none(), "not before a dry run");
    // An empty repository is refused, and the form stays as it was.
    reach(vcx, "gh-preview");
    assert!(drawn(vcx, "gh-error"), "the refusal is said");
    assert!(vcx.debug_bounds("gh-on").is_none());
    reach(vcx, "gh-setup-proj-gh");
    assert!(vcx.debug_bounds("gh-form").is_none(), "the same button closes it");
}

/// A draft of a rules file keeps what the file had when it was opened, so a change made outside is not written over (card #698).
#[test]
fn a_draft_keeps_the_text_the_file_had_when_it_was_opened() {
    use moe_host::rule_files::{Saved, read, save};
    use moe_ui::settings::rules::open_file;
    let d = moe_tmp::TempPath::new("moe-rules-draft", "");
    let p = d.join("CLAUDE.md");
    save(&p, "v1", None, false).unwrap();
    std::fs::write(&p, "outside").unwrap();
    let (text, opened) = open_file(&p, Some(("edited".into(), Some("v1".into()))), &|p| read(p)).unwrap();
    assert_eq!((text.as_str(), opened.as_deref()), ("edited", Some("v1")));
    assert_eq!(save(&p, &text, opened.as_deref(), false).unwrap(), Saved::Conflict);
    assert_eq!(open_file(&p, None, &|p| read(p)).unwrap(), ("outside".to_string(), Some("outside".to_string())));
}

/// Card MOE-1224: the Host refuses a chat style the interface does not have, so both name the same ones.
#[test]
fn the_host_knows_the_interfaces_chat_styles() {
    assert_eq!(moe_host::settings::CHAT_STYLES, moe_ui::chat_look::Style::ALL.map(|s| s.code()));
}

/// Card MOE-1224: a client's change of a setting this window holds is in the window, so its next save does not undo it.
#[gpui::test]
fn the_window_takes_a_setting_a_client_changed(cx: &mut gpui::TestAppContext) {
    use moe_proto::Preference as P;
    let (m, vcx) = moe(cx);
    m.update(vcx, |m, cx| {
        for p in [P::Thinking(true), P::Notifications(false), P::TasksFull(true), P::AutoArchive(false), P::Language("pt-BR".into()), P::Appearance("dark".into()), P::ChatStyle("antigravity".into()), P::OrchestratorLevel("ultra".into())] {
            m.take_preference(p, cx);
        }
        assert_eq!([m.thinking_expanded, m.notifications, m.ui.tasks_full, m.auto_archive], [true, false, true, false]);
        assert_eq!((m.i18n.lang.code(), m.appearance.as_str(), m.ui.style.code(), m.level.code()), ("pt-BR", "dark", "antigravity", "ultra"));
    });
}
