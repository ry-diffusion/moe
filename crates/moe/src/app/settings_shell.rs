//! What the Settings panel (`moe_ui::settings`, card #698) asks of the shell: the settings it names by [`SettingKey`], the CLIs and accounts
//! it probes off the UI thread, the plugins' folder, the rules files, the permission rules and the rows only this machine can serve (the
//! daemon listener and pairing, the push topic, the remote client). The keys and the effects are the ones the old window had; the token
//! of a paired device or of a remote host never leaves the shell: the panel gets only the words it shows.

use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity, Window};
use moe_acp::AgentKind;
use moe_core::Level;
use moe_host::accounts::AgentProfile;
use moe_host::bots::{Bot, BotTools};
use moe_i18n::{I18n, Lang};
use moe_ui::settings::{BotCard, BotField, BotsModel, CliProbe, CliRow, CustomBot, NativeRow, PluginCard, ProfileRow, RuleOption, Saved, SettingKey};

use super::Moe;

/// Background-probed CLI binary paths, signed-in accounts, and per-profile accounts so `render` never blocks the UI thread on filesystem /
/// `PATH` walks.
#[derive(Clone, Debug, Default)]
pub(crate) struct SettingsProbe {
    loaded: bool,
    paths: HashMap<AgentKind, Option<String>>,
    accounts: HashMap<AgentKind, Option<String>>,
    profile_accounts: HashMap<String, Option<String>>,
}

impl SettingsProbe {
    fn collect(profiles: &[AgentProfile]) -> Self {
        let mut out = Self { loaded: true, ..Self::default() };
        for e in moe_host::accounts::look(profiles) {
            out.paths.insert(e.agent, e.path);
            out.accounts.insert(e.agent, e.signed_in);
            out.profile_accounts.extend(e.profiles);
        }
        out
    }
}

/// Cached SQLite orchestra role picks so a render and a dropdown's getter never hit SQLite on every frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RolePicks {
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

/// The shell's side of the panel: what it caches, and the native rows' controllers.
pub(crate) struct SettingsShell {
    probe: SettingsProbe,
    probe_rev: u64,
    role_picks: RolePicks,
    /// The accounts the last probe looked at (a change is a reason to probe again).
    profiles_seen: Option<Vec<(String, String, String)>>,
    pub(crate) push_ui: crate::settings_push::PushUi,
    pub(crate) remote_ui: Option<Entity<crate::settings_remote::RemoteSection>>,
    pub(crate) machines_ui: Option<Entity<crate::settings_machines::MachinesSection>>,
    #[cfg(debug_assertions)]
    pub(crate) connect_ui: Option<Entity<crate::settings_connect::ConnectSection>>,
    i18n: Option<Arc<I18n>>,
    /// False draws the native rows disabled, as a device without them does (the browser). A test turns it off.
    pub(crate) native: bool,
}

impl Default for SettingsShell {
    fn default() -> Self {
        Self {
            probe: SettingsProbe::default(),
            probe_rev: 0,
            role_picks: RolePicks::default(),
            profiles_seen: None,
            push_ui: crate::settings_push::PushUi::default(),
            remote_ui: None,
            machines_ui: None,
            #[cfg(debug_assertions)]
            connect_ui: None,
            i18n: None,
            native: true,
        }
    }
}

fn engine_options() -> Vec<(String, String)> {
    AgentKind::ALL.iter().map(|a| (a.code().to_string(), a.name().to_string())).collect()
}

fn model_options(models: Vec<moe_host::session::ModelOpt>) -> Vec<(String, String)> {
    models.into_iter().map(|md| (md.id, md.name)).collect()
}

fn bot_avatar(b: &Bot) -> String {
    if b.avatar.is_empty() { b.name.chars().next().map_or_default(String::from) } else { b.avatar.clone() }
}

