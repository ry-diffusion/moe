//! The few choices worth remembering between launches, as one JSON value in the
//! database's settings table (imported once from the old settings.json).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::keep_awake::KeepAwakeMode;
use crate::orchestra::{self, Refusal};
use moe_proto::{Command, ErrorCode, ProtoError, Reason, SettingsValues};
use moe_core::sidebar_layout::SidebarLayout;

/// The saved settings. The field ORDER is the on-disk key order (frozen by `format_tests`), and
/// every reader is lenient like the hand-written loader was: a wrong-typed value is dropped, never
/// an error, so one bad field cannot reset the rest.
#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "lenient")]
    pub lang: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub agent: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub cwd: Option<PathBuf>,
    #[serde(deserialize_with = "lenient")]
    pub level: Option<String>,
    /// Project folders shown in the sidebar, in order.
    #[serde(deserialize_with = "lenient_vec")]
    pub projects: Vec<PathBuf>,
    /// Plugin name → enabled, over each plugin's default.
    #[serde(deserialize_with = "lenient_map")]
    pub plugins: BTreeMap<String, bool>,
    /// Plugin name → the permissions the user approved when enabling it (user plugins only run when they still match).
    #[serde(deserialize_with = "lenient_approved")]
    pub plugin_approved: BTreeMap<String, Vec<String>>,
    #[serde(deserialize_with = "lenient")]
    pub thinking: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub thinking_display: Option<String>,
    /// Permission mode new sessions start in (the last one picked).
    #[serde(deserialize_with = "lenient")]
    pub perm_mode: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub inspector: Option<bool>,
    #[serde(deserialize_with = "lenient")]
    pub sidebar: Option<bool>,
    /// macOS notifications and the Dock badge (on unless turned off).
    #[serde(deserialize_with = "lenient")]
    pub notifications: Option<bool>,
    /// Display names and icons the user gave projects, by folder.
    #[serde(deserialize_with = "lenient_map")]
    pub names: BTreeMap<String, String>,
    #[serde(deserialize_with = "lenient_map")]
    pub icons: BTreeMap<String, String>,
    #[serde(deserialize_with = "lenient")]
    pub feat_blast_radius: Option<bool>,
    /// Height of the Design tab's grid thumbnails (logical px).
    #[serde(deserialize_with = "lenient")]
    pub design_thumb_h: Option<f32>,
    /// What to do when a plan limit is hit: "sleep" (default) or "migrate".
    #[serde(deserialize_with = "lenient")]
    pub limit_mode: Option<String>,
    /// "system" (default), "light" or "dark".
    #[serde(deserialize_with = "lenient")]
    pub appearance: Option<String>,
    /// Archive finished workers/reviewers by themselves and bring them back when needed (on unless turned off).
    #[serde(deserialize_with = "lenient")]
    pub auto_archive: Option<bool>,
    /// The title bar's "Slow I/O" warning (card #302); off until its thresholds are checked on slow disks.
    #[serde(deserialize_with = "lenient")]
    pub io_warning: Option<bool>,
    /// Continue by itself after a transient turn failure (card #458); off until validated.
    #[serde(deserialize_with = "lenient")]
    pub auto_continue: Option<bool>,
    /// ntfy topic URL for phone pushes (a secret; unset = off).
    #[serde(deserialize_with = "lenient")]
    pub push_url: Option<String>,
    /// Projects whose sidebar group is folded.
    #[serde(deserialize_with = "lenient_vec")]
    pub collapsed: Vec<PathBuf>,
    /// "off", "`while_agents_run`" (default) or "always"; the old manual toggle was a bool under this key.
    #[serde(serialize_with = "ser_keep_awake", deserialize_with = "de_keep_awake")]
    pub keep_awake: Option<KeepAwakeMode>,
    /// Plugin progress notices show in the title bar instead of a toast (card #485, ADR 0059); on unless set to false.
    #[serde(deserialize_with = "lenient")]
    pub progress_in_header: Option<bool>,
    /// The sidebar's project groups, their order and what is folded (card #735). Absent or malformed: the flat list of before.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "SidebarLayout::is_default")]
    pub sidebar_layout: SidebarLayout,
    /// The composer's tasks item as one full line (card #855): on only when true; absent, the compact item. Additive like the group
    /// column: not written while `None`, so a file of before is written as before.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub tasks_full: Option<bool>,
    /// The chat's style (card #756): "antigravity", "moe" (MOE-1556), or absent for the default ("claude"). The UI reads it leniently
    /// (`moe_ui::chat_look::Style::from_setting`): a value it does not know is the default.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub chat_style: Option<String>,
    /// The group column at the left of the sidebar (card #771): on only when true. Left out of the file while it was never turned on,
    /// so a file of before is written as before.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub group_column: Option<bool>,
    /// The board's Paused lane folded to a strip (card #1092): written only while it is folded, like the group column.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub paused_folded: Option<bool>,
}

/// A value of the right type, else the default.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

/// The elements of an array that parse (anything else is skipped; not an array = empty).
fn lenient_vec<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(a) => a.into_iter().filter_map(|x| serde_json::from_value(x).ok()).collect(),
        _ => vec![],
    })
}

/// The entries of an object whose value parses (the rest are skipped; not an object = empty).
fn lenient_map<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<BTreeMap<String, T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Object(o) => o.into_iter().filter_map(|(k, x)| Some((k, serde_json::from_value(x).ok()?))).collect(),
        _ => BTreeMap::new(),
    })
}

