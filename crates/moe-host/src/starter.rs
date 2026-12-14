//! Starting from an idea (card #624, ADR 0086): "I want to make a Roblox game about X" becomes a project folder with a
//! repo, the right tools, a plan in plain words and the first cards. Everything here is the Host's: the shell only asks
//! for the plan, shows it, and creates the folder after the user says yes.
//!
//! The Roblox layout is Rojo's own `place` template (rojo-rbx/rojo `assets/project-templates/place`, rojo 7.7): a
//! `default.project.json` that maps `src/shared`, `src/server` and `src/client` to `ReplicatedStorage`, `ServerScriptService`
//! and `StarterPlayerScripts`, with Luau files (`.luau`; `init.server.luau` is a `Script`, `init.client.luau` a `LocalScript`).
//! `rojo serve` listens on port 34872 by default (rojo.space/docs/v7/project-format, `servePort`).

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use moe_i18n::{I18n, Lang};

/// The default port of `rojo serve`.
pub const ROJO_PORT: u16 = 34872;
/// The Rojo version the project pins (rokit.toml). The Studio plugin must be the same major.
const ROJO_VERSION: &str = "7.7.1";
const SETTING_PARENT: &str = "create_parent";

/// What the idea is about; it picks the tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Roblox,
    Site,
    App,
    Other,
}

/// Reads the kind off the idea ("um jogo no Roblox…", "a site for…", "um app para…").
pub fn detect(idea: &str) -> Kind {
    let t = idea.to_lowercase();
    let has = |words: &[&str]| t.split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w));
    if t.contains("roblox") || has(&["rojo", "luau"]) {
        Kind::Roblox
    } else if has(&["site", "website", "landing", "página", "pagina", "blog", "loja"]) {
        Kind::Site
    } else if has(&["app", "aplicativo", "aplicação", "aplicacao", "application"]) {
        Kind::App
    } else {
        Kind::Other
    }
}

/// A folder-safe name from the idea: the words after "sobre/about/onde/para/for/where" when there are some, else the
/// first words; ASCII, lowercase, dashes, at most 32 characters.
pub fn project_name(idea: &str) -> String {
    let lower = idea.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let tail = words.iter().position(|w| matches!(*w, "sobre" | "about" | "onde" | "where" | "para" | "for" | "de" | "of")).map(|i| &words[i + 1..]).filter(|t| !t.is_empty()).unwrap_or(&words[..]);
    let mut out = String::new();
    for w in tail.iter().take(4) {
        let w: String = w.chars().filter_map(fold).collect();
        if w.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push('-');
        }
        out.push_str(&w);
    }
    let out: String = out.chars().take(32).collect();
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "novo-projeto".into() } else { out }
}

/// ASCII fold of one letter: accents drop, anything else but letters and digits is dropped.
fn fold(c: char) -> Option<char> {
    let c = match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        c => c,
    };
    c.is_ascii_alphanumeric().then_some(c)
}

/// `name`, or `name-2`, `name-3`… the first that does not exist in `parent`: Moe never writes into a folder that is there.
pub fn free_name(parent: &Path, name: &str) -> String {
    if !parent.join(name).exists() {
        return name.to_string();
    }
    (2..1000).map(|n| format!("{name}-{n}")).find(|c| !parent.join(c).exists()).unwrap_or_else(|| name.to_string())
}

/// Where new projects go unless the user changes it: `~/Moe`, or the folder saved in the settings.
pub fn default_parent() -> PathBuf {
    crate::store::setting(SETTING_PARENT).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| moe_db::home_dir().join("Moe"))
}

/// Remembers the folder the user picked for new projects.
pub fn set_default_parent(p: &Path) {
    crate::store::set_setting("create parent", SETTING_PARENT, &p.display().to_string());
}

/// One card the plan opens: Fluent keys of its title and spec (the spec gets `idea`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardSeed {
    pub title: &'static str,
    pub spec: &'static str,
}