impl Moe {
    /// The role picks as the dropdowns show them: what is stored, and what the engines and models make of it.
    fn ss_roles(&self) -> moe_host::orchestra::picks::RoleState {
        let picks = &self.settings_shell.role_picks;
        moe_host::orchestra::picks::role_pick_state(
            moe_host::orchestra::picks::RawPicks { orch_agent: picks.orch_agent.as_deref(), orch_model: picks.orch_model.as_deref(), worker_agent: picks.worker_agent.as_deref(), worker_model: picks.worker_model.as_deref() },
            self.agent,
            &self.first_model_by_agent(),
        )
    }

    pub(crate) fn ss_roles_worker_agent(&self) -> Option<AgentKind> {
        self.ss_roles().worker_agent
    }

    pub(crate) fn ss_flag(&self, key: &SettingKey) -> bool {
        match key {
            SettingKey::Notifications => self.notifications,
            SettingKey::ProgressInHeader => self.toasts.header(),
            SettingKey::TasksFull => self.ui.tasks_full,
            SettingKey::GroupColumn => self.ui.group_column,
            SettingKey::Thinking => self.thinking_expanded,
            SettingKey::BlastRadius => self.blast_radius.load(std::sync::atomic::Ordering::Relaxed),
            SettingKey::AutoArchive => self.auto_archive,
            SettingKey::IoWarning => self.io_warning,
            SettingKey::AutoContinue => self.door_auto_continue(),
            SettingKey::Figcraft => self.start_figcraft,
            SettingKey::RunTask => moe_host::run_task::enabled(),
            SettingKey::Notices(project) => moe_host::orchestra::notices::batching_enabled(project),
            SettingKey::Bot(n, BotField::Board) => self.bots_custom().get(*n).is_some_and(|b| b.tools == BotTools::Board),
            _ => false,
        }
    }

    pub(crate) fn ss_set_flag(&mut self, key: &SettingKey, on: bool, cx: &mut Context<Self>) {
        match key {
            SettingKey::Notifications => self.notifications = on,
            SettingKey::ProgressInHeader => self.toasts.set_header(on),
            SettingKey::TasksFull => self.ui.tasks_full = on,
            SettingKey::GroupColumn => {
                self.ui.group_column = on;
                self.door_set_group_column(on);
            }
            SettingKey::Thinking => self.thinking_expanded = on,
            SettingKey::BlastRadius => self.blast_radius.store(on, std::sync::atomic::Ordering::Relaxed),
            SettingKey::AutoArchive => self.auto_archive = on,
            SettingKey::IoWarning => self.io_warning = on,
            SettingKey::AutoContinue => self.door_set_auto_continue(on),
            SettingKey::Figcraft => self.start_figcraft = on,
            SettingKey::RunTask => {
                moe_host::run_task::set_enabled(on);
                // Off cancels the queued and running runs and removes the logs (it waits for the runners): never on the UI thread.
                if !on {
                    cx.background_spawn(async move { moe_host::run_task::disable_cleanup() }).detach();
                }
                cx.notify();
                return;
            }
            SettingKey::Notices(project) => {
                moe_host::orchestra::notices::set_batching(project, on);
                return;
            }
            SettingKey::Bot(n, BotField::Board) => {
                let n = *n;
                self.edit_bots(
                    |l| {
                        if let Some(b) = l.get_mut(n) {
                            b.tools = if on { BotTools::Board } else { BotTools::None };
                        }
                    },
                    cx,
                );
                return;
            }
            other => {
                tracing::warn!(?other, "settings: not a switch");
                return;
            }
        }
        self.save_settings();
        cx.notify();
    }