/// `plugin_approved`: every key stays, its list keeps only the strings.
fn lenient_approved<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Vec<String>>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Object(o) => o
            .into_iter()
            .map(|(k, x)| (k, x.as_array().map_or_default(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())))
            .collect(),
        _ => BTreeMap::new(),
    })
}

fn de_keep_awake<'de, D: Deserializer<'de>>(d: D) -> Result<Option<KeepAwakeMode>, D::Error> {
    Ok(Some(KeepAwakeMode::from_value(&Value::deserialize(d)?)))
}

#[allow(clippy::ref_option, clippy::trivially_copy_pass_by_ref)] // serde's serialize_with signature
fn ser_keep_awake<S: Serializer>(m: &Option<KeepAwakeMode>, s: S) -> Result<S::Ok, S::Error> {
    m.map(KeepAwakeMode::code).serialize(s)
}

/// The app data directory. Under `cfg(test)` or the `test-support` feature it is a per-process
/// temp directory instead, so backups, transcripts saved aside, profiles and the like can never
/// land in the user's real one (a leak made once, in card #350).
pub fn data_dir() -> PathBuf {
    if cfg!(any(test, feature = "test-support")) {
        std::env::temp_dir().join(format!("moe-test-data-{}", std::process::id()))
    } else {
        moe_db::data_dir()
    }
}

/// The user's folder, where the engines keep their accounts and their global rules; a folder of the tests' own under test.
pub fn home_dir() -> PathBuf {
    if cfg!(any(test, feature = "test-support")) { data_dir().join("home") } else { moe_db::home_dir() }
}

impl Settings {
    pub fn load() -> Self {
        let text = crate::store::read("load settings", |db| db.setting("app")).flatten().or_else(|| {
            let old = std::fs::read_to_string(data_dir().join("settings.json")).ok()?;
            tracing::info!("settings imported from settings.json");
            Some(old)
        });
        let Some(text) = text else { return Settings::default() };
        Self::from_json(&text)
    }

    /// Settings from the saved JSON text; unreadable text gives the defaults.
    pub(crate) fn from_json(text: &str) -> Self {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "settings unreadable; using defaults");
            Settings::default()
        });
        s.projects.retain(|p| p.is_dir());
        // Workers' worktrees that older versions saved as projects by mistake.
        s.projects.retain(|p| {
            let worker = crate::orchestra::is_worker_worktree(p);
            if worker {
                tracing::info!(project = %p.display(), "worker worktree dropped from the projects");
            }
            !worker
        });
        // A file without the key (or a fresh one) gets the default mode.
        s.keep_awake.get_or_insert_default();
        s
    }

    pub fn save(&self) {
        let text = self.to_json();
        crate::store::send("save settings", move |db| db.set_setting("app", &text));
    }

    /// The stored text with only the Host's project keys replaced: every other key, and one this build does not know, stays as it is.
    fn text_with_projects(stored: Option<&str>, h: &ProjectKeys) -> String {
        let mut v: serde_json::Value = stored.and_then(|t| serde_json::from_str(t).ok()).filter(serde_json::Value::is_object).unwrap_or_else(|| serde_json::json!(Settings::default()));
        (v["projects"], v["names"], v["icons"]) = (serde_json::json!(h.projects), serde_json::json!(h.names), serde_json::json!(h.icons));
        if h.layout.is_default() {
            v.as_object_mut().map(|o| o.remove("sidebar_layout"));
        } else {
            v["sidebar_layout"] = serde_json::json!(h.layout);
        }
        v.to_string()
    }

    /// The exact text stored under the `app` setting.
    fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

struct ProjectKeys {
    projects: Vec<PathBuf>,
    names: BTreeMap<String, String>,
    icons: BTreeMap<String, String>,
    layout: moe_core::sidebar_layout::SidebarLayout,
}

impl crate::host::Host {
    /// Saves the project list, names, icons and sidebar layout (card #1124), with or without a window. Read and written on the writer
    /// thread, after every save queued before it, so neither side's keys are lost.
    pub fn save_projects(&self) {
        let keys = ProjectKeys { projects: self.projects.clone(), names: self.project_names.clone(), icons: self.custom_icons.clone(), layout: self.sidebar_layout.clone() };
        crate::store::send("save projects", move |db| {
            let stored = db.setting("app")?.or_else(|| std::fs::read_to_string(data_dir().join("settings.json")).ok());
            db.set_setting("app", &Settings::text_with_projects(stored.as_deref(), &keys))
        });
    }
}

/// Saves the setting of the blast radius alone.
pub fn save_blast_radius(on: bool) {
    crate::store::send("save blast radius", move |db| write_key(db, "feat_blast_radius", on.into()));
}

/// Saves one key of the settings alone and says whether it was written.
pub(crate) async fn save_key(key: &'static str, value: Value) -> bool {
    crate::store::call("save a setting", move |db| write_key(db, key, value)).await.is_some()
}

/// Writes `key` in the stored settings on the writer thread, after every save queued before it; every other key stays as it is, as
/// [`crate::host::Host::save_projects`] does.
fn write_key(db: &mut moe_db::Db, key: &str, value: Value) -> moe_db::Result<()> {
    let stored = db.setting("app")?.or_else(|| std::fs::read_to_string(data_dir().join("settings.json")).ok());
    let mut v: Value = stored.and_then(|t| serde_json::from_str(&t).ok()).filter(Value::is_object).unwrap_or_else(|| serde_json::json!(Settings::default()));
    v[key] = value;
    db.set_setting("app", &v.to_string())
}