/// What the plan shows, in order. The texts are Fluent keys; each gets `name`, `folder` and `idea`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub kind: Kind,
    pub idea: String,
    pub name: String,
    pub parent: PathBuf,
    pub steps: Vec<&'static str>,
    pub cards: Vec<CardSeed>,
}

impl Plan {
    pub fn folder(&self) -> PathBuf {
        self.parent.join(&self.name)
    }

    /// The Fluent arguments every plan text may use.
    pub fn args(&self) -> [(&'static str, String); 3] {
        [("idea", self.idea.clone()), ("name", self.name.clone()), ("folder", self.folder().display().to_string())]
    }

    pub fn text(&self, i: &I18n, key: &str) -> String {
        let a = self.args();
        i.ta(key, &[("idea", a[0].1.as_str().into()), ("name", a[1].1.as_str().into()), ("folder", a[2].1.as_str().into())])
    }
}

/// The plan for an idea, saved under `parent` with a name that is free there. Nothing is written.
pub fn plan(idea: &str, parent: &Path) -> Plan {
    let idea = idea.trim().to_string();
    let kind = detect(&idea);
    let name = free_name(parent, &project_name(&idea));
    let (steps, cards): (Vec<&'static str>, Vec<CardSeed>) = match kind {
        Kind::Roblox => (
            vec!["plan-folder", "plan-roblox-tools", "plan-roblox-code", "plan-cards", "plan-roblox-you"],
            vec![
                CardSeed { title: "card-roblox-sync-title", spec: "card-roblox-sync-spec" },
                CardSeed { title: "card-roblox-play-title", spec: "card-roblox-play-spec" },
                CardSeed { title: "card-roblox-polish-title", spec: "card-roblox-polish-spec" },
            ],
        ),
        Kind::Site | Kind::App | Kind::Other => (
            vec!["plan-folder", "plan-generic-tools", "plan-cards", "plan-start"],
            vec![CardSeed { title: "card-generic-shape-title", spec: "card-generic-shape-spec" }, CardSeed { title: "card-generic-first-title", spec: "card-generic-first-spec" }],
        ),
    };
    Plan { kind, idea, name, parent: parent.to_path_buf(), steps, cards }
}

#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    #[error("the idea is empty")]
    Empty,
    #[error("{0} already exists")]
    Exists(PathBuf),
    #[error("could not write the project: {0}")]
    Io(String),
    #[error("git: {0}")]
    Git(String),
}

/// What was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    pub folder: PathBuf,
    pub plan: Plan,
    /// The titles of the cards that were opened.
    pub cards: Vec<String>,
}