    pub(crate) fn ss_text(&self, key: &SettingKey) -> String {
        let picks = &self.settings_shell.role_picks;
        match key {
            SettingKey::Appearance => self.appearance.clone(),
            SettingKey::ChatStyle => self.ui.style.code().to_string(),
            SettingKey::Language => self.i18n.lang.code().to_string(),
            SettingKey::KeepAwake => self.mirror.keep_awake_mode.code().to_string(),
            SettingKey::ThinkingDisplay => self.thinking_display().to_string(),
            SettingKey::Orchestrator => self.level.code().to_string(),
            SettingKey::DefaultEngine => self.agent.code().to_string(),
            SettingKey::OrchAgent => picks.orch_agent.clone().unwrap_or_default(),
            SettingKey::OrchModel => picks.orch_model.clone().unwrap_or_default(),
            SettingKey::WorkerAgent => picks.worker_agent.clone().unwrap_or_default(),
            SettingKey::WorkerModel => self.ss_roles().worker_model.unwrap_or_default(),
            SettingKey::LimitMode => self.mirror.limit_mode.code().to_string(),
            SettingKey::SignMode(project) => moe_host::attribution::mode_of(project.as_deref()).to_string(),
            SettingKey::SignCommit => moe_host::attribution::global_texts().0,
            SettingKey::SignPr => moe_host::attribution::global_texts().1,
            SettingKey::Bot(n, field) => {
                let list = self.bots_custom();
                let Some(b) = list.get(*n) else { return String::new() };
                match field {
                    BotField::Name => b.name.clone(),
                    BotField::Avatar => b.avatar.clone(),
                    BotField::Engine => b.agent.clone().unwrap_or_else(|| "own".into()),
                    BotField::Account => b.profile_id.clone().unwrap_or_else(|| "default".into()),
                    BotField::Instructions => b.instructions.clone(),
                    BotField::Board => String::new(),
                }
            }
            _ => String::new(),
        }
    }

    pub(crate) fn ss_options(&self, key: &SettingKey) -> Vec<(String, String)> {
        let i = &self.i18n;
        let with = |first: (&str, String), rest: Vec<(String, String)>| std::iter::once((first.0.to_string(), first.1)).chain(rest).collect::<Vec<_>>();
        match key {
            SettingKey::Language => vec![("en".into(), "English".into()), ("pt-BR".into(), "Português (Brasil)".into())],
            SettingKey::KeepAwake => moe_host::keep_awake::KeepAwakeMode::ALL.iter().map(|m| (m.code().to_string(), i.t(&format!("keep-awake-{}", m.code())))).collect(),
            SettingKey::ThinkingDisplay => moe_host::settings::THINKING_DISPLAYS.iter().map(|k| ((*k).to_string(), i.t(&format!("thinking-{k}")))).collect(),
            SettingKey::Orchestrator => Level::ALL.iter().map(|l| (l.code().to_string(), i.t(&format!("lvl-name-{}", l.code())))).collect(),
            SettingKey::DefaultEngine => engine_options(),
            SettingKey::OrchAgent => with(("", i.t("model-default")), engine_options()),
            SettingKey::WorkerAgent => with(("", i.t("orch-workers-auto")), engine_options()),
            SettingKey::OrchModel => with(("", i.t("model-default")), model_options(self.models_for(self.ss_roles().orch_agent))),
            SettingKey::WorkerModel => {
                let roles = self.ss_roles();
                let mut v = Vec::new();
                if roles.worker_same_agent {
                    v.push((String::new(), i.t("model-default")));
                }
                if let Some(wa) = roles.worker_agent {
                    v.extend(model_options(self.models_for(wa)));
                }
                v
            }
            SettingKey::LimitMode => vec![("sleep".into(), i.t("set-limit-sleep")), ("migrate".into(), i.t("set-limit-migrate"))],
            SettingKey::SignMode(project) => crate::settings_signature::options(i, project.is_some()),
            SettingKey::Bot(_, BotField::Engine) => with(("own", i.t("set-bot-engine-own")), engine_options()),
            _ => Vec::new(),
        }
    }