/// The codes of the settings that are a choice and have no type of their own. The first is the default.
pub const APPEARANCES: [&str; 3] = ["system", "light", "dark"];
pub const CHAT_STYLES: [&str; 3] = ["claude", "antigravity", "moe"];
pub const THINKING_DISPLAYS: [&str; 3] = ["summarized", "highlights", "omitted"];

/// The key of the remote-listener preference (ADR 0064 item 4: a setting opens nothing by itself).
const REMOTE_KEY: &str = "remote.enabled";

/// The typed setting behind Settings → Remote access (card #546): what the person last chose. Off unless it is exactly `"1"`. It is only a
/// preference: no process opens a listener because of it (the daemon needs `--listen`, the app needs the local prompt), so after a restart the
/// listener is off and the screen says it was on before.
pub fn remote_enabled() -> bool {
    crate::store::setting(REMOTE_KEY).as_deref() == Some("1")
}

pub fn set_remote_enabled(on: bool) {
    tracing::info!(on, "remote access preference saved");
    crate::store::set_setting("remote access", REMOTE_KEY, if on { "1" } else { "0" });
}

/// The project path of a settings write command: refused when empty.
pub fn check_project(project: &str) -> Result<&std::path::Path, String> {
    if project.trim().is_empty() {
        return Err("project is empty".into());
    }
    Ok(std::path::Path::new(project))
}

/// The engines a council role can be pinned to (the codes stored in `council_<role>_agent`).
const COUNCIL_ENGINES: [&str; 2] = ["claude", "codex"];

/// `SetCouncilPick`'s validation: a known role, a known engine, and no model without an engine.
pub fn check_council_pick(role: &str, agent: Option<&str>, model: Option<&str>) -> Result<(), Refusal> {
    // The four who comment; the three of them that vote are among them.
    if moe_core::member::name_of(role).is_none() {
        return Err(Refusal::new(Reason::RoleUnknown, format!("no council role {role:?}")));
    }
    if let Some(a) = agent
        && !COUNCIL_ENGINES.contains(&a)
    {
        return Err(Refusal::new(Reason::EngineUnknown, format!("no engine {a:?} (claude or codex)")));
    }
    model_needs_agent(agent, model)
}

/// The settings commands of the Autopilot dialog (card #351), checked and written: whose they are (`None`: every project's) and what they are
/// now. The window and the daemon both end here (card #1125); each tells its own screen after it.
pub fn write_setting(cmd: &Command) -> Result<(Option<String>, SettingsValues), ProtoError> {
    let bad = |r: Refusal| ProtoError::because(ErrorCode::BadRequest, r.reason, r.text);
    let project_of = |p: &str| check_project(p).map(std::path::Path::to_path_buf).map_err(|e| bad(Refusal::new(Reason::ProjectNotFound, e)));
    Ok(match cmd {
        Command::SetAutopilot { project, on } => {
            orchestra::set_autopilot(&project_of(project)?, *on);
            (Some(project.clone()), SettingsValues::autopilot(*on))
        }
        Command::SetGate { on } => {
            orchestra::set_gate_enabled(*on);
            (None, SettingsValues::gate(*on))
        }
        Command::SetFsd { project, on } => {
            orchestra::council::set_fsd(&project_of(project)?, *on);
            (Some(project.clone()), SettingsValues::fsd(*on))
        }
        Command::SetCouncilPick { project, role, agent, model, grade } => {
            let path = project_of(project)?;
            check_council_pick(role, agent.as_deref(), model.as_deref()).map_err(bad)?;
            let grade = check_grade(grade.as_deref()).map_err(bad)?;
            orchestra::set_project_pick(&path, &format!("council_{role}_agent"), agent.as_deref());
            if let Some(grade) = grade {
                orchestra::set_project_pick(&path, &format!("council_{role}_grade"), grade);
            } else {
                orchestra::set_project_pick(&path, &format!("council_{role}_model"), model.as_deref());
                orchestra::set_project_pick(&path, &format!("council_{role}_grade"), None);
            }
            (Some(project.clone()), SettingsValues::council_pick(role, agent.as_deref(), model.as_deref()))
        }
        Command::SetMemberSkill { project, member, skill } => {
            let path = project_of(project)?;
            check_council_pick(member, None, None).map_err(bad)?;
            let skill = skill.trim();
            orchestra::set_project_pick(&path, &format!("council_{member}_skill"), (!skill.is_empty()).then_some(skill));
            (Some(project.clone()), SettingsValues::default())
        }
        Command::SetMemberAsk { project, on } => {
            crate::host::Host::set_member_ask(&project_of(project)?, *on);
            (Some(project.clone()), SettingsValues::default())
        }
        other => return Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a settings write command", other.kind()))),
    })
}

fn model_needs_agent(agent: Option<&str>, model: Option<&str>) -> Result<(), Refusal> {
    if agent.is_none() && model.is_some() { Err(Refusal::new(Reason::ModelNeedsEngine, "a model needs an agent")) } else { Ok(()) }
}

