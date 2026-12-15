//! The Settings window (⌘,): general (language, orchestrator, thinking), plugins, agents.
//! Every change goes through the main window's `Moe`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use gpui::{AnyWindowHandle, ClipboardItem, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div, prelude::*, px, svg};
use gpui::component::ActiveTheme as _;
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::setting::{SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage, SettingSection, Settings, SettingsState};
use gpui::component::switch::Switch;
use gpui::component::{Icon, Sizable as _, h_flex, v_flex};
use moe_acp::AgentKind;
use moe_core::Level;
use moe_i18n::{I18n, Lang};

use moe_host::accounts::AgentProfile;
use crate::app::Moe;
use crate::ph;
use crate::theme::Pal;

/// Background-probed CLI binary paths, signed-in accounts, and per-profile accounts so `render`
/// never blocks the UI thread on filesystem / `PATH` walks.
#[derive(Clone, Debug, Default)]
struct SettingsProbe {
    loaded: bool,
    paths: HashMap<AgentKind, Option<String>>,
    accounts: HashMap<AgentKind, Option<String>>,
    profile_accounts: HashMap<String, Option<String>>,
}

impl SettingsProbe {
    fn collect(profiles: Vec<AgentProfile>) -> Self {
        let mut paths = HashMap::new();
        let mut accounts = HashMap::new();
        for a in AgentKind::ALL {
            let bin = match a {
                AgentKind::Claude => "claude",
                AgentKind::Codex => "codex",
                AgentKind::Agy => "agy",
            };
            paths.insert(a, moe_acp::which(bin).map(|p| p.display().to_string()));
            accounts.insert(a, moe_host::accounts::agent_account(a).map(|acc| acc.display()));
        }
        let mut profile_accounts = HashMap::with_capacity(profiles.len());
        for prof in profiles {
            let acc = prof
                .agent_kind()
                .and_then(|a| moe_host::accounts::agent_account_in(a, Some(&prof.config_dir)))
                .map(|acc| acc.display());
            profile_accounts.insert(prof.id, acc);
        }
        Self { loaded: true, paths, accounts, profile_accounts }
    }
}

/// Cached SQLite orchestra role picks so `render` and dropdown getters never hit SQLite on every frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RolePicks {
    orch_agent: Option<String>,
    orch_model: Option<String>,
    worker_agent: Option<String>,
    worker_model: Option<String>,
}

impl RolePicks {
    fn load() -> Self {
        Self {
            orch_agent: moe_host::orchestra::global_pick("orch_agent"),
            orch_model: moe_host::orchestra::global_pick("orch_model"),
            worker_agent: moe_host::orchestra::global_pick("worker_agent"),
            worker_model: moe_host::orchestra::global_pick("worker_model"),
        }
    }
}

/// Subset of `Moe` state that actually affects the Settings window. Used to ignore unrelated
/// main-window notifications (streaming chunks, terminal ticks, etc.).
#[derive(Clone, PartialEq, Eq)]
struct SettingsFingerprint {
    lang: Lang,
    level: Level,
    thinking_display: String,
    thinking_expanded: bool,
    notifications: bool,
    agent: AgentKind,
    projects_len: usize,
    perm_rules_len: usize,
    plugins_state: Vec<(String, bool, Option<String>)>,
    profiles: Vec<(String, String, String)>,
    models_counts: Vec<(AgentKind, usize)>,
}

impl SettingsFingerprint {
    fn capture(m: &Moe) -> Self {
        Self {
            lang: m.i18n.lang,
            level: m.level,
            thinking_display: m.thinking_display().to_string(),
            thinking_expanded: m.thinking_expanded,
            notifications: m.notifications,
            agent: m.agent,
            projects_len: m.mirror.projects.len(),
            perm_rules_len: m.mirror.perm_rules.len(),
            plugins_state: m.mirror.plugins.iter().map(|p| (p.name.clone(), p.enabled, p.error.clone())).collect(),
            profiles: m.mirror.agent_profiles.iter().map(|p| (p.id.clone(), p.agent.clone(), p.label.clone())).collect(),
            models_counts: AgentKind::ALL.into_iter().map(|a| (a, m.models_for(a).len())).collect(),
        }
    }
}

pub struct SettingsWindow {
    main: Entity<Moe>,
    main_window: AnyWindowHandle,
    rules: crate::settings_rules::Rules,
    perms: crate::settings_permissions::Perms,
    cached_i18n: Option<Arc<I18n>>,
    probe: SettingsProbe,
    role_picks: RolePicks,
    push_ui: crate::settings_push::PushUi,
    remote_ui: Option<Entity<crate::settings_remote::RemoteSection>>,
    #[cfg(debug_assertions)]
    connect_ui: Option<Entity<crate::settings_connect::ConnectSection>>,
    last_fp: Option<SettingsFingerprint>,
    /// The panel's page and search, kept here so the search can be driven from outside (card #684).
    pub(crate) state: Entity<SettingsState>,
    _sub: Subscription,
    _sub_focus: Subscription,
    _sub_state: Subscription,
}