    pub(crate) fn ss_set_text(&mut self, key: &SettingKey, v: String, cx: &mut Context<Self>) {
        let picked = (!v.is_empty()).then(|| v.clone());
        match key {
            // Card #756: the style is on screen at the next frame (the rows read it every frame) and is saved; no restart.
            SettingKey::ChatStyle => {
                self.ui.set_style(moe_ui::chat_look::Style::from_setting(Some(&v)));
                self.save_settings();
                cx.notify();
            }
            SettingKey::KeepAwake => {
                if let Some(m) = moe_host::keep_awake::KeepAwakeMode::from_code(&v) {
                    self.set_keep_awake_mode(m, cx);
                }
            }
            SettingKey::ThinkingDisplay => {
                self.set_thinking_display(v);
                cx.notify();
            }
            SettingKey::Orchestrator => {
                if let Some(l) = Level::ALL.into_iter().find(|l| l.code() == v) {
                    self.set_level(l, cx);
                }
            }
            SettingKey::DefaultEngine => {
                if let Some(a) = AgentKind::from_code(&v) {
                    self.set_agent(a, cx);
                }
            }
            SettingKey::OrchAgent => {
                self.settings_shell.role_picks.orch_model = moe_host::orchestra::picks::set_role_agent("orch", AgentKind::from_code(&v), self.agent, &self.first_model_by_agent());
                self.settings_shell.role_picks.orch_agent = picked;
                self.board_changed(cx);
                cx.notify();
            }
            SettingKey::OrchModel => {
                moe_host::orchestra::set_global_pick("orch_model", picked.as_deref());
                self.settings_shell.role_picks.orch_model = picked;
                self.board_changed(cx);
                cx.notify();
            }
            SettingKey::WorkerAgent => {
                self.settings_shell.role_picks.worker_model = moe_host::orchestra::picks::set_role_agent("worker", AgentKind::from_code(&v), self.agent, &self.first_model_by_agent());
                self.settings_shell.role_picks.worker_agent = picked;
                self.board_changed(cx);
                cx.notify();
            }
            SettingKey::WorkerModel => {
                moe_host::orchestra::set_global_pick("worker_model", picked.as_deref());
                self.settings_shell.role_picks.worker_model = picked;
                self.board_changed(cx);
                cx.notify();
            }
            SettingKey::LimitMode => self.set_limit_mode(moe_core::sleep::LimitMode::from_code(Some(&v)), cx),
            SettingKey::SignMode(project) => moe_host::attribution::pick_mode(project.as_deref(), &v),
            SettingKey::SignCommit => {
                let (_, pr) = moe_host::attribution::global_texts();
                moe_host::attribution::set_global_texts(&v, &pr);
            }
            SettingKey::SignPr => {
                let (commit, _) = moe_host::attribution::global_texts();
                moe_host::attribution::set_global_texts(&commit, &v);
            }
            SettingKey::Bot(n, field) => {
                let (n, field) = (*n, *field);
                self.edit_bots(
                    move |l| {
                        let Some(b) = l.get_mut(n) else { return };
                        match field {
                            BotField::Name => b.name = v,
                            BotField::Avatar => b.avatar = v,
                            BotField::Engine => {
                                b.agent = (v != "own").then_some(v);
                                // An account belongs to an engine: a new engine starts on its default account.
                                b.profile_id = None;
                            }
                            BotField::Account => b.profile_id = (v != "default").then_some(v),
                            BotField::Instructions => b.instructions = v,
                            BotField::Board => {}
                        }
                    },
                    cx,
                );
            }
            other => tracing::warn!(?other, "settings: not a text or a pick"),
        }
    }

    pub(crate) fn ss_set_text_in(&mut self, key: &SettingKey, v: String, window: Option<&mut Window>, cx: &mut Context<Self>) {
        match key {
            SettingKey::Language => {
                if let Some(lang) = Lang::from_code(&v) {
                    self.set_lang(lang, cx);
                }
            }
            SettingKey::Appearance => {
                self.appearance = v;
                self.save_settings();
                cx.notify();
                crate::theme::apply_theme(window, cx);
            }
            other => self.ss_set_text(other, v, cx),
        }
    }