/// The `grade` of a pick: not given, given as none (empty), or a grade's name as it is written.
pub fn check_grade(grade: Option<&str>) -> Result<Option<Option<&'static str>>, Refusal> {
    let named = |g: &str| orchestra::picks::grade_named(g).ok_or_else(|| Refusal::new(Reason::RoleUnknown, format!("no grade {g:?} (lite, normal, hard or extreme)")));
    grade.map(|g| if g.is_empty() { Ok(None) } else { named(g).map(Some) }).transpose()
}

/// The roles of a project's team as the protocol names them, with the prefix of their settings.
pub const TEAM: [(&str, &str); 3] = [("orchestrator", "orch"), ("worker", "worker"), ("reviewer", "reviewer")];

/// `SetTeamPick`'s validation (card #1125): the prefix of the role's settings, for a known role and engine, and no model without an engine.
pub fn check_team_pick(role: &str, agent: Option<&str>, model: Option<&str>) -> Result<&'static str, Refusal> {
    let key = TEAM.iter().find(|(r, _)| *r == role).map(|(_, k)| *k).ok_or_else(|| Refusal::new(Reason::RoleUnknown, format!("no role {role:?} (orchestrator, worker or reviewer)")))?;
    if let Some(a) = agent.filter(|a| moe_acp::AgentKind::from_code(a).is_none()) {
        return Err(Refusal::new(Reason::EngineUnknown, format!("no engine {a:?} (claude, codex or agy)")));
    }
    model_needs_agent(agent, model).map(|()| key)
}

impl crate::host::Host {
    /// Whether the agent account of `s` has a sleep entry.
    pub fn is_asleep(&self, s: &crate::session::Session) -> bool {
        self.sleep_until_of(s).is_some()
    }

