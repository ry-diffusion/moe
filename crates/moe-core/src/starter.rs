//! Starting from an idea (card #624, ADR 0086), the part the screen reads: what the plan is, what was made, and the steps left for the
//! user. Pure data, so `moe-ui` draws it and the Host fills it. The decisions (`plan`, `create_project`, the checks) stay in `moe_host::starter`.

use std::path::PathBuf;

use moe_i18n::I18n;

/// What the idea is about; it picks the tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Roblox,
    Site,
    App,
    Other,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Roblox => "roblox",
            Kind::Site => "site",
            Kind::App => "app",
            Kind::Other => "other",
        }
    }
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

/// What was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    pub folder: PathBuf,
    pub plan: Plan,
    /// The titles of the cards that were opened.
    pub cards: Vec<String>,
}

// ---------------------------------------------------------------------------------------------------------------------
// Steps that depend on the user, outside Moe: what to do and the button. The check Moe makes alone is `moe_host::starter::check`.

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
}