/// The files of a project of this kind, as `(relative path, contents)`, in the language `i`.
pub fn files(plan: &Plan, i: &I18n) -> Vec<(String, String)> {
    let name = &plan.name;
    let readme = |key: &str| plan.text(i, key);
    match plan.kind {
        Kind::Roblox => vec![
            ("default.project.json".into(), roblox_project(name)),
            ("rokit.toml".into(), format!("[tools]\nrojo = \"rojo-rbx/rojo@{ROJO_VERSION}\"\n")),
            (".gitignore".into(), format!("# Project place file\n/{name}.rbxlx\n/{name}.rbxl\n\n# Roblox Studio lock files\n/*.rbxlx.lock\n/*.rbxl.lock\n\nsourcemap.json\n.DS_Store\n")),
            ("README.md".into(), readme("readme-roblox")),
            ("src/shared/Hello.luau".into(), "return function()\n\tprint(\"Hello, world!\")\nend\n".into()),
            ("src/server/init.server.luau".into(), format!("-- {}\nprint(\"Hello world, from server!\")\n", plan.idea.replace('\n', " "))),
            ("src/client/init.client.luau".into(), "print(\"Hello world, from client!\")\n".into()),
        ],
        Kind::Site => vec![
            (".gitignore".into(), ".DS_Store\nnode_modules/\n".into()),
            ("README.md".into(), readme("readme-generic")),
            ("index.html".into(), format!("<!doctype html>\n<html lang=\"{}\">\n<head><meta charset=\"utf-8\"><title>{}</title></head>\n<body>\n<h1>{}</h1>\n</body>\n</html>\n", i.lang.code(), html_escape(name), html_escape(&plan.idea))),
        ],
        Kind::App | Kind::Other => vec![(".gitignore".into(), ".DS_Store\n".into()), ("README.md".into(), readme("readme-generic"))],
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Rojo's `place` template with the project name (`name` is already folder-safe ASCII).
fn roblox_project(name: &str) -> String {
    let j = serde_json::json!({
        "name": name,
        "tree": {
            "$className": "DataModel",
            "ReplicatedStorage": { "Shared": { "$path": "src/shared" } },
            "ServerScriptService": { "Server": { "$path": "src/server" } },
            "StarterPlayer": { "StarterPlayerScripts": { "Client": { "$path": "src/client" } } },
            "Workspace": {
                "$properties": { "FilteringEnabled": true },
                "Baseplate": {
                    "$className": "Part",
                    "$properties": { "Anchored": true, "Color": [0.38823, 0.37254, 0.38823], "Locked": true, "Position": [0, -10, 0], "Size": [512, 20, 512] }
                }
            },
            "Lighting": { "$properties": { "Ambient": [0, 0, 0], "Brightness": 2, "GlobalShadows": true, "Outlines": false, "Technology": "Voxel" } },
            "SoundService": { "$properties": { "RespectFilteringEnabled": true } }
        }
    });
    serde_json::to_string_pretty(&j).unwrap_or_default() + "\n"
}

/// Writes the folder and makes it a git repo with one commit. Refuses a folder that exists, and removes what it made when it fails.
pub fn write_project(plan: &Plan, lang: Lang) -> Result<PathBuf, CreateError> {
    if plan.idea.trim().is_empty() {
        return Err(CreateError::Empty);
    }
    let folder = plan.folder();
    if folder.exists() {
        return Err(CreateError::Exists(folder));
    }
    let i = I18n::new(lang);
    let made = (|| {
        std::fs::create_dir_all(&folder).map_err(|e| CreateError::Io(e.to_string()))?;
        for (rel, body) in files(plan, &i) {
            let f = folder.join(&rel);
            if let Some(d) = f.parent() {
                std::fs::create_dir_all(d).map_err(|e| CreateError::Io(e.to_string()))?;
            }
            std::fs::write(&f, body).map_err(|e| CreateError::Io(format!("{rel}: {e}")))?;
        }
        init_repo(&folder)
    })();
    if let Err(e) = made {
        tracing::warn!(folder = %folder.display(), error = %e, "project not created: removing what was written");
        let _ = std::fs::remove_dir_all(&folder);
        return Err(e);
    }
    tracing::info!(folder = %folder.display(), kind = ?plan.kind, "project folder created");
    Ok(folder)
}

fn git(dir: &Path, args: &[&str]) -> Result<(), CreateError> {
    let out = std::process::Command::new("git").current_dir(dir).args(args).output().map_err(|e| CreateError::Git(e.to_string()))?;
    if out.status.success() { Ok(()) } else { Err(CreateError::Git(String::from_utf8_lossy(&out.stderr).trim().to_string())) }
}

fn init_repo(dir: &Path) -> Result<(), CreateError> {
    git(dir, &["init", "-q", "-b", "main"])?;
    git(dir, &["add", "."])?;
    // The user's own identity when git has one; a plain one for a machine that never set it up.
    let commit = |id: &[&str]| git(dir, &[id, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "Start the project with Moe"]].concat());
    commit(&[]).or_else(|_| commit(&["-c", "user.name=Moe", "-c", "user.email=moe@localhost"]))
}

impl crate::host::Host {
    /// The user said yes to `plan`: writes the folder and the repo, makes it a project on `main`, and opens the first cards. The
    /// orchestrator is started by the shell with [`brief`]. A folder that exists is refused (nothing is touched).
    pub fn create_project(&mut self, plan: &Plan, lang: Lang) -> Result<Created, CreateError> {
        let folder = write_project(plan, lang)?;
        self.add_project(folder.clone());
        crate::orchestra::set_base_branch(&folder, "main");
        set_default_parent(&plan.parent);
        let i = I18n::new(lang);
        let key = crate::orchestra::project_key(&folder);
        let mut cards = vec![];
        for c in &plan.cards {
            let (title, spec) = (plan.text(&i, c.title), plan.text(&i, c.spec));
            let card = moe_db::NewCard { project: key.clone(), title: title.clone(), spec, ..Default::default() };
            if let Some(id) = crate::store::with("starter card", |db| db.add_card(&card)) {
                tracing::info!(id, %title, "starter card opened");
                cards.push(title);
            } else {
                tracing::warn!(%title, "starter card not saved");
            }
        }
        Ok(Created { folder, plan: plan.clone(), cards })
    }
}

/// The first message the orchestrator gets: the idea, what Moe already did, the cards that are open, and what to do next.
pub fn brief(plan: &Plan, i: &I18n, titles: &[String]) -> String {
    let list = titles.iter().map(|t| format!("- {t}")).collect::<Vec<_>>().join("\n");
    let key = if plan.kind == Kind::Roblox { "brief-roblox" } else { "brief-generic" };
    let a = plan.args();
    i.ta(key, &[("idea", a[0].1.as_str().into()), ("name", a[1].1.as_str().into()), ("folder", a[2].1.as_str().into()), ("cards", list.as_str().into())])
}

// ---------------------------------------------------------------------------------------------------------------------
// Steps that depend on the user, outside Moe (item 3 of the card): what to do, the button, and the check Moe makes alone.

/// A thing the user has to do outside Moe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SetupId {
    Studio,
    Rojo,
    Plugin,
    Serve,
    Connect,
}