    /// Agents really working (a turn in flight or woken by a background task) plus gate/integrate runs.
    /// Sleeping agents (plan limit) and agents waiting on the user (permission or question) don't count.
    pub fn keep_awake_working(&self) -> usize {
        let agents = self
            .sessions
            .iter()
            .filter(|s| !s.archived && s.working() && !self.is_asleep(s) && !s.t.items.iter().any(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none())))
            .count();
        agents + crate::orchestra::gates_running()
    }

    /// Holds or drops the keep-awake guard for the mode and the agents working now (run on the leases tick).
    pub fn keep_awake_tick(&mut self) {
        use crate::keep_awake::want_awake;
        let working = self.keep_awake_working();
        let now = std::time::Instant::now();
        if working > 0 {
            self.keep_awake_quiet_since = None;
        } else if self.keep_awake_quiet_since.is_none() {
            self.keep_awake_quiet_since = Some(now);
        }
        self.keep_awake_count = working;
        let want = want_awake(self.keep_awake_mode, working, self.keep_awake_quiet_since, now);
        match (want, self.keep_awake.is_some()) {
            (true, false) => match crate::platform::KeepAwake::start() {
                Ok(guard) => {
                    tracing::info!(mode = self.keep_awake_mode.code(), working, "keep awake on");
                    self.keep_awake = Some(guard);
                    self.keep_awake_failed = false;
                }
                Err(e) => {
                    if !self.keep_awake_failed {
                        tracing::warn!(error = %e, "keep awake failed");
                    }
                    self.keep_awake_failed = true;
                }
            },
            (false, false) => self.keep_awake_failed = false,
            (false, true) => {
                tracing::info!(mode = self.keep_awake_mode.code(), working, "keep awake off");
                self.keep_awake = None;
            }
            _ => {}
        }
        self.lid_check(crate::platform::on_battery(), std::time::SystemTime::now());
    }

    /// The closed-lid-on-battery warning (card #459), after the guard was held or dropped: a change to battery
    /// while held warns, and so does a wake whose sleep was a "Clamshell Sleep" while the guard was held (asked
    /// of the system log off this thread; its answer is read on a later tick). The shell takes the warning with
    /// [`Self::take_lid_warning`].
    pub fn lid_check(&mut self, on_battery: Option<bool>, now: std::time::SystemTime) {
        let held = self.keep_awake.is_some();
        if let Some(answer) = self.lid_probe.as_ref().map(std::sync::mpsc::Receiver::try_recv) {
            match answer {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Ok(clamshell) => {
                    self.lid_probe = None;
                    self.lid_warning |= self.lid.woke(held, clamshell);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.lid_probe = None,
            }
        }
        self.lid_warning |= self.lid.observe(held, on_battery);
        if let Some(since) = self.lid.tick_clock(now, held)
            && self.lid_probe.is_none()
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let since = since.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
            let probe = move || {
                let _ = tx.send(crate::platform::clamshell_sleep_since(since));
            };
            if std::thread::Builder::new().name("moe-lid-probe".into()).spawn(probe).is_ok() {
                self.lid_probe = Some(rx);
            }
        }
    }

    /// The lid warning is due: true once per ask, then it is cleared.
    pub fn take_lid_warning(&mut self) -> bool {
        std::mem::take(&mut self.lid_warning)
    }

    /// Before Moe quits to restart: asks `bridge` for a short keep-awake that outlives this process, but
    /// only while the guard is held now. Without it the gap between the old Moe's assertions vanishing and
    /// the new one's being taken lets an idle Mac sleep (card #456). Returns whether the bridge was asked.
    pub fn keep_awake_bridge_with(&self, bridge: impl FnOnce() -> std::io::Result<()>) -> bool {
        if self.keep_awake.is_none() {
            return false;
        }
        match bridge() {
            Ok(()) => tracing::info!("keep awake bridged across the restart"),
            Err(e) => tracing::warn!(error = %e, "keep-awake bridge failed; the Mac may sleep during the restart"),
        }
        true
    }

    /// `keep_awake_bridge_with` with the real `caffeinate` bridge.
    pub fn keep_awake_bridge(&self) -> bool {
        self.keep_awake_bridge_with(crate::platform::KeepAwake::bridge)
    }

    /// The permission mode of the open session: takes effect now, so what already waits is answered by it.
    /// False when no session is open (the shell still remembers the mode for the next new one).
    pub fn set_perm_mode(&mut self, mode: &str) -> bool {
        self.current.is_some_and(|id| self.set_session_mode(id, mode))
    }

    /// The permission mode of session `sid`; what already waits is answered by it.
    pub fn set_session_mode(&mut self, sid: u64, mode: &str) -> bool {
        let Some(s) = self.session_mut(sid) else { return false };
        s.perm_mode = mode.to_string();
        s.choice_dirty = true;
        let pending: Vec<usize> = s.t.items.iter().enumerate().filter_map(|(i, it)| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none()).then_some(i)).collect();
        for i in pending {
            crate::perm::auto_answer(s, i);
        }
        true
    }

    /// Model/effort from the composer's picker for the open session (sent with its next prompt). `Some(save_agy)` when a
    /// session took it (Antigravity keeps its choice in the saved row), `None` when none is open: the shell keeps it for the next one.
    pub fn set_choice(&mut self, model: &Option<String>, effort: &Option<String>) -> Option<Option<u64>> {
        self.set_session_choice(self.current?, model, effort)
    }

    /// [`Self::set_choice`] for session `sid`.
    pub fn set_session_choice(&mut self, sid: u64, model: &Option<String>, effort: &Option<String>) -> Option<Option<u64>> {
        let s = self.session_mut(sid)?;
        // Efforts depend on the model: drop one the new model does not offer.
        let keep = effort.clone().filter(|e| model.as_ref().or(s.model.as_ref()).and_then(|m| s.models.iter().find(|x| &x.id == m)).is_none_or(|m| m.efforts.contains(e)));
        s.model.clone_from(model);
        s.effort = keep;
        s.choice_dirty = true;
        Some((s.agent == moe_acp::AgentKind::Agy).then_some(s.id))
    }

    /// The level of the open session follows the picker.
    pub fn set_level(&mut self, level: moe_core::Level) {
        if let Some(s) = self.current.and_then(|id| self.session_mut(id)) {
            s.level = level;
        }
    }

    /// Also switches an unstarted open session so picking an engine before turn 1 works live; its id when it switched.
    pub fn set_agent_unstarted(&mut self, agent: moe_acp::AgentKind, models: Vec<crate::session::ModelOpt>) -> Option<u64> {
        self.set_session_agent(self.current?, agent, models)
    }

    /// [`Self::set_agent_unstarted`] for session `sid`.
    pub fn set_session_agent(&mut self, sid: u64, agent: moe_acp::AgentKind, models: Vec<crate::session::ModelOpt>) -> Option<u64> {
        let s = self.session_mut(sid).filter(|s| s.unstarted())?;
        s.agent = agent;
        s.models = models.into();
        s.model = None;
        s.effort = None;
        Some(s.id)
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;

    /// Handoff test (card #449, ADR 0015): the plugin switches and what the user approved survive a save and reload.
    #[test]
    fn plugin_switches_and_approvals_round_trip() {
        let saved = Settings {
            plugins: BTreeMap::from([("tool".to_string(), true), ("core".to_string(), false)]),
            plugin_approved: BTreeMap::from([("tool".to_string(), vec!["read:/".to_string(), "exec:/bin/sh".to_string()])]),
            ..Settings::default()
        };
        let back = Settings::from_json(&saved.to_json());
        assert_eq!(back.plugins, saved.plugins);
        assert_eq!(back.plugin_approved, saved.plugin_approved, "order and content of the approved permissions");
        // A wrong-typed approval reads as an empty grant (never as the string), and the others are kept.
        let bad = Settings::from_json(r#"{"plugin_approved": {"tool": "read:/", "ok": ["read:/"]}}"#);
        assert_eq!(bad.plugin_approved["tool"], Vec::<String>::new());
        assert_eq!(bad.plugin_approved["ok"], ["read:/"]);
    }
}

#[cfg(test)]
mod collapsed_tests {
    use super::*;

    #[test]
    fn collapsed_projects_round_trip_and_default_to_open() {
        assert_eq!(Settings::from_json("{}").collapsed, Vec::<PathBuf>::new());
        assert_eq!(Settings::from_json(r#"{"collapsed": ["/a", 3, "/b"]}"#).collapsed, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
        let saved = Settings { collapsed: vec![PathBuf::from("/x")], ..Settings::default() }.to_json();
        assert_eq!(Settings::from_json(&saved).collapsed, vec![PathBuf::from("/x")]);
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;
    /// Every field set to something a real file could hold.
    fn full() -> Settings {
        Settings {
            lang: Some("pt-BR".into()),
            agent: Some("claude".into()),
            cwd: Some(PathBuf::from("/")),
            level: Some("highlights".into()),
            projects: vec![PathBuf::from("/")],
            plugins: BTreeMap::from([("a".to_string(), true), ("b".to_string(), false)]),
            plugin_approved: BTreeMap::from([("a".to_string(), vec!["exec".to_string(), "net".to_string()])]),
            thinking: Some(true),
            thinking_display: Some("summarized".into()),
            perm_mode: Some("plan".into()),
            inspector: Some(false),
            sidebar: Some(true),
            notifications: Some(false),
            names: BTreeMap::from([("/".to_string(), "Root".to_string())]),
            icons: BTreeMap::from([("/".to_string(), "rocket".to_string())]),
            feat_blast_radius: Some(true),
            design_thumb_h: Some(96.5),
            limit_mode: Some("migrate".into()),
            auto_archive: Some(true),
            io_warning: Some(false),
            progress_in_header: Some(false),
            auto_continue: Some(true),
            collapsed: vec![PathBuf::from("/x")],
            appearance: Some("dark".into()),
            push_url: Some("https://ntfy.sh/t".into()),
            keep_awake: Some(KeepAwakeMode::Always),
            sidebar_layout: SidebarLayout::default(),
            tasks_full: None,
            chat_style: None,
            group_column: None,
            paused_folded: None,
        }
    }

    /// What older versions wrote for `full()`: this text is frozen, a refactor must not change it.
    const FULL_JSON: &str = "{\"lang\":\"pt-BR\",\"agent\":\"claude\",\"cwd\":\"/\",\"level\":\"highlights\",\"projects\":[\"/\"],\"plugins\":{\"a\":true,\"b\":false},\"plugin_approved\":{\"a\":[\"exec\",\"net\"]},\"thinking\":true,\"thinking_display\":\"summarized\",\"perm_mode\":\"plan\",\"inspector\":false,\"sidebar\":true,\"notifications\":false,\"names\":{\"/\":\"Root\"},\"icons\":{\"/\":\"rocket\"},\"feat_blast_radius\":true,\"design_thumb_h\":96.5,\"limit_mode\":\"migrate\",\"appearance\":\"dark\",\"auto_archive\":true,\"io_warning\":false,\"auto_continue\":true,\"push_url\":\"https://ntfy.sh/t\",\"collapsed\":[\"/x\"],\"keep_awake\":\"always\",\"progress_in_header\":false}";

    #[test]
    fn save_writes_the_same_bytes_as_before() {
        assert_eq!(full().to_json(), FULL_JSON);
        assert_eq!(Settings::default().to_json(), DEFAULT_JSON);
    }

    const DEFAULT_JSON: &str = "{\"lang\":null,\"agent\":null,\"cwd\":null,\"level\":null,\"projects\":[],\"plugins\":{},\"plugin_approved\":{},\"thinking\":null,\"thinking_display\":null,\"perm_mode\":null,\"inspector\":null,\"sidebar\":null,\"notifications\":null,\"names\":{},\"icons\":{},\"feat_blast_radius\":null,\"design_thumb_h\":null,\"limit_mode\":null,\"appearance\":null,\"auto_archive\":null,\"io_warning\":null,\"auto_continue\":null,\"push_url\":null,\"collapsed\":[],\"keep_awake\":null,\"progress_in_header\":null}";

    /// Card #1124: a client's project edit touches the Host's four keys and nothing else, even a key from a newer build.
    #[test]
    fn saving_the_projects_keeps_every_other_key() {
        let mut keys = ProjectKeys { projects: vec!["/work/demo".into()], names: BTreeMap::from([("/work/demo".into(), "Demo".into())]), icons: BTreeMap::new(), layout: Default::default() };
        let read = |t: &str| serde_json::from_str::<serde_json::Value>(t).unwrap();
        let v = read(&Settings::text_with_projects(Some(r#"{"lang":"en","from_the_future":7,"projects":["/old"],"sidebar_layout":{"pinned":["/old"]}}"#), &keys));
        assert_eq!(v, serde_json::json!({"lang": "en", "from_the_future": 7, "projects": ["/work/demo"], "names": {"/work/demo": "Demo"}, "icons": {}}));
        keys.layout.create_group("Team");
        assert_eq!(read(&Settings::text_with_projects(None, &keys))["sidebar_layout"]["groups"][0]["name"], "Team");
    }

    #[test]
    fn an_old_file_loads_to_the_same_struct() {
        assert_eq!(Settings::from_json(FULL_JSON), full());
        // Old files lacking newer fields, wrong-typed values and the legacy bool keep_awake.
        let old = r#"{"lang":"en","projects":["/","/definitely/not/here"],"thinking":"yes","keep_awake":true,"plugins":{"p":true,"q":3}}"#;
        let s = Settings::from_json(old);
        assert_eq!(s.lang.as_deref(), Some("en"));
        assert_eq!(s.projects, vec![PathBuf::from("/")]);
        assert_eq!(s.thinking, None);
        assert_eq!(s.keep_awake, Some(KeepAwakeMode::Always));
        assert_eq!(s.plugins, BTreeMap::from([("p".to_string(), true)]));
        assert_eq!(s.agent, None);
        assert_eq!(s.collapsed, Vec::<PathBuf>::new());
        // Garbage or empty: defaults (keep_awake gets its default mode, as before).
        let d = Settings::from_json("not json");
        assert_eq!(d, Settings { keep_awake: Some(KeepAwakeMode::default()), ..Settings::default() });
        assert_eq!(Settings::from_json("{}"), d);
    }
}

/// Card #855: the full tasks line's key is additive. Absent or of a wrong type it is off (the compact item), off is not written (the
/// frozen bytes above hold), and on round-trips.
#[cfg(test)]
mod tasks_full_tests {
    use super::*;

    #[test]
    fn the_tasks_full_key_is_additive_and_off_by_default() {
        assert_eq!(Settings::default().tasks_full, None);
        assert!(!Settings::default().to_json().contains("tasks_full"));
        assert_eq!(Settings::from_json("{}").tasks_full, None);
        assert_eq!(Settings::from_json(r#"{"tasks_full": "yes"}"#).tasks_full, None, "a wrong type is off, not an error");
        let on = Settings { tasks_full: Some(true), ..Settings::default() };
        assert!(on.to_json().contains("\"tasks_full\":true"));
        assert_eq!(Settings::from_json(&on.to_json()).tasks_full, Some(true));
        assert_eq!(Settings::from_json(r#"{"tasks_full": false}"#).tasks_full, Some(false));
    }
}

#[cfg(test)]
mod chat_style_tests {
    use super::*;

    /// Card #756: the key is additive. A file without it loads and saves as before; a value of the wrong type is absent, not an error;
    /// a text is kept as written (the UI decides what it names).
    #[test]
    fn the_chat_style_key_is_additive_and_lenient() {
        assert!(!Settings::default().to_json().contains("chat_style"), "the default writes nothing");
        assert_eq!(Settings::from_json("{}").chat_style, None);
        for wrong in [r#"{"chat_style": 3}"#, r#"{"chat_style": true}"#, r#"{"chat_style": ["antigravity"]}"#, r#"{"chat_style": null}"#] {
            let s = Settings::from_json(wrong);
            assert_eq!(s.chat_style, None, "{wrong}");
            assert_eq!(s.lang, None, "and the rest of the file still loads: {wrong}");
        }
        let saved = Settings { chat_style: Some("antigravity".into()), lang: Some("en".into()), ..Settings::default() }.to_json();
        let back = Settings::from_json(&saved);
        assert_eq!((back.chat_style.as_deref(), back.lang.as_deref()), (Some("antigravity"), Some("en")));
        assert_eq!(Settings::from_json(r#"{"chat_style": "moe-classic"}"#).chat_style.as_deref(), Some("moe-classic"), "an unknown name is kept; the reader falls back");
    }

    /// Card #755: a file that names what is gone (the look of before) loads: the key nobody reads is passed over and the rest
    /// of the file is kept. The style it names falls back to the default in `moe_ui::chat_look::Style::from_setting`.
    #[test]
    fn a_file_that_names_the_removed_look_loads() {
        let old = r#"{"lang": "en", "chat_look": false, "chat_style": "character"}"#;
        let s = Settings::from_json(old);
        assert_eq!((s.lang.as_deref(), s.chat_style.as_deref()), (Some("en"), Some("character")));
    }
}

#[cfg(test)]
mod data_dir_guard {
    #[test]
    fn tests_never_get_the_real_data_dir() {
        let dir = super::data_dir();
        assert!(!dir.starts_with(moe_db::data_dir()), "{}", dir.display());
    }
}

#[cfg(test)]
mod settings_command_tests {
    use super::*;

    #[test]
    fn council_picks_are_validated() {
        assert!(check_project("  ").is_err());
        assert!(check_project("/p").is_ok());
        assert_eq!(check_council_pick("nope", None, None).unwrap_err().text, "no council role \"nope\"");
        let role = moe_core::council::ROLES[0];
        assert!(check_council_pick(role, Some("claude"), Some("m")).is_ok());
        assert_eq!(check_council_pick(role, Some("agy"), None).unwrap_err().text, "no engine \"agy\" (claude or codex)");
        assert_eq!(check_council_pick(role, None, Some("m")).unwrap_err().text, "a model needs an agent");
    }

    #[test]
    fn a_choice_without_an_open_session_is_left_to_the_shell() {
        let mut h = crate::host::Host::new();
        assert_eq!(h.set_choice(&Some("m".into()), &None), None);
        assert!(!h.set_perm_mode("acceptEdits"));
        assert_eq!(h.set_agent_unstarted(moe_acp::AgentKind::Claude, vec![]), None);
    }
}

#[cfg(test)]
mod keep_awake_bridge_tests {
    use crate::host::Host;

    /// Card #456: the restart path asks for the bridge only while the guard is held.
    #[test]
    fn bridge_is_asked_only_when_the_guard_is_held() {
        let mut h = Host::new();
        let mut asked = 0;
        assert!(!h.keep_awake_bridge_with(|| { asked += 1; Ok(()) }));
        assert_eq!(asked, 0, "no guard held: no bridge");

        h.keep_awake = Some(crate::platform::KeepAwake::start().unwrap());
        assert!(h.keep_awake_bridge_with(|| { asked += 1; Ok(()) }));
        assert_eq!(asked, 1, "guard held: one bridge");

        // A failing bridge is logged, not fatal, and still counts as asked.
        assert!(h.keep_awake_bridge_with(|| Err(std::io::Error::other("boom"))));
    }

    /// Card #459: the tick turns the pure rule into one pending warning, taken once.
    #[test]
    fn lid_warning_is_pending_until_taken() {
        let mut h = Host::new();
        let at = |s: u64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s);
        h.keep_awake_mode = crate::keep_awake::KeepAwakeMode::Always;
        h.keep_awake_tick(); // holds the guard (under test it holds nothing real)
        h.lid_check(Some(false), at(100));
        assert!(!h.take_lid_warning(), "on AC");
        h.lid_check(Some(true), at(160));
        assert!(h.take_lid_warning(), "unplugged while held");
        assert!(!h.take_lid_warning(), "taken once");
        h.lid_check(Some(false), at(220));
        h.lid_check(Some(true), at(280));
        assert!(!h.take_lid_warning(), "same stretch");
        h.keep_awake_mode = crate::keep_awake::KeepAwakeMode::Off;
        h.keep_awake_tick();
        h.lid_check(Some(true), at(340));
        assert!(!h.take_lid_warning(), "guard released: nothing to warn about");
    }

    /// Card #456: under test the guard starts no process, and the tick still holds it (same type as the real one).
    #[test]
    fn tests_start_no_caffeinate() {
        let guard = crate::platform::KeepAwake::start().unwrap();
        #[cfg(unix)]
        assert!(!guard.held());
        drop(guard);
        let mut h = Host::new();
        h.keep_awake_mode = crate::keep_awake::KeepAwakeMode::Always;
        h.keep_awake_tick();
        assert!(h.keep_awake.is_some(), "the guard is held");
        #[cfg(unix)]
        assert!(!h.keep_awake.as_ref().unwrap().held(), "but holds nothing");
        assert!(crate::platform::KeepAwake::bridge().is_ok());
    }
}

#[cfg(test)]
mod remote_tests {
    use super::*;

    /// Card #546: the typed preference is off by default, written through to the store (what a restart reads back), and only exactly "1" is on.
    #[test]
    fn the_remote_preference_is_off_by_default_and_is_in_the_store_after_a_write() {
        assert!(!remote_enabled(), "off until someone turns it on");
        set_remote_enabled(true);
        crate::store::flush();
        assert!(remote_enabled());
        assert_eq!(crate::store::read("remote preference", |db| db.setting(REMOTE_KEY)).flatten().as_deref(), Some("1"), "in the database, which is what a restart loads");
        set_remote_enabled(false);
        crate::store::flush();
        assert!(!remote_enabled());
        assert_eq!(crate::store::read("remote preference", |db| db.setting(REMOTE_KEY)).flatten().as_deref(), Some("0"));
        crate::store::set_setting("test", REMOTE_KEY, "true");
        assert!(!remote_enabled(), "anything but exactly 1 is off");
        set_remote_enabled(false);
    }
}

/// Card #735: the sidebar's project layout is one more key, additive with a default: an untouched layout is not written (so the frozen
/// bytes above hold), a file without it reads as the flat list, and what the user organised comes back as it was saved.
#[cfg(test)]
mod group_column_tests {
    use super::*;

    /// Card #771: the key is additive. Absent or of a wrong type it is off, off it is not written, and on it round-trips.
    #[test]
    fn the_group_column_key_is_additive_and_off_by_default() {
        assert_eq!(Settings::default().group_column, None);
        assert!(!Settings::default().to_json().contains("group_column"));
        assert_eq!(Settings::from_json("{}").group_column, None);
        assert_eq!(Settings::from_json(r#"{"group_column": "yes"}"#).group_column, None, "a wrong type is off, not an error");
        let on = Settings { group_column: Some(true), ..Settings::default() };
        assert!(on.to_json().contains("\"group_column\":true"));
        assert_eq!(Settings::from_json(&on.to_json()).group_column, Some(true));
        assert_eq!(Settings::from_json(r#"{"group_column": false}"#).group_column, Some(false));
    }
}

#[cfg(test)]
mod sidebar_layout_tests {
    use super::*;
    use moe_core::sidebar_layout::{LayoutOp, Slot};

    #[test]
    fn an_untouched_layout_is_left_out_and_an_old_file_reads_flat() {
        assert!(!Settings::default().to_json().contains("sidebar_layout"));
        assert!(Settings::from_json("{}").sidebar_layout.is_default());
        assert!(Settings::from_json(r#"{"sidebar_layout": "garbage"}"#).sidebar_layout.is_default(), "a wrong type is the default, not an error");
    }

    #[test]
    fn groups_order_and_folds_survive_a_save_and_a_load() {
        let mut l = SidebarLayout::default();
        for op in [
            LayoutOp::CreateGroup("Empresa".into()),
            LayoutOp::CreateGroup("Pessoal".into()),
            LayoutOp::MoveProject { project: "/work/proj-b".into(), to: Slot::Group(0), before: None },
            LayoutOp::MoveProject { project: "/work/proj-a".into(), to: Slot::Group(0), before: Some("/work/proj-b".into()) },
            LayoutOp::MoveGroup(1, -1),
            LayoutOp::ToggleFold(Slot::Group(1)),
            LayoutOp::SetOpened("/work/proj-c".into(), true),
        ] {
            assert!(op.apply(&mut l), "{op:?}");
        }
        let json = Settings { sidebar_layout: l.clone(), ..Settings::default() }.to_json();
        let back = Settings::from_json(&json).sidebar_layout;
        assert_eq!(back, l);
        let all: Vec<String> = ["/work/proj-a", "/work/proj-b", "/work/proj-c"].map(String::from).to_vec();
        let s = back.sections(&all);
        assert_eq!((s[0].name.as_deref(), s[0].folded, s[0].projects.clone()), (Some("Pessoal"), false, vec![]));
        assert_eq!((s[1].name.as_deref(), s[1].folded, s[1].projects.clone()), (Some("Empresa"), true, vec!["/work/proj-a".to_string(), "/work/proj-b".to_string()]));
        assert!(back.is_opened("/work/proj-c"));
    }
}