impl SettingsWindow {
    pub fn new(main: Entity<Moe>, main_window: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // NOTE: `Moe::open_settings` holds an exclusive mutable lease on `Entity<Moe>`, so never
        // call `main.read(cx)` synchronously inside `new`.
        let _sub = cx.observe(&main, |this, main, cx| {
            let (next_fp, profiles_changed, profiles) = {
                let m = main.read(cx);
                let fp = SettingsFingerprint::capture(m);
                let changed = this.last_fp.as_ref().is_some_and(|prev| prev.profiles != fp.profiles);
                let profs = if changed { Some(crate::app::mirror::agent_profiles(&m.mirror)) } else { None };
                (fp, changed, profs)
            };
            if this.last_fp.as_ref() != Some(&next_fp) {
                this.last_fp = Some(next_fp);
                if profiles_changed
                    && let Some(profs) = profiles
                {
                    this.spawn_probe(profs, cx);
                }
                cx.notify();
            }
        });
        // ADR 0018: `claude auth login`/`codex login` run in an external terminal, so re-probe the
        // accounts whenever the window comes back to the foreground.
        let _sub_focus = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                let profs = crate::app::mirror::agent_profiles(&this.main.read(cx).mirror);
                this.spawn_probe(profs, cx);
            }
        });
        // Run initial CLI/account/SQLite probes off the UI thread on the next tick so the
        // Settings window opens instantaneously without stalling on PATH / filesystem / SQLite I/O.
        let main_for_init = main.clone();
        cx.spawn(async move |weak, cx| {
            let profiles = main_for_init.read_with(cx, |m, _| crate::app::mirror::agent_profiles(&m.mirror));
            let (probe, picks) = cx
                .background_executor()
                .spawn(async move { (SettingsProbe::collect(profiles), RolePicks::load()) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.probe = probe;
                this.role_picks = picks;
                cx.notify();
            });
        })
        .detach();
        let state = cx.new(|cx| SettingsState::new(window, cx));
        // The page and the search live in `state`, outside this view: redraw when they change.
        let _sub_state = cx.observe(&state, |_, _, cx| cx.notify());
        Self {
            main,
            main_window,
            rules: crate::settings_rules::Rules::default(),
            perms: crate::settings_permissions::Perms::default(),
            cached_i18n: None,
            probe: SettingsProbe::default(),
            role_picks: RolePicks::default(),
            push_ui: crate::settings_push::PushUi::default(),
            remote_ui: None,
            #[cfg(debug_assertions)]
            connect_ui: None,
            last_fp: None,
            state,
            _sub,
            _sub_focus,
            _sub_state,
        }
    }

    fn spawn_probe(&self, profiles: Vec<AgentProfile>, cx: &mut Context<Self>) {
        cx.spawn(async move |weak, cx| {
            let probe = cx
                .background_executor()
                .spawn(async move { SettingsProbe::collect(profiles) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                this.probe = probe;
                cx.notify();
            });
        })
        .detach();
    }
}

impl SettingsWindow {
    #[cfg(debug_assertions)]
    pub fn connect_ui_mut(&mut self) -> &mut Option<Entity<crate::settings_connect::ConnectSection>> {
        &mut self.connect_ui
    }
    pub fn remote_ui_mut(&mut self) -> &mut Option<Entity<crate::settings_remote::RemoteSection>> {
        &mut self.remote_ui
    }
    pub fn push_ui_mut(&mut self) -> &mut crate::settings_push::PushUi {
        &mut self.push_ui
    }
    pub fn rules_mut(&mut self) -> &mut crate::settings_rules::Rules {
        &mut self.rules
    }
    pub fn perms_mut(&mut self) -> &mut crate::settings_permissions::Perms {
        &mut self.perms
    }
    pub fn main_rules(&self, cx: &gpui::App) -> Vec<moe_core::permrules::PermRule> {
        self.main.read(cx).mirror.perm_rules.to_vec()
    }
    pub fn main_handle(&self) -> Entity<Moe> {
        self.main.clone()
    }
    pub fn rules_selected(&self) -> String {
        self.rules.selected()
    }
    pub fn select_rule(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.rules.select(path);
        cx.notify();
    }
}

fn plugin_icon(name: &str) -> &'static str {
    match name {
        "backboard" => ph!("columns"),
        "scm" => ph!("git-merge"),
        "stats-band" => ph!("list-checks"),
        _ => ph!("wrench"),
    }
}

/// Groups & deduplicates raw plugin permissions (e.g. `read:/a`, `read:/b`, `open:/App`, `open:/App`)
/// into concise capability buckets `(kind, icon, label, targets)` so cards stay clean and scannable.
fn group_permissions(perms: &[String], i: &I18n) -> Vec<(String, &'static str, String, Vec<String>)> {
    let mut order: Vec<String> = vec![];
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for raw in perms {
        let (kind, target) = raw.split_once(':').map_or((raw.as_str(), None), |(k, v)| (k, Some(v)));
        if !map.contains_key(kind) {
            order.push(kind.to_string());
        }
        let entry = map.entry(kind.to_string()).or_default();
        if let Some(t) = target
            && !entry.iter().any(|x| x == t) {
                entry.push(t.to_string());
            }
    }
    order
        .into_iter()
        .map(|kind| {
            let targets = map.remove(&kind).unwrap_or_default();
            let (ic, key) = match kind.as_str() {
                "ui" => (ph!("columns"), "set-perm-ui"),
                "board" => (ph!("list-checks"), "set-perm-board"),
                "copy" => (ph!("copy-simple"), "set-perm-copy"),
                "read" => (ph!("folder-simple"), "set-perm-read"),
                "mcp" => (ph!("tree-structure"), "set-perm-mcp"),
                "open" => (ph!("globe-simple"), "set-perm-open"),
                "exec" => (ph!("terminal-window"), "set-perm-exec"),
                _ => (ph!("shield"), ""),
            };
            let label = if key.is_empty() { kind.clone() } else { i.t(key) };
            (kind, ic, label, targets)
        })
        .collect()
}