    /// A client changed a setting this window keeps in memory (card MOE-1224): it takes the value as if it was picked here. What the Host
    /// keeps arrives with its snapshot.
    pub(crate) fn take_preference(&mut self, p: moe_proto::Preference, cx: &mut Context<Self>) {
        use moe_proto::Preference as P;
        let (key, on) = match p {
            P::GroupColumn(on) => (SettingKey::GroupColumn, on),
            P::Thinking(on) => (SettingKey::Thinking, on),
            P::TasksFull(on) => (SettingKey::TasksFull, on),
            P::ProgressInHeader(on) => (SettingKey::ProgressInHeader, on),
            P::AutoArchive(on) => (SettingKey::AutoArchive, on),
            P::Notifications(on) => (SettingKey::Notifications, on),
            P::IoWarning(on) => (SettingKey::IoWarning, on),
            P::StartDesignTool(on) => (SettingKey::Figcraft, on),
            P::Language(v) => return self.ss_set_text_in(&SettingKey::Language, v, None, cx),
            P::Appearance(v) => return self.ss_set_text_in(&SettingKey::Appearance, v, None, cx),
            P::ChatStyle(v) => return self.ss_set_text(&SettingKey::ChatStyle, v, cx),
            P::OrchestratorLevel(v) => return self.ss_set_text(&SettingKey::Orchestrator, v, cx),
            P::DefaultAgent(v) => return self.ss_set_text(&SettingKey::DefaultEngine, v, cx),
            P::PushAddress(v) => {
                self.push_url = v.map(|v| v.0.trim().to_string()).filter(|u| !u.is_empty());
                self.settings_shell.push_ui = Default::default();
                self.save_settings();
                return cx.notify();
            }
            P::RoleAgent { .. } | P::RoleModel { .. } => {
                self.ss_probe(cx);
                return self.board_changed(cx);
            }
            P::KeepAwake(_) | P::ThinkingDisplay(_) | P::LimitMode(_) | P::AutoContinue(_) | P::Signature { .. } | P::SignatureCommit(_) | P::SignaturePr(_) | P::RunTask(_) | P::BatchNotices { .. } | P::NoticeMinutes(_) | P::HeavySlots(_) | P::GateSlots(_) | P::BuildCores(_) => {
                return cx.notify();
            }
        };
        self.ss_set_flag(&key, on, cx);
    }

    pub(crate) fn ss_plugins(&self) -> Vec<PluginCard> {
        self.mirror
            .plugins
            .iter()
            .map(|p| PluginCard { name: p.name.clone(), version: p.version.clone(), description: p.description.clone(), builtin: p.builtin, enabled: p.enabled, error: p.error.clone(), permissions: p.permissions.clone(), icon: p.icon.clone() })
            .collect()
    }

    pub(crate) fn ss_open_plugins_dir(&self, cx: &mut Context<Self>) {
        let dir = moe_plugins::plugins_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = moe_ui::platform::platform(cx).open_path(dir.as_os_str());
    }