/// What the step's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupAction {
    /// Opens the page in the browser.
    Open(&'static str),
    /// Moe types the command in a terminal tab of its own, in the project folder (visible, and the user can stop it).
    Run(&'static str),
}

/// Where the step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupState {
    Done,
    /// Moe checked and it is not there yet.
    Todo,
    /// Moe cannot see it from here: the user says when it is done.
    AskUser,
}

impl SetupId {
    /// The steps a kind of project needs, in order. Only Roblox projects have any.
    pub fn for_kind(kind: Kind) -> &'static [SetupId] {
        match kind {
            Kind::Roblox => &[SetupId::Studio, SetupId::Rojo, SetupId::Plugin, SetupId::Serve, SetupId::Connect],
            _ => &[],
        }
    }

    /// Fluent key prefix: `<prefix>-title`, `-body`, `-button`.
    pub fn key(self) -> &'static str {
        match self {
            SetupId::Studio => "setup-studio",
            SetupId::Rojo => "setup-rojo",
            SetupId::Plugin => "setup-plugin",
            SetupId::Serve => "setup-serve",
            SetupId::Connect => "setup-connect",
        }
    }

    pub fn action(self) -> Option<SetupAction> {
        Some(match self {
            SetupId::Studio => SetupAction::Open("https://create.roblox.com/docs/studio/setup"),
            SetupId::Rojo => SetupAction::Open("https://rojo.space/docs/v7/getting-started/installation/"),
            SetupId::Plugin => SetupAction::Open("https://create.roblox.com/marketplace/asset/13916111004/Rojo"),
            SetupId::Serve => SetupAction::Run("rojo serve"),
            SetupId::Connect => return None,
        })
    }

    /// The command for a small "copy" link in the details, for the user who prefers their own terminal (`{folder}` is the project folder).
    pub fn copy_command(self) -> Option<&'static str> {
        (self == SetupId::Serve).then_some("cd \"{folder}\" && rojo serve")
    }

    /// Moe's own look at this step. Steps that live inside Studio (the plugin from the Creator Store, the Connect click) are `AskUser`.
    pub fn check(self) -> SetupState {
        let done = |b: bool| if b { SetupState::Done } else { SetupState::Todo };
        match self {
            SetupId::Studio => done(studio_installed()),
            SetupId::Rojo => done(rojo_installed()),
            SetupId::Plugin => if rojo_plugin_file().is_some() { SetupState::Done } else { SetupState::AskUser },
            SetupId::Serve => done(rojo_serving(ROJO_PORT)),
            SetupId::Connect => SetupState::AskUser,
        }
    }
}