fn badge(text: impl Into<SharedString>, bg: gpui::Hsla, fg: gpui::Hsla) -> impl IntoElement {
    div()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(6.))
        .bg(bg)
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(text.into())
}

/// The theme as three icon buttons in one pill (system, light, dark), like Claude Desktop's: the same three values the dropdown had.
fn appearance_segmented(p: Pal, now: String, labels: [String; 3], on_pick: impl Fn(&'static str, &mut gpui::App) + Clone + 'static) -> impl IntoElement {
    let modes = [("system", ph!("laptop")), ("light", ph!("sun")), ("dark", ph!("moon"))];
    h_flex().gap(px(2.)).p(px(2.)).rounded(px(9.)).bg(p.fill).children(modes.into_iter().zip(labels).map(|((mode, icon), label)| {
        let on = now == mode;
        let pick = on_pick.clone();
        h_flex()
            .id(SharedString::from(format!("appearance-{mode}")))
            .debug_selector(move || format!("appearance-{mode}"))
            .size(px(28.))
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .when(on, |d| d.bg(p.card))
            .child(svg().path(icon).size(px(15.)).text_color(if on { p.text } else { p.subtle }))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(label.clone()).build(window, cx))
            .on_click(move |_, _, cx| pick(mode, cx))
    }))
}

