//! The Settings panel (⌘,), card #698: `impl` over the shell's traits, so the same pages draw on the desktop and in the remote client.
//! The pages are drawn by the library's `Settings` (card #684); the navigation at their left is the panel's own flat list, one row per
//! page under four section titles ([`nav`], card #815). Each page is a
//! function of this module that reads the shell through [`ShellReads`] and writes through [`ShellActions`].
//!
//! What the pages show is plain data: a setting is named by a [`SettingKey`] and read as a flag, a text or a list of options. Native things
//! (the daemon listener and pairing, the Keychain, the push topic, the CLIs on `PATH`, the SQLite picks) stay in the shell behind the
//! traits; on a device that has none of them ([`ShellReads::settings_native`] false) their rows are drawn disabled with a warning.

use std::path::PathBuf;

use gpui::component::switch::Switch;
use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, SharedString};

pub mod bots;
pub mod engines;
pub mod advanced;
pub mod general;
pub mod github;
pub mod nav;
pub mod permissions;
pub mod plugins;
pub mod rules;
pub mod view;

pub use view::SettingsView;

use crate::theme::Pal;

/// The panel's page of Remote and of Connections (where "Connect to another Moe" is), in the order `view.rs` lists the pages.
pub const PAGE_REMOTE: usize = 6;
pub const PAGE_CONNECTIONS: usize = 7;
/// The machines that run tasks over SSH (card #917).
pub const PAGE_MACHINES: usize = 8;

/// One field of a bot of the user (the n-th of `custom`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BotField {
    Name,
    Avatar,
    /// "own" (the bot follows the conversation) or an engine code.
    Engine,
    /// "default" or a profile id.
    Account,
    Instructions,
    /// The board tools switch.
    Board,
}

/// A setting the panel shows, by name. The shell maps it to the field and the setter it always had.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SettingKey {
    Appearance,
    /// The chat's style (card #756): a [`crate::chat_look::Style`] code.
    ChatStyle,
    Language,
    KeepAwake,
    Notifications,
    ProgressInHeader,
    /// The composer's tasks item spelled out in one line instead of the compact one (card #855).
    TasksFull,
    /// The group column at the left of the sidebar (card #771).
    GroupColumn,
    ThinkingDisplay,
    Thinking,
    Orchestrator,
    BlastRadius,
    AutoArchive,
    IoWarning,
    AutoContinue,
    Figcraft,
    /// `run_task` (card #824): the tool and the refusal of direct runs; off cancels queued runs and removes their logs.
    RunTask,
    DefaultEngine,
    OrchAgent,
    OrchModel,
    WorkerAgent,
    WorkerModel,
    LimitMode,
    /// Batch a project's routine notices into a digest.
    Notices(PathBuf),
    /// The signature mode of a project (`None`: the global one).
    SignMode(Option<PathBuf>),
    SignCommit,
    SignPr,
    Bot(usize, BotField),
}

impl SettingKey {
    /// The language and the theme re-draw the whole window: their write needs the window it is made in.
    pub fn needs_window(&self) -> bool {
        matches!(self, Self::Appearance | Self::Language)
    }
}

/// A plugin as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCard {
    pub name: String,
    pub version: String,
    pub description: String,
    pub builtin: bool,
    pub enabled: bool,
    pub error: Option<String>,
    /// The raw permissions (`read:/a`, `open:/App`); the card groups them.
    pub permissions: Vec<String>,
    /// The icon its manifest declares (card #732).
    pub icon: Option<String>,
}

/// An account of an engine (a config directory of its own), as the Engines page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRow {
    pub id: String,
    pub label: String,
    /// Who is signed in; the page says "none" when it is `None` and "…" before the probe came back.
    pub account: Option<String>,
}

/// One engine's CLI: where it is, who is signed in, and its extra accounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliRow {
    pub code: String,
    pub name: String,
    pub path: Option<String>,
    pub account: Option<String>,
    /// The engine can keep more than one account.
    pub supports_profiles: bool,
    pub profiles: Vec<ProfileRow>,
}

/// What the probe of the CLIs found (it runs off the UI thread; `loaded` is false until it came back).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliProbe {
    pub loaded: bool,
    pub rows: Vec<CliRow>,
}

/// A built-in bot: read only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCard {
    pub title: String,
    pub about: String,
    pub cost: String,
}

/// A bot of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomBot {
    /// "🙂 @Name" as the group's title.
    pub title: String,
    /// The engine is chosen (the account row shows).
    pub has_engine: bool,
    /// `(profile id, label)` of the accounts of the chosen engine; the first is the default.
    pub accounts: Vec<(String, String)>,
    pub cost: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BotsModel {
    pub builtin: Vec<BotCard>,
    pub custom: Vec<CustomBot>,
    pub max: usize,
    /// `BotN`, the next new bot gets.
    pub next_name: String,
}

/// A file of the Rules page: its path and the line the picker shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleOption {
    pub path: PathBuf,
    pub label: String,
}

/// A row of Remote, Connections or Machines that only the desktop can serve: it needs the machine's own listener, the system prompt, the Keychain or the push
/// service. The shell draws it; a device without them says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRow {
    Push,
    Remote,
    /// The remote client (debug builds only).
    Connect,
    /// The list of machines that run tasks: a private file of this computer (card #917).
    Machines,
}

/// The shell's answer to writing a rules file.
#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    Done,
    /// The file on disk is no longer what was opened; nothing was written.
    Conflict,
}