fn studio_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        Path::new("/Applications/RobloxStudio.app").exists() || moe_db::home_dir().join("Applications/RobloxStudio.app").exists()
    }
    #[cfg(windows)]
    {
        let versions = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Roblox").join("Versions"));
        versions.and_then(|v| std::fs::read_dir(v).ok()).is_some_and(|d| d.flatten().any(|e| e.path().join("RobloxStudioBeta.exe").exists()))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}

/// `rojo` on the PATH or in the folders its installers use (an app launched from the dock has a short PATH).
fn rojo_installed() -> bool {
    let exe = if cfg!(windows) { "rojo.exe" } else { "rojo" };
    let home = moe_db::home_dir();
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map_or_default(|p| std::env::split_paths(&p).collect());
    dirs.extend([".rokit/bin", ".aftman/bin", ".foreman/bin", ".cargo/bin"].map(|d| home.join(d)));
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    dirs.iter().any(|d| d.join(exe).is_file())
}

/// The plugin file `rojo plugin install` leaves in Studio's Plugins folder. A plugin from the Creator Store is not a file there.
fn rojo_plugin_file() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let dir = Some(moe_db::home_dir().join("Documents/Roblox/Plugins"));
    #[cfg(windows)]
    let dir = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Roblox").join("Plugins"));
    #[cfg(not(any(target_os = "macos", windows)))]
    let dir: Option<PathBuf> = None;
    std::fs::read_dir(dir?).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("rojo")))
}

