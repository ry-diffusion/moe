//! The Settings panel (⌘,), card #698: `impl` over the shell's traits, so the same pages draw on the desktop and in the remote client.
//! The panel is the library's `Settings` (card #684) with three sections (Moe, Agents and extensions, Access and security); each page is a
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
pub mod permissions;
pub mod plugins;
pub mod rules;
pub mod view;

pub use view::SettingsView;

use crate::theme::Pal;

/// The panel's page of Remote and of Connections (where "Connect to another Moe" is), in the order `view.rs` lists the pages.
pub const PAGE_REMOTE: usize = 6;
pub const PAGE_CONNECTIONS: usize = 7;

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

/// A row of Connections that only the desktop can serve: it needs the machine's own listener, the system prompt, the Keychain or the push
/// service. The shell draws it; a device without them says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRow {
    Push,
    Remote,
    /// The remote client (debug builds only).
    Connect,
}

/// The shell's answer to writing a rules file.
#[derive(Debug, PartialEq, Eq)]
pub enum Saved {
    Done,
    /// The file on disk is no longer what was opened; nothing was written.
    Conflict,
}

/// The reading column of a page (card #740): groups stop at this width, so a row's label and its control stay close on a wide panel.
pub const READ_W: f32 = 640.;
/// The size of a group's title: small and muted, under the page's own title (card #740).
pub const GROUP_TITLE: f32 = 12.;

/// A group of the panel in the reference layout (card #740): at most [`READ_W`] wide, with a small muted title. The rows keep the
/// library's layout: the label and a short grey description on the left, the control at the right end of the column.
pub fn group() -> gpui::component::setting::SettingGroup {
    use gpui::Styled as _;
    gpui::component::setting::SettingGroup::new().w_full().max_w(px(READ_W)).text_size(px(GROUP_TITLE))
}

/// A page's title in the reference size (card #740): larger than a row, no rule under it, aligned with the reading column.
pub const PAGE_TITLE: f32 = 18.;

/// A page of the panel with its title styled as [`PAGE_TITLE`].
pub fn page(title: impl Into<SharedString>) -> gpui::component::setting::SettingPage {
    use gpui::Styled as _;
    let style = gpui::StyleRefinement::default().text_size(px(PAGE_TITLE)).font_weight(FontWeight::SEMIBOLD).border_color(gpui::transparent_black()).pt(px(20.)).pb(px(4.));
    gpui::component::setting::SettingPage::new(title).header_style(&style)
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