/// An on/off switch field: the library's switch, drawn here so the control can be found by name (`switch-<key>`) when a test clicks it.
fn switch_field(key: &'static str, get: impl Fn(&gpui::App) -> bool + 'static, set: impl Fn(bool, &mut gpui::App) + Clone + 'static) -> SettingField<SharedString> {
    SettingField::render(move |_, _, cx| {
        let set = set.clone();
        div().debug_selector(move || format!("switch-{key}")).child(Switch::new(SharedString::from(format!("sw-{key}"))).checked(get(cx)).on_click(move |v: &bool, _, cx| set(*v, cx)))
    })
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Pal::of(cx);
        let (projects, main_lang, init_fp) = {
            let m = self.main.read(cx);
            let fp = self.last_fp.is_none().then(|| SettingsFingerprint::capture(m));
            (m.mirror.projects.clone(), m.i18n.lang, fp)
        };
        if let Some(fp) = init_fp {
            self.last_fp = Some(fp);
        }
        let i18n = match &self.cached_i18n {
            Some(existing) if existing.lang == main_lang => existing.clone(),
            _ => {
                let fresh = Arc::new(I18n::new(main_lang));
                self.cached_i18n = Some(fresh.clone());
                fresh
            }
        };
        let rules_page = crate::settings_rules::page(self, &projects, &i18n, p, window, cx);
        let perms_page = crate::settings_permissions::page(self, &i18n, p, cx);
        let push_item = crate::settings_push::item(self, &i18n, p, window, cx);
        let remote_item = crate::settings_remote::item(self, &i18n, cx);
        // The remote client is debug-only and off until its security review passes (card #604).
        #[cfg(debug_assertions)]
        let connect_item = Some(crate::settings_connect::item(self, &i18n, window, cx));
        #[cfg(not(debug_assertions))]
        let connect_item: Option<gpui::component::setting::SettingItem> = None;
        let m = self.main.read(cx);
        let i = &m.i18n;
        let main_window = self.main_window;

        let (lang_get, lang_set) = (self.main.clone(), self.main.clone());
        let (lvl_get, lvl_set) = (self.main.clone(), self.main.clone());
        let (th_get, th_set) = (self.main.clone(), self.main.clone());
        let (td_get, td_set) = (self.main.clone(), self.main.clone());
        let (nt_get, nt_set) = (self.main.clone(), self.main.clone());
        let (br_get, br_set) = (self.main.clone(), self.main.clone());
        let (aa_get, aa_set) = (self.main.clone(), self.main.clone());
        let (iw_get, iw_set) = (self.main.clone(), self.main.clone());
        let (ph_get, ph_set) = (self.main.clone(), self.main.clone());
        let (ac_get, ac_set) = (self.main.clone(), self.main.clone());
        let (fc_get, fc_set) = (self.main.clone(), self.main.clone());
        let (ap_get, ap_set) = (self.main.clone(), self.main.clone());
        let (ka_get, ka_set) = (self.main.clone(), self.main.clone());
        let general = SettingPage::new(i.t("set-general")).icon(Icon::empty().path(ph!("gear-six")))
        .group(
            SettingGroup::new().title(i.t("set-grp-look"))
                .item(SettingItem::new(
                    i.t("set-appearance"),
                    SettingField::render({
                        let (ap_get, ap_set) = (ap_get, ap_set);
                        let labels = [i.t("set-appearance-system"), i.t("set-appearance-light"), i.t("set-appearance-dark")];
                        move |_, _, cx| {
                            let (get, set, labels) = (ap_get.clone(), ap_set.clone(), labels.clone());
                            let now = get.read(cx).appearance.clone();
                            appearance_segmented(p, now, labels, move |v, cx| {
                                set.update(cx, |m, cx| {
                                    m.appearance = v.to_string();
                                    m.save_settings();
                                    cx.notify();
                                });
                                // Deferred like the language: re-theme once this click is dispatched.
                                cx.defer(move |cx| {
                                    let _ = main_window.update(cx, |_, window, cx| crate::theme::apply_theme(Some(window), cx));
                                });
                            })
                        }
                    }),
                ))
                .item(SettingItem::new(
                    i.t("set-language"),
                    SettingField::dropdown(
                        vec![("en".into(), "English".into()), ("pt-BR".into(), "Português (Brasil)".into())],
                        move |cx| SharedString::from(lang_get.read(cx).i18n.lang.code()),
                        move |v, cx| {
                            let Some(lang) = Lang::from_code(&v) else { return };
                            let main = lang_set.clone();
                            // Deferred: the dialog lives in that window, which is busy dispatching this click.
                            cx.defer(move |cx| {
                                let _ = main_window.update(cx, |_, window, cx| main.update(cx, |m, cx| m.set_lang(lang, window, cx)));
                            });
                        },
                    ),
                ))
        )
        .group(
            SettingGroup::new().title(i.t("set-grp-system"))
                .item(
                    SettingItem::new(
                        i.t("set-keep-awake"),
                        SettingField::dropdown(
                            moe_host::keep_awake::KeepAwakeMode::ALL.iter().map(|m| (SharedString::from(m.code()), SharedString::from(i.t(&format!("keep-awake-{}", m.code()))))).collect(),
                            move |cx| SharedString::from(ka_get.read(cx).mirror.keep_awake_mode.code()),
                            move |v, cx| {
                                if let Some(m) = moe_host::keep_awake::KeepAwakeMode::from_code(&v) {
                                    ka_set.update(cx, |app, cx| app.set_keep_awake_mode(m, cx));
                                }
                            },
                        ),
                    )
                    .description(i.t("set-keep-awake-hint")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-notifications"),
                        switch_field("set-notifications", 
                            move |cx| nt_get.read(cx).notifications,
                            move |v, cx| {
                                nt_set.update(cx, |m, cx| {
                                    m.notifications = v;
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-notifications-hint")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-progress-in-header"),
                        switch_field("set-progress-in-header", 
                            move |cx| ph_get.read(cx).toasts.header(),
                            move |v, cx| {
                                ph_set.update(cx, |m, cx| {
                                    m.toasts.set_header(v);
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-progress-in-header-hint")),
                )
                .item(SettingItem::new(
                    i.t("set-about"),
                    SettingField::render(move |_, _, _| {
                        div().text_size(px(12.)).text_color(p.subtle).child(format!("Moe {} · {}", moe_core::version::full(), env!("MOE_GIT")))
                    }),
                )),
        );
        let work = SettingPage::new(i.t("set-work")).icon(Icon::empty().path(ph!("list-checks")))
        .group(
            SettingGroup::new().title(i.t("set-grp-chat"))
                .item(
                    SettingItem::new(
                        i.t("set-thinking-display"),
                        SettingField::dropdown(
                            ["summarized", "highlights", "omitted"].iter().map(|k| (SharedString::from(*k), SharedString::from(i.t(&format!("thinking-{k}"))))).collect(),
                            move |cx| SharedString::from(td_get.read(cx).thinking_display().to_string()),
                            move |v, cx| {
                                td_set.update(cx, |m, cx| {
                                    m.set_thinking_display(v.to_string());
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-thinking-display-hint")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-thinking"),
                        switch_field("set-thinking", 
                            move |cx| th_get.read(cx).thinking_expanded,
                            move |v, cx| {
                                th_set.update(cx, |m, cx| {
                                    m.thinking_expanded = v;
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-thinking-hint")),
                )
        )
        .group(
            SettingGroup::new().title(i.t("set-grp-flow"))
                .item(
                    SettingItem::new(
                        i.t("set-orchestrator"),
                        SettingField::dropdown(
                            Level::ALL.iter().map(|l| (SharedString::from(l.code()), SharedString::from(i.t(&format!("lvl-name-{}", l.code()))))).collect(),
                            move |cx| SharedString::from(lvl_get.read(cx).level.code()),
                            move |v, cx| {
                                if let Some(l) = Level::ALL.into_iter().find(|l| l.code() == v.as_ref()) {
                                    lvl_set.update(cx, |m, cx| m.set_level(l, cx));
                                }
                            },
                        ),
                    )
                    .description(Level::ALL.iter().map(|l| format!("{} — {}", l.code(), i.t(&format!("lvl-{}", l.code())))).collect::<Vec<_>>().join("\n")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-blast-radius"),
                        switch_field("set-blast-radius", 
                            move |cx| br_get.read(cx).feat_blast_radius,
                            move |v, cx| {
                                br_set.update(cx, |m, cx| {
                                    m.feat_blast_radius = v;
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-blast-radius-hint")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-auto-archive"),
                        switch_field("set-auto-archive", 
                            move |cx| aa_get.read(cx).auto_archive,
                            move |v, cx| {
                                aa_set.update(cx, |m, cx| {
                                    m.auto_archive = v;
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-auto-archive-hint")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-io-warning"),
                        switch_field("set-io-warning", 
                            move |cx| iw_get.read(cx).io_warning,
                            move |v, cx| {
                                iw_set.update(cx, |m, cx| {
                                    m.io_warning = v;
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-io-warning-hint")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-auto-continue"),
                        switch_field("set-auto-continue", 
                            move |cx| ac_get.read(cx).door_auto_continue(),
                            move |v, cx| {
                                ac_set.update(cx, |m, cx| {
                                    m.door_set_auto_continue(v);
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-auto-continue-hint")),
                )
                .item(
                    SettingItem::new(
                        i.t("set-figcraft"),
                        switch_field("set-figcraft", 
                            move |cx| fc_get.read(cx).start_figcraft,
                            move |v, cx| {
                                fc_set.update(cx, |m, cx| {
                                    m.start_figcraft = v;
                                    m.save_settings();
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .description(i.t("set-figcraft-hint")),
                )
        );
        let connections = SettingPage::new(i.t("set-connections")).icon(Icon::empty().path(ph!("globe-simple")))
        .group(
            SettingGroup::new()
                .item(push_item)
                .item(remote_item)
                .items(connect_item)
        );

        // Plugins: clean cards with semantic icons, deduplicated capability pills (hover for full paths), and toggle.
        let plugins = m.mirror.plugins.clone();
        let mono = cx.theme().mono_font_family.clone();
        let mut group = SettingGroup::new().description(i.t("set-plugins-hint"));
        for pl in plugins.iter().cloned() {
            let main = self.main.clone();
            let name = pl.name.clone();
            let (builtin_t, err_t) = (i.t("set-builtin"), i.t("set-plugin-error"));
            let grouped = group_permissions(&pl.permissions, i);
            let mono = mono.clone();
            group = group.item(SettingItem::render(move |_, _, _| {
                let main = main.clone();
                let name = name.clone();
                let grouped = grouped.clone();
                let mono = mono.clone();
                let p = p;
                let on = pl.enabled;
                let ic_bg = if on { p.sel } else { p.fill };
                let ic_fg = if on { p.acc } else { p.subtle };
                v_flex()
                    .w_full()
                    .gap(px(10.))
                    .p(px(14.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(if on { p.border } else { p.line })
                    .bg(p.card)
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap(px(12.))
                            .child(
                                div()
                                    .size(px(34.))
                                    .flex_none()
                                    .rounded(px(9.))
                                    .bg(ic_bg)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(svg().path(plugin_icon(&pl.name)).size(px(18.)).text_color(ic_fg)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(4.))
                                    .child(
                                        h_flex()
                                            .gap(px(7.))
                                            .items_center()
                                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(pl.name.clone()))
                                            .child(div().font_family(mono.clone()).text_size(px(11.5)).text_color(p.subtle).child(format!("v{}", pl.version)))
                                            .when(pl.builtin, |d| d.child(badge(builtin_t.clone(), p.fill, p.muted))),
                                    )
                                    .child(div().text_size(px(13.)).line_height(px(19.)).text_color(p.muted).child(pl.description.clone())),
                            )
                            .child(
                                div().pt(px(2.)).flex_none().child(
                                    Switch::new(SharedString::from(format!("plugin-{name}"))).checked(on).on_click(move |checked: &bool, _, cx| {
                                        let checked = *checked;
                                        main.update(cx, |m, cx| m.set_plugin_enabled(&name, checked, cx));
                                    }),
                                ),
                            ),
                    )
                    .when(!grouped.is_empty(), |d| {
                        let pl_name = pl.name.clone();
                        d.child(
                            h_flex()
                                .w_full()
                                .pl(px(46.))
                                .gap(px(6.))
                                .flex_wrap()
                                .children(grouped.into_iter().map(move |(kind, ic, label, targets)| {
                                    let count = targets.len();
                                    let text = if count > 1 {
                                        format!("{label} · {count}")
                                    } else if count == 1 {
                                        let short = targets[0].rsplit(['/', '\\']).next().unwrap_or(&targets[0]);
                                        format!("{label}: {short}")
                                    } else {
                                        label
                                    };
                                    let tip = (!targets.is_empty()).then(|| targets.join("\n"));
                                    h_flex()
                                        .id(SharedString::from(format!("perm-{pl_name}-{kind}")))
                                        .gap(px(5.))
                                        .items_center()
                                        .px(px(8.))
                                        .py(px(3.))
                                        .rounded(px(7.))
                                        .border_1()
                                        .border_color(p.line)
                                        .bg(p.hover)
                                        .text_size(px(11.5))
                                        .text_color(p.muted)
                                        .child(svg().path(ic).size(px(13.)).flex_none().text_color(p.subtle))
                                        .child(text)
                                        .when_some(tip, |el, t| {
                                            el.tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(t.clone()).build(window, cx))
                                        })
                                })),
                        )
                    })
                    .when_some(pl.error.clone(), |d, e| {
                        d.child(
                            h_flex()
                                .ml(px(46.))
                                .gap(px(6.))
                                .px(px(10.))
                                .py(px(6.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(p.red.opacity(0.3))
                                .bg(p.red.opacity(0.08))
                                .text_size(px(12.))
                                .text_color(p.red)
                                .child(svg().path(ph!("warning-circle")).size(px(14.)).flex_none().text_color(p.red))
                                .child(format!("{err_t}: {e}")),
                        )
                    })
            }));
        }
        let dir = moe_plugins::plugins_dir();
        let (open_t, copy_tip) = (i.t("set-open-plugins"), i.t("set-copy-cmd"));
        let mono_foot = mono.clone();
        group = group.item(SettingItem::render(move |_, _, _| {
            let dir = dir.clone();
            let mono_foot = mono_foot.clone();
            let copy_tip = copy_tip.clone();
            h_flex()
                .w_full()
                .pt(px(4.))
                .items_center()
                .justify_between()
                .gap(px(10.))
                .flex_wrap()
                .child(Button::new("open-plugins").small().outline().icon(Icon::empty().path(ph!("folder-simple"))).label(open_t.clone()).on_click(move |_, _, cx| {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = moe_ui::platform::platform(cx).open_path(dir.as_os_str());
                }))
                .child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(p.line)
                        .bg(p.card)
                        .child(div().font_family(mono_foot).text_size(px(11.5)).text_color(p.muted).child("npx moe-plugin new <name>"))
                        .child(
                            Button::new("copy-plugin-cmd")
                                .ghost()
                                .xsmall()
                                .icon(Icon::empty().path(ph!("copy-simple")))
                                .tooltip(copy_tip)
                                .on_click(|_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string("npx moe-plugin new ".into()));
                                }),
                        ),
                )
        }));
        let plugins_page = SettingPage::new(i.t("set-plugins")).icon(Icon::empty().path(ph!("wrench"))).group(group);

        let (ag_get, ag_set) = (self.main.clone(), self.main.clone());
        let (oa_set, om_set, wa_set, wm_set) = (self.main.clone(), self.main.clone(), self.main.clone(), self.main.clone());
        let this_entity = cx.entity();
        let picks = &self.role_picks;
        let first_by_agent = m.first_model_by_agent();
        let moe_host::orchestra::picks::RoleState { orch_agent: eff_orch_agent, worker_agent: eff_worker_agent, worker_same_agent, worker_model: eff_worker_model, .. } =
            moe_host::orchestra::picks::role_pick_state(
                moe_host::orchestra::picks::RawPicks {
                    orch_agent: picks.orch_agent.as_deref(),
                    orch_model: picks.orch_model.as_deref(),
                    worker_agent: picks.worker_agent.as_deref(),
                    worker_model: picks.worker_model.as_deref(),
                },
                m.agent,
                &first_by_agent,
            );
        let engine_opts: Vec<(SharedString, SharedString)> = AgentKind::ALL
            .iter()
            .map(|a| (SharedString::from(a.code()), SharedString::from(a.name())))
            .collect();
        let mut role_opts = vec![(SharedString::from(""), SharedString::from(i.t("model-default")))];
        role_opts.extend(engine_opts.clone());
        let mut worker_role_opts = vec![(SharedString::from(""), SharedString::from(i.t("orch-workers-auto")))];
        worker_role_opts.extend(engine_opts.clone());
        let mut orch_model_opts = vec![(SharedString::from(""), SharedString::from(i.t("model-default")))];
        orch_model_opts.extend(m.models_for(eff_orch_agent).into_iter().map(|md| (SharedString::from(md.id), SharedString::from(md.name))));
        let mut worker_model_opts = Vec::new();
        if worker_same_agent {
            worker_model_opts.push((SharedString::from(""), SharedString::from(i.t("model-default"))));
        }
        if let Some(wa) = eff_worker_agent {
            worker_model_opts.extend(m.models_for(wa).into_iter().map(|md| (SharedString::from(md.id), SharedString::from(md.name))));
        }
        // Getters read this snapshot, never the entity: they may run while it is leased for render.
        let picks = &self.role_picks;
        let (oa_get, om_get, wa_get) = (picks.orch_agent.clone(), picks.orch_model.clone(), picks.worker_agent.clone());
        let (oa_e_set, om_e_set, wa_e_set, wm_e_set) = (this_entity.clone(), this_entity.clone(), this_entity.clone(), this_entity);
        let mut roles_group = SettingGroup::new()
            .title(i.t("set-role-engines"))
            .description(i.t("set-role-engines-hint"))
            .item(
                SettingItem::new(
                    i.t("set-default-engine"),
                    SettingField::dropdown(
                        engine_opts,
                        move |cx| SharedString::from(ag_get.read(cx).agent.code()),
                        move |v, cx| {
                            if let Some(a) = AgentKind::from_code(&v) {
                                ag_set.update(cx, |m, cx| m.set_agent(a, cx));
                            }
                        },
                    ),
                )
                .description(i.t("set-default-engine-hint")),
            )
            .item(SettingItem::new(
                i.t("orch-agent"),
                SettingField::dropdown(
                    role_opts,
                    move |_| SharedString::from(oa_get.clone().unwrap_or_default()),
                    move |v, cx| {
                        let picked = (!v.is_empty()).then(|| v.to_string());
                        moe_host::orchestra::set_global_pick("orch_agent", picked.as_deref());
                        moe_host::orchestra::set_global_pick("orch_model", None);
                        oa_e_set.update(cx, |w, cx| {
                            w.role_picks.orch_agent = picked;
                            w.role_picks.orch_model = None;
                            cx.notify();
                        });
                        oa_set.update(cx, super::app::Moe::board_changed);
                    },
                ),
            ))
            .item(SettingItem::new(
                format!("{} · {}", i.t("orch-agent"), i.t("pick-model")),
                SettingField::dropdown(
                    orch_model_opts,
                    move |_| SharedString::from(om_get.clone().unwrap_or_default()),
                    move |v, cx| {
                        let picked = (!v.is_empty()).then(|| v.to_string());
                        moe_host::orchestra::set_global_pick("orch_model", picked.as_deref());
                        om_e_set.update(cx, |w, cx| {
                            w.role_picks.orch_model = picked;
                            cx.notify();
                        });
                        om_set.update(cx, super::app::Moe::board_changed);
                    },
                ),
            ))
            .item(SettingItem::new(
                i.t("orch-workers"),
                SettingField::dropdown(
                    worker_role_opts,
                    move |_| SharedString::from(wa_get.clone().unwrap_or_default()),
                    move |v, cx| {
                        let picked = (!v.is_empty()).then(|| v.to_string());
                        let def_m = moe_host::orchestra::picks::worker_default_model(eff_orch_agent, picked.as_deref().and_then(AgentKind::from_code), &first_by_agent);
                        moe_host::orchestra::set_global_pick("worker_agent", picked.as_deref());
                        moe_host::orchestra::set_global_pick("worker_model", def_m.as_deref());
                        wa_e_set.update(cx, |w, cx| {
                            w.role_picks.worker_agent = picked;
                            w.role_picks.worker_model = def_m;
                            cx.notify();
                        });
                        wa_set.update(cx, super::app::Moe::board_changed);
                    },
                ),
            ));
        if eff_worker_agent.is_some() {
            roles_group = roles_group.item(SettingItem::new(
                format!("{} · {}", i.t("orch-workers"), i.t("pick-model")),
                SettingField::dropdown(
                    worker_model_opts,
                    move |_| SharedString::from(eff_worker_model.clone().unwrap_or_default()),
                    move |v, cx| {
                        let picked = (!v.is_empty()).then(|| v.to_string());
                        moe_host::orchestra::set_global_pick("worker_model", picked.as_deref());
                        wm_e_set.update(cx, |w, cx| {
                            w.role_picks.worker_model = picked;
                            cx.notify();
                        });
                        wm_set.update(cx, super::app::Moe::board_changed);
                    },
                ),
            ));
        }

        let (found_t, missing_t, no_acc_t, add_acc_t, signin_t, remove_t) = (
            i.t("set-cli-found"),
            i.t("set-cli-missing"),
            i.t("set-account-none"),
            i.t("set-account-add"),
            i.t("set-account-signin"),
            i.t("set-account-remove"),
        );
        let extra_profiles = crate::app::mirror::agent_profiles(&m.mirror);
        let moe_for_profiles = self.main.clone();
        let probe = &self.probe;
        let mut agents = SettingGroup::new().title(i.t("set-cli-status")).description(i.t("set-agents-hint"));
        for a in AgentKind::ALL {
            let path = probe.paths.get(&a).cloned().flatten();
            let account = probe.accounts.get(&a).cloned().flatten();
            let probe_loaded = probe.loaded;
            let mono_cli = mono.clone();
            let (ft, mt, add_t) = (found_t.clone(), missing_t.clone(), add_acc_t.clone());
            let supports_profiles = moe_host::accounts::AgentProfile::env_var(a).is_some();
            let moe_add = moe_for_profiles.clone();
            let desc = match (probe_loaded, &path, &account) {
                (false, _, _) => "…".to_string(),
                (true, Some(_), Some(acc)) => acc.clone(),
                (true, Some(_), None) => no_acc_t.clone(),
                (true, None, _) => String::new(),
            };
            let item = SettingItem::new(
                a.name(),
                SettingField::render(move |_, _, _| {
                    let ok = path.is_some();
                    let moe_btn = moe_add.clone();
                    h_flex()
                        .gap(px(8.))
                        .items_center()
                        .when_some(path.clone(), |d, bp| {
                            d.child(div().font_family(mono_cli.clone()).text_size(px(12.)).text_color(p.subtle).child(bp))
                        })
                        .child({
                            let (label, bg, fg) = if !probe_loaded {
                                (SharedString::from("…"), p.fill, p.subtle)
                            } else if ok {
                                (SharedString::from(ft.clone()), p.green.opacity(if p.dark { 0.16 } else { 0.12 }), p.green)
                            } else {
                                (SharedString::from(mt.clone()), p.fill, p.subtle)
                            };
                            badge(label, bg, fg)
                        })
                        .when(probe_loaded && ok && supports_profiles, |d| {
                            d.child(
                                Button::new(SharedString::from(format!("add-acc-{}", a.code())))
                                    .ghost()
                                    .xsmall()
                                    .label(add_t.clone())
                                    .on_click(move |_, _, cx| {
                                        moe_btn.update(cx, |m, cx| m.add_agent_profile(a, cx));
                                    }),
                            )
                        })
                }),
            );
            agents = agents.item(if desc.is_empty() { item } else { item.description(desc) });

            for prof in extra_profiles.iter().filter(|pr| pr.agent_kind() == Some(a)) {
                let prof_acc = if probe_loaded {
                    probe.profile_accounts.get(&prof.id).and_then(Clone::clone).unwrap_or_else(|| no_acc_t.clone())
                } else {
                    "…".to_string()
                };
                let prof_login = prof.clone();
                let prof_id = prof.id.clone();
                let (si_t, rm_t) = (signin_t.clone(), remove_t.clone());
                let moe_rm = moe_for_profiles.clone();
                agents = agents.item(
                    SettingItem::new(
                        format!("{} · {}", a.name(), prof.label),
                        SettingField::render(move |_, _, _| {
                            let pl = prof_login.clone();
                            let pid = prof_id.clone();
                            let m_rm = moe_rm.clone();
                            h_flex()
                                .gap(px(6.))
                                .items_center()
                                .child(
                                    Button::new(SharedString::from(format!("signin-{pid}")))
                                        .ghost()
                                        .xsmall()
                                        .label(si_t.clone())
                                        .on_click(move |_, _, _| {
                                            if let Err(e) = moe_host::accounts::launch_profile_login(&pl) {
                                                tracing::warn!(profile = %pl.id, error = %e, "profile login failed");
                                            }
                                        }),
                                )
                                .child(
                                    Button::new(SharedString::from(format!("rm-prof-{pid}")))
                                        .ghost()
                                        .xsmall()
                                        .label(rm_t.clone())
                                        .on_click(move |_, _, cx| {
                                            let id = pid.clone();
                                            m_rm.update(cx, |m, cx| m.remove_agent_profile(&id, cx));
                                        }),
                                )
                        }),
                    )
                    .description(prof_acc),
                );
            }
        }
        let (lm_get, lm_set) = (self.main.clone(), self.main.clone());
        let limit_group = SettingGroup::new().title(i.t("set-limit-title")).item(
            SettingItem::new(
                i.t("set-limit-mode"),
                SettingField::dropdown(
                    vec![("sleep".into(), i.t("set-limit-sleep").into()), ("migrate".into(), i.t("set-limit-migrate").into())],
                    move |cx| SharedString::from(lm_get.read(cx).mirror.limit_mode.code()),
                    move |v, cx| {
                        lm_set.update(cx, |m, cx| m.set_limit_mode(moe_core::sleep::LimitMode::from_code(Some(&v)), cx));
                    },
                ),
            )
            .description(i.t("set-limit-hint")),
        );
        // Per project: batch routine [moe] notices into a digest (on) or wake the orchestrator for each (off).
        let mut notices_group = SettingGroup::new().title(i.t("set-notices")).description(i.t("set-notices-hint"));
        for proj in projects.iter().filter(|p| !moe_host::orchestra::is_worker_worktree(p)) {
            let name = proj.file_name().map_or_else(|| proj.display().to_string(), |n| n.to_string_lossy().into_owned());
            let (get_p, set_p) = (proj.clone(), proj.clone());
            notices_group = notices_group.item(SettingItem::new(
                name,
                SettingField::switch(move |_| moe_host::orchestra::notices::batching_enabled(&get_p), move |v, _| moe_host::orchestra::notices::set_batching(&set_p, v)),
            ));
        }
        let agent_groups = vec![roles_group, limit_group, notices_group, crate::settings_signature::group(i, &projects), agents];
        let agents_page = SettingPage::new(i.t("set-engines")).icon(Icon::empty().path(ph!("terminal-window"))).groups(agent_groups);
        let bots_page = SettingPage::new(i.t("set-bots-page")).icon(Icon::empty().path(ph!("chat-circle"))).groups(crate::settings_bots::groups(&self.main, i, p, cx));

        let sidebar_style = gpui::StyleRefinement::default()
            .bg(p.chrome)
            .border_r_1()
            .border_color(p.line)
            .pt(px(14.))
            .pb(px(12.));
        let header_style = gpui::StyleRefinement::default().pt(px(14.)).pr(px(36.));
        div().size_full().bg(p.content).text_color(p.text).child(
            Settings::new("settings")
                .sidebar_width(px(210.))
                .sidebar_style(&sidebar_style)
                .header_style(&header_style)
                .state(&self.state)
                .default_selected_index(SelectIndex { page_ix: 0, group_ix: None })
                .section(SettingSection::new(i.t("set-sec-app")).pages([general, work]))
                .section(SettingSection::new(i.t("set-sec-agents")).pages([agents_page, bots_page, rules_page, plugins_page]))
                .section(SettingSection::new(i.t("set-sec-access")).pages([connections, perms_page])),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::group_permissions;
    use moe_i18n::{I18n, Lang};

    #[test]
    fn group_permissions_deduplicates_and_preserves_order() {
        let perms = vec![
            "ui".into(),
            "read:~/a".into(),
            "read:~/b".into(),
            "open:/Applications/Backboard.app".into(),
            "open:/Applications/Backboard.app".into(),
            "open:~/git/backboard".into(),
        ];
        let grouped = group_permissions(&perms, &I18n::new(Lang::En));
        assert_eq!(grouped.len(), 3);
        assert_eq!((grouped[0].0.as_str(), grouped[0].3.len()), ("ui", 0));
        assert_eq!((grouped[1].0.as_str(), grouped[1].3.len()), ("read", 2));
        assert_eq!((grouped[2].0.as_str(), grouped[2].3.len()), ("open", 2));
    }
}