/// The size of a group's title: small and muted, under the page's own title (card #740).
pub const GROUP_TITLE: f32 = 12.;

/// A group of a page in the reference layout (card #740): as wide as the page (card #916), with a small muted title. The rows keep the library's
/// layout: the label and a short grey description on the left, the control at the right end of the page.
///
/// It is the library's group plus a copy of its items: the panel draws its own navigation (card #815), which has to know which pages a
/// search leaves, and the library keeps a group's items to itself.
#[derive(Clone)]
pub struct Group {
    inner: gpui::component::setting::SettingGroup,
    items: Vec<gpui::component::setting::SettingItem>,
}

pub fn group() -> Group {
    use gpui::Styled as _;
    Group { inner: gpui::component::setting::SettingGroup::new().w_full().text_size(px(GROUP_TITLE)), items: Vec::new() }
}

impl Group {
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.inner = self.inner.title(title);
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.inner = self.inner.description(description);
        self
    }

    pub fn item(mut self, item: gpui::component::setting::SettingItem) -> Self {
        self.inner = self.inner.item(item.clone());
        self.items.push(item);
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = gpui::component::setting::SettingItem>) -> Self {
        for item in items {
            self = self.item(item);
        }
        self
    }
}

/// Whether a search shows an item: the library's own rule (`SettingItem::is_match` of gpui-component 0.13, private there). A row matches
/// by its title, its description or its keywords; a drawn element has no words, so it shows with no search or by its keywords.
/// `q` is the query in lower case.
fn item_matches(item: &gpui::component::setting::SettingItem, q: &str) -> bool {
    use gpui::component::setting::SettingItem;
    use gpui::component::text::Text;
    let has = |s: &str| s.to_lowercase().contains(q);
    match item {
        SettingItem::Item { title, description, keywords, .. } => {
            has(title) || matches!(description, Some(Text::String(d)) if has(d)) || keywords.iter().any(|k| has(k))
        }
        SettingItem::Element { keywords, .. } => q.is_empty() || keywords.iter().any(|k| has(k)),
    }
}

/// A page's title in the reference size (card #740): larger than a row, no rule under it, aligned with the groups.
pub const PAGE_TITLE: f32 = 18.;

/// A page of the panel: the library's page with its title styled as [`PAGE_TITLE`], plus what the panel's own navigation draws and
/// searches (card #815): the name, the icon and a copy of each group's items.
#[derive(Clone)]
pub struct Page {
    pub title: SharedString,
    pub icon: Option<gpui::component::Icon>,
    inner: gpui::component::setting::SettingPage,
    groups: Vec<Vec<gpui::component::setting::SettingItem>>,
}

pub fn page(title: impl Into<SharedString>) -> Page {
    use gpui::Styled as _;
    let title = title.into();
    let style = gpui::StyleRefinement::default().text_size(px(PAGE_TITLE)).font_weight(FontWeight::SEMIBOLD).border_color(gpui::transparent_black()).pt(px(20.)).pb(px(4.));
    Page { inner: gpui::component::setting::SettingPage::new(title.clone()).header_style(&style), title, icon: None, groups: Vec::new() }
}

impl Page {
    pub fn icon(mut self, icon: impl Into<gpui::component::Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn group(mut self, group: Group) -> Self {
        self.inner = self.inner.group(group.inner);
        self.groups.push(group.items);
        self
    }

    pub fn groups(mut self, groups: impl IntoIterator<Item = Group>) -> Self {
        for group in groups {
            self = self.group(group);
        }
        self
    }

    /// Whether a search leaves this page: one of its items matches, as the library decides for the page it draws.
    pub fn matches(&self, query: &str) -> bool {
        let q = query.to_lowercase();
        self.groups.iter().flatten().any(|item| item_matches(item, &q))
    }

    /// The library's page, for its `Settings` to draw.
    pub(crate) fn into_library(self) -> gpui::component::setting::SettingPage {
        self.inner
    }
}

pub(crate) fn badge(text: impl Into<SharedString>, bg: gpui::Hsla, fg: gpui::Hsla) -> impl IntoElement {
    div().px(px(7.)).py(px(2.)).rounded(px(6.)).bg(bg).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(fg).child(text.into())
}

/// An on/off switch field: the library's switch, drawn here so the control can be found by name (`switch-<key>`) when a test clicks it.
pub(crate) fn switch_field(
    key: &'static str,
    get: impl Fn(&App) -> bool + 'static,
    set: impl Fn(bool, &mut App) + Clone + 'static,
) -> gpui::component::setting::SettingField<SharedString> {
    gpui::component::setting::SettingField::render(move |_, _, cx| {
        let set = set.clone();
        div().debug_selector(move || format!("switch-{key}")).child(Switch::new(SharedString::from(format!("sw-{key}"))).checked(get(cx)).on_click(move |v: &bool, _, cx| set(*v, cx)))
    })
}

/// The "native only" line of a row this device cannot serve.
pub(crate) fn native_only_item(title: String, hint: String, warning: String, p: Pal) -> gpui::component::setting::SettingItem {
    use gpui::component::setting::{SettingField, SettingItem};
    SettingItem::new(
        title,
        SettingField::render(move |_, _, _| {
            div().debug_selector(|| "native-only".into()).opacity(0.6).text_size(px(12.)).text_color(p.subtle).child(warning.clone())
        }),
    )
    .description(hint)
}