/// True when something answers Rojo's `/api/rojo` on this port with HTTP 200 (the body is `MessagePack` since 7.7, so only the status is read).
pub fn rojo_serving(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(800)));
    if s.write_all(b"GET /api/rojo HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").is_err() {
        return false;
    }
    let mut head = [0u8; 12];
    s.read_exact(&mut head).is_ok() && head.starts_with(b"HTTP/1.") && &head[8..12] == b" 200"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn detects_the_kind_of_idea() {
        assert_eq!(detect("um jogo no Roblox onde você constrói uma IA"), Kind::Roblox);
        assert_eq!(detect("a Roblox game about pets"), Kind::Roblox);
        assert_eq!(detect("um site para minha padaria"), Kind::Site);
        assert_eq!(detect("um app para anotar gastos"), Kind::App);
        assert_eq!(detect("organizar minhas fotos"), Kind::Other);
        assert_eq!(detect("a happy day"), Kind::Other, "'app' inside 'happy' is not an app");
    }

    #[test]
    fn names_are_folder_safe() {
        assert_eq!(project_name("um jogo no Roblox onde você constrói uma IA"), "voce-constroi-uma-ia");
        assert_eq!(project_name("a Roblox game about space pets!"), "space-pets");
        assert_eq!(project_name("???"), "novo-projeto");
        assert!(project_name(&"palavra ".repeat(20)).len() <= 32);
        assert!(!project_name("jogo sobre ../../etc").contains('.'));
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let d = moe_tmp::TempPath::new("starter-free", "");
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("a-2")).unwrap();
        assert_eq!(free_name(&d, "a"), "a-3");
        assert_eq!(free_name(&d, "b"), "b");
    }

    #[test]
    fn the_roblox_plan_has_tools_code_cards_and_a_step_for_the_user() {
        let p = plan("um jogo no Roblox onde você constrói uma IA", Path::new("/tmp/none"));
        assert_eq!(p.kind, Kind::Roblox);
        assert!(p.steps.contains(&"plan-roblox-tools") && p.steps.contains(&"plan-roblox-you"));
        assert_eq!(p.cards.len(), 3);
        assert_eq!(SetupId::for_kind(Kind::Roblox).len(), 5);
        assert_eq!(SetupId::for_kind(Kind::Site), []);
    }

    #[test]
    fn every_plan_text_exists_in_both_languages() {
        for lang in [Lang::En, Lang::PtBr] {
            let i = I18n::new(lang);
            for idea in ["um jogo no Roblox", "um site", "uma coisa"] {
                let p = plan(idea, Path::new("/tmp/none"));
                let keys = p.steps.iter().copied().chain(p.cards.iter().flat_map(|c| [c.title, c.spec]));
                for k in keys {
                    assert_ne!(p.text(&i, k), k, "{lang:?} lacks {k}");
                }
            }
            for s in SetupId::for_kind(Kind::Roblox) {
                for suffix in ["title", "body", "button", "done"] {
                    let k = format!("{}-{suffix}", s.key());
                    assert_ne!(i.t(&k), k, "{lang:?} lacks {k}");
                }
            }
            for k in ["readme-roblox", "readme-generic", "brief-roblox", "brief-generic"] {
                assert_ne!(i.t(k), k, "{lang:?} lacks {k}");
            }
        }
    }

    #[test]
    fn the_rojo_project_maps_existing_folders() {
        let d = moe_tmp::TempPath::new("starter-rojo", "");
        let p = plan("um jogo no Roblox sobre gatos", &d);
        let folder = write_project(&p, Lang::PtBr).unwrap();
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(folder.join("default.project.json")).unwrap()).unwrap();
        assert_eq!(j["name"], "gatos");
        assert_eq!(j["tree"]["$className"], "DataModel");
        for path in [&j["tree"]["ReplicatedStorage"]["Shared"]["$path"], &j["tree"]["ServerScriptService"]["Server"]["$path"], &j["tree"]["StarterPlayer"]["StarterPlayerScripts"]["Client"]["$path"]] {
            assert!(folder.join(path.as_str().unwrap()).is_dir(), "{path} exists");
        }
        assert!(folder.join("src/server/init.server.luau").is_file() && folder.join("src/client/init.client.luau").is_file());
        assert!(std::fs::read_to_string(folder.join("README.md")).unwrap().contains("Roblox Studio"));
        assert!(folder.join(".git").is_dir());
    }

    #[test]
    fn it_never_writes_into_a_folder_that_exists() {
        let d = moe_tmp::TempPath::new("starter-exists", "");
        let p = plan("um site para a padaria", &d);
        std::fs::create_dir_all(p.folder()).unwrap();
        std::fs::write(p.folder().join("keep"), "mine").unwrap();
        assert!(matches!(write_project(&p, Lang::En), Err(CreateError::Exists(_))));
        assert_eq!(std::fs::read_to_string(p.folder().join("keep")).unwrap(), "mine");
        assert!(matches!(write_project(&plan("  ", &d), Lang::En), Err(CreateError::Empty)));
    }

    #[test]
    fn serving_is_a_200_on_the_rojo_endpoint() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            for status in ["200 OK", "404 Not Found"] {
                let (mut c, _) = l.accept().unwrap();
                let mut buf = [0u8; 256];
                let n = c.read(&mut buf).unwrap();
                assert!(String::from_utf8_lossy(&buf[..n]).starts_with("GET /api/rojo "));
                c.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").as_bytes()).unwrap();
            }
        });
        assert!(rojo_serving(port));
        assert!(!rojo_serving(port), "a 404 is not Rojo");
        t.join().unwrap();
        assert!(!rojo_serving(port), "nobody listening");
    }
}