    /// Looks at the CLIs, the accounts and the stored picks off the UI thread; what it finds is cached for the panel.
    pub(crate) fn ss_probe(&mut self, cx: &mut Context<Self>) {
        let profiles = super::mirror::agent_profiles(&self.mirror);
        self.settings_shell.profiles_seen = Some(profile_stamp(&self.mirror));
        cx.spawn(async move |this, cx| {
            let (probe, picks) = cx.background_executor().spawn(async move { (SettingsProbe::collect(&profiles), RolePicks::load()) }).await;
            let _ = this.update(cx, |this, cx| {
                this.settings_shell.probe = probe;
                this.settings_shell.role_picks = picks;
                this.settings_shell.probe_rev += 1;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn ss_seen(&mut self, cx: &mut Context<Self>) {
        let now = profile_stamp(&self.mirror);
        if self.settings_shell.profiles_seen.as_ref().is_some_and(|seen| *seen != now) {
            self.ss_probe(cx);
        }
    }

    pub(crate) fn ss_cli(&self) -> CliProbe {
        let probe = &self.settings_shell.probe;
        let profiles = super::mirror::agent_profiles(&self.mirror);
        let rows = AgentKind::ALL
            .into_iter()
            .map(|a| CliRow {
                code: a.code().to_string(),
                name: a.name().to_string(),
                path: probe.paths.get(&a).cloned().flatten(),
                account: probe.accounts.get(&a).cloned().flatten(),
                supports_profiles: AgentProfile::env_var(a).is_some(),
                profiles: profiles
                    .iter()
                    .filter(|p| p.agent_kind() == Some(a))
                    .map(|p| ProfileRow { id: p.id.clone(), label: p.label.clone(), account: probe.profile_accounts.get(&p.id).and_then(Clone::clone) })
                    .collect(),
            })
            .collect();
        CliProbe { loaded: probe.loaded, rows }
    }

    pub(crate) fn ss_sign_in(&self, profile: &str) {
        let Some(pl) = super::mirror::agent_profiles(&self.mirror).into_iter().find(|p| p.id == profile) else { return };
        if let Err(e) = moe_host::accounts::launch_profile_login(&pl) {
            tracing::warn!(profile = %pl.id, error = %e, "profile login failed");
        }
    }

    pub(crate) fn ss_bots(&self) -> BotsModel {
        let all = self.door_bots().to_vec();
        let i = &self.i18n;
        let custom: Vec<Bot> = all.iter().filter(|b| !b.builtin).cloned().collect();
        let builtin = all
            .iter()
            .filter(|b| b.builtin)
            .map(|b| BotCard { title: format!("{} @{} · {}", bot_avatar(b), b.name, i.t("set-bot-builtin")), about: i.t(&format!("bot-{}-about", b.id)), cost: self.bot_cost(b) })
            .collect();
        let custom_rows = custom
            .iter()
            .map(|b| {
                let agent = b.agent.as_deref().and_then(AgentKind::from_code);
                CustomBot {
                    title: format!("{} @{}", bot_avatar(b), b.name),
                    has_engine: agent.is_some(),
                    accounts: agent.map_or_else(Vec::new, |a| self.agent_profiles().iter().filter(|p| p.agent == a.code()).map(|p| (p.id.clone(), p.label.clone())).collect()),
                    cost: self.bot_cost(b),
                }
            })
            .collect();
        BotsModel { builtin, custom: custom_rows, max: moe_host::bots::MAX_CUSTOM, next_name: crate::settings_bots::new_name(&custom) }
    }

    pub(crate) fn ss_bot_add(&mut self, name: String, cx: &mut Context<Self>) {
        self.edit_bots(|l| l.push(Bot { id: String::new(), name, avatar: String::new(), agent: None, profile_id: None, instructions: String::new(), tools: BotTools::None, builtin: false }), cx);
    }

    pub(crate) fn ss_bot_delete(&mut self, n: usize, cx: &mut Context<Self>) {
        self.edit_bots(
            |l| {
                if n < l.len() {
                    l.remove(n);
                }
            },
            cx,
        );
    }

    pub(crate) fn ss_rule_files(&self) -> Vec<RuleOption> {
        let home = moe_db::home_dir();
        let short = |path: &Path| path.strip_prefix(&home).map_or_else(|_| path.display().to_string(), |rel| format!("~/{}", rel.display()));
        let i = &self.i18n;
        moe_host::rule_files::rule_files(&home, &self.mirror.projects)
            .into_iter()
            .map(|f| {
                let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
                let label = match &f.project {
                    Some(p) => format!("{} · {}", name(p).unwrap_or_else(|| p.display().to_string()), name(&f.path).unwrap_or_default()),
                    None => format!("{} · {}", i.t("set-rules-global"), short(&f.path)),
                };
                RuleOption { path: f.path, label }
            })
            .collect()
    }

    pub(crate) fn ss_rule_save(path: &Path, text: &str, opened: Option<&str>, force: bool) -> std::io::Result<Saved> {
        Ok(match moe_host::rule_files::save(path, text, opened, force)? {
            moe_host::rule_files::Saved::Done => Saved::Done,
            moe_host::rule_files::Saved::Conflict => Saved::Conflict,
        })
    }

    pub(crate) fn ss_perm_scopes(&self) -> Vec<String> {
        let mut out: Vec<String> = self.mirror.projects.iter().map(|p| p.display().to_string()).collect();
        for p in self.mirror.perm_rules.iter().filter_map(|r| r.project.clone()) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
        out
    }

    /// What the panel shows of the shell, as one number (the old window's fingerprint, plus what the new pages read live).
    pub(crate) fn ss_stamp(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            self.i18n.lang.code(),
            self.level.code(),
            self.thinking_display(),
            self.thinking_expanded,
            self.notifications,
            self.agent.code(),
            self.mirror.projects.len(),
            self.mirror.perm_rules.len(),
            self.mirror.plugins.iter().map(|p| (p.name.clone(), p.enabled, p.error.clone())).collect::<Vec<_>>(),
            profile_stamp(&self.mirror),
            AgentKind::ALL.into_iter().map(|a| (a, self.models_for(a).len())).collect::<Vec<_>>(),
        )
            .hash(&mut h);
        (
            self.appearance.as_str(),
            self.ui.style,
            self.mirror.keep_awake_mode.code(),
            self.mirror.limit_mode.code(),
            (self.toasts.header(), self.blast_radius.load(std::sync::atomic::Ordering::Relaxed), self.auto_archive, self.io_warning, self.start_figcraft),
            format!("{:?}", self.settings_shell.role_picks),
            self.settings_shell.probe_rev,
            self.door_bots().iter().map(|b| format!("{b:?}")).collect::<Vec<_>>(),
        )
            .hash(&mut h);
        h.finish()
    }

    /// The i18n of the window as the native rows keep it (made again only when the language changes).
    fn ss_i18n_arc(&mut self) -> Arc<I18n> {
        match &self.settings_shell.i18n {
            Some(existing) if existing.lang == self.i18n.lang => existing.clone(),
            _ => {
                let fresh = Arc::new(I18n::new(self.i18n.lang));
                self.settings_shell.i18n = Some(fresh.clone());
                fresh
            }
        }
    }

    pub(crate) fn ss_native_item(&mut self, row: NativeRow, window: &mut Window, cx: &mut Context<Self>) -> gpui::component::setting::SettingItem {
        let i = self.ss_i18n_arc();
        let p = crate::theme::Pal::of(cx);
        match row {
            NativeRow::Push => crate::settings_push::item(self, &i, p, window, cx),
            NativeRow::Remote => crate::settings_remote::item(self, &i, cx),
            NativeRow::Machines => crate::settings_machines::item(self, &i, window, cx),
            #[cfg(debug_assertions)]
            NativeRow::Connect => crate::settings_connect::item(self, &i, window, cx),
            #[cfg(not(debug_assertions))]
            NativeRow::Connect => {
                let _ = window;
                gpui::component::setting::SettingItem::new(i.t("set-connect"), gpui::component::setting::SettingField::render(|_, _, _| gpui::div()))
            }
        }
    }
}

/// The accounts, as the panel's old fingerprint compared them.
fn profile_stamp(m: &moe_ui::mirror::ShellMirror) -> Vec<(String, String, String)> {
    m.agent_profiles.iter().map(|p| (p.id.clone(), p.agent.clone(), p.label.clone())).collect()
}

/// The folders whose notices can be batched (a worker's own folder is not one).
pub(crate) fn notice_projects(projects: &[PathBuf]) -> Vec<PathBuf> {
    projects.iter().filter(|p| !moe_host::orchestra::is_worker_worktree(p)).cloned().collect()
}
