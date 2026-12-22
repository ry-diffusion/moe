//! What a picture shows (card #816): the screen, the size, the scale and the theme. Plain data with no gpui, so the MCP tool's side (which
//! has no gpui) and the renderer agree on one command line: [`Spec::to_args`] writes it and [`Spec::from_args`] reads it back.

use std::fmt;

/// A page of the Settings panel, in the panel's own order (`moe_ui::settings::SettingsView`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    General,
    Work,
    Engines,
    Bots,
    Rules,
    Plugins,
    Remote,
    Connections,
    Machines,
    Permissions,
    Advanced,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 11] = [
        SettingsPage::General,
        SettingsPage::Work,
        SettingsPage::Engines,
        SettingsPage::Bots,
        SettingsPage::Rules,
        SettingsPage::Plugins,
        SettingsPage::Remote,
        SettingsPage::Connections,
        SettingsPage::Machines,
        SettingsPage::Permissions,
        SettingsPage::Advanced,
    ];

    /// The page's index in the panel (sections flattened).
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        match self {
            SettingsPage::General => "general",
            SettingsPage::Work => "work",
            SettingsPage::Engines => "engines",
            SettingsPage::Bots => "bots",
            SettingsPage::Rules => "rules",
            SettingsPage::Plugins => "plugins",
            SettingsPage::Remote => "remote",
            SettingsPage::Connections => "connections",
            SettingsPage::Machines => "machines",
            SettingsPage::Permissions => "permissions",
            SettingsPage::Advanced => "advanced",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_lowercase();
        Self::ALL.into_iter().find(|p| p.name() == s).or(match s.as_str() {
            "geral" => Some(SettingsPage::General),
            "trabalho" => Some(SettingsPage::Work),
            "motores" | "agentes" => Some(SettingsPage::Engines),
            "regras" => Some(SettingsPage::Rules),
            "conexoes" | "conexões" => Some(SettingsPage::Connections),
            "maquinas" | "máquinas" => Some(SettingsPage::Machines),
            "permissoes" | "permissões" => Some(SettingsPage::Permissions),
            "avancado" | "avançado" => Some(SettingsPage::Advanced),
            _ => None,
        })
    }
}

/// The screen a scene draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// A conversation open in the frame, with the sidebar.
    #[default]
    Chat,
    /// The frame with no conversation open: the sidebar's projects and sessions.
    Sidebar,
    /// The Settings panel over the frame, at one page.
    Settings(SettingsPage),
    /// A project's board.
    Board,
    /// The image viewer over a conversation with pictures.
    Image,
    /// The composer's tasks item (card #855) on its own: the compact chin, the full one and the open list; beside it, the run cards
    /// of the chat (card #856).
    Tasks,
}

impl Screen {
    /// Every screen a scene can draw, Settings at each page.
    pub fn all() -> Vec<Screen> {
        let mut v = vec![Screen::Chat, Screen::Sidebar, Screen::Board, Screen::Image, Screen::Tasks];
        v.extend(SettingsPage::ALL.into_iter().map(Screen::Settings));
        v
    }

    /// Reads `chat`, `sidebar`, `board`, `image`, `tasks`, `settings`, `settings/<page>` (also `settings:<page>`, `ajustes › <page>` and the
    /// Portuguese names).
    pub fn parse(s: &str) -> Result<Self, SpecError> {
        let t = s.trim().to_lowercase();
        let (head, page) = match t.split_once(['/', ':', '›', '>']) {
            Some((h, p)) => (h.trim().to_string(), Some(p.trim().to_string())),
            None => (t.clone(), None),
        };
        let screen = match head.as_str() {
            "chat" | "conversa" => Screen::Chat,
            "sidebar" | "barra" | "lateral" => Screen::Sidebar,
            "board" | "quadro" | "kanban" => Screen::Board,
            "image" | "imagem" | "lightbox" | "viewer" | "visualizador" => Screen::Image,
            "tasks" | "tarefas" => Screen::Tasks,
            "settings" | "ajustes" | "preferences" => match page.as_deref() {
                None | Some("") => Screen::Settings(SettingsPage::General),
                Some(p) => Screen::Settings(SettingsPage::parse(p).ok_or_else(|| SpecError::Page(p.to_string()))?),
            },
            _ => return Err(SpecError::Screen(s.to_string())),
        };
        if page.is_some() && !matches!(screen, Screen::Settings(_)) {
            return Err(SpecError::Screen(s.to_string()));
        }
        Ok(screen)
    }
}

impl fmt::Display for Screen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Screen::Chat => f.write_str("chat"),
            Screen::Sidebar => f.write_str("sidebar"),
            Screen::Board => f.write_str("board"),
            Screen::Image => f.write_str("image"),
            Screen::Tasks => f.write_str("tasks"),
            Screen::Settings(p) => write!(f, "settings/{}", p.name()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Theme {
    pub fn name(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Result<Self, SpecError> {
        match s.trim().to_lowercase().as_str() {
            "light" | "claro" => Ok(Theme::Light),
            "dark" | "escuro" => Ok(Theme::Dark),
            _ => Err(SpecError::Theme(s.to_string())),
        }
    }
}

/// The Chat | Code tab of the window (card #817).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Code,
    Chat,
}

impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Tab::Code => "code",
            Tab::Chat => "chat",
        }
    }

    pub fn parse(s: &str) -> Result<Self, SpecError> {
        match s.trim().to_lowercase().as_str() {
            "code" | "codigo" | "código" => Ok(Tab::Code),
            "chat" | "conversa" => Ok(Tab::Chat),
            _ => Err(SpecError::Tab(s.to_string())),
        }
    }
}

/// One picture: the screen, the tab, the window's logical size, the scale and the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub screen: Screen,
    pub width: u32,
    pub height: u32,
    /// 1 or 2 device pixels per logical pixel.
    pub scale: u32,
    pub theme: Theme,
    /// The tab the frame opens on (Code unless the window was on Chat).
    pub tab: Tab,
}

impl Default for Spec {
    fn default() -> Self {
        Self { screen: Screen::Chat, width: 1400, height: 900, scale: 1, theme: Theme::Light, tab: Tab::Code }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SpecError {
    #[error("unknown screen {0:?}: use chat, sidebar, board, image, tasks or settings/<page> ({pages})", pages = SettingsPage::ALL.map(SettingsPage::name).join(", "))]
    Screen(String),
    #[error("unknown settings page {0:?}: use one of {pages}", pages = SettingsPage::ALL.map(SettingsPage::name).join(", "))]
    Page(String),
    #[error("unknown theme {0:?}: use light or dark")]
    Theme(String),
    #[error("unknown tab {0:?}: use code or chat")]
    Tab(String),
    #[error("bad size {0:?}: use WIDTHxHEIGHT, each 320..=4096")]
    Size(String),
    #[error("bad scale {0:?}: use 1 or 2")]
    Scale(String),
    #[error("unknown argument {0:?}")]
    Arg(String),
    #[error("{0} needs a value")]
    Missing(String),
}

/// Reads `1400x900`.
pub fn parse_size(s: &str) -> Result<(u32, u32), SpecError> {
    let bad = || SpecError::Size(s.to_string());
    let (w, h) = s.trim().split_once(['x', 'X', '×']).ok_or_else(bad)?;
    let (w, h): (u32, u32) = (w.trim().parse().map_err(|_| bad())?, h.trim().parse().map_err(|_| bad())?);
    if !(320..=4096).contains(&w) || !(320..=4096).contains(&h) {
        return Err(bad());
    }
    Ok((w, h))
}

impl Spec {
    /// The renderer's arguments for this spec.
    pub fn to_args(&self) -> Vec<String> {
        vec![
            "--screen".into(),
            self.screen.to_string(),
            "--size".into(),
            format!("{}x{}", self.width, self.height),
            "--scale".into(),
            self.scale.to_string(),
            "--theme".into(),
            self.theme.name().into(),
            "--tab".into(),
            self.tab.name().into(),
        ]
    }

    /// Reads the renderer's arguments; also returns `--out` when given. Unknown arguments are refused.
    pub fn from_args<I: IntoIterator<Item = String>>(args: I) -> Result<(Spec, Option<String>), SpecError> {
        let mut spec = Spec::default();
        let mut out = None;
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            let mut val = || it.next().ok_or_else(|| SpecError::Missing(a.clone()));
            match a.as_str() {
                "--screen" => spec.screen = Screen::parse(&val()?)?,
                "--size" => (spec.width, spec.height) = parse_size(&val()?)?,
                "--scale" => {
                    let v = val()?;
                    spec.scale = match v.trim() {
                        "1" => 1,
                        "2" => 2,
                        _ => return Err(SpecError::Scale(v)),
                    };
                }
                "--theme" => spec.theme = Theme::parse(&val()?)?,
                "--tab" => spec.tab = Tab::parse(&val()?)?,
                "--out" => out = Some(val()?),
                _ => return Err(SpecError::Arg(a)),
            }
        }
        Ok((spec, out))
    }

    /// A file name for the picture: `moe-<screen>-<theme>-<w>x<h>`.
    pub fn file_stem(&self) -> String {
        format!("moe-{}-{}-{}x{}", self.screen.to_string().replace('/', "-"), self.theme.name(), self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_round_trips_through_the_command_line() {
        for screen in Screen::all() {
            for theme in [Theme::Light, Theme::Dark] {
                for tab in [Tab::Code, Tab::Chat] {
                    let s = Spec { screen, width: 1280, height: 800, scale: 2, theme, tab };
                    assert_eq!(Spec::from_args(s.to_args()).unwrap(), (s, None));
                }
                let s = Spec { screen, width: 1280, height: 800, scale: 2, theme, tab: Tab::Code };
                assert_eq!(Spec::from_args(s.to_args()).unwrap(), (s, None));
            }
        }
    }

    #[test]
    fn screens_parse_in_english_and_portuguese() {
        assert_eq!(Screen::parse("ajustes › engines").unwrap(), Screen::Settings(SettingsPage::Engines));
        assert_eq!(Screen::parse("settings:permissões").unwrap(), Screen::Settings(SettingsPage::Permissions));
        assert_eq!(Screen::parse("Settings").unwrap(), Screen::Settings(SettingsPage::General));
        assert_eq!(Screen::parse("quadro").unwrap(), Screen::Board);
        assert_eq!(Screen::parse("visualizador").unwrap(), Screen::Image);
        assert_eq!(Screen::parse("tarefas").unwrap(), Screen::Tasks);
        assert!(matches!(Screen::parse("desktop"), Err(SpecError::Screen(_))));
        assert!(matches!(Screen::parse("chat/x"), Err(SpecError::Screen(_))));
        assert!(matches!(Screen::parse("settings/nope"), Err(SpecError::Page(_))));
    }

    #[test]
    fn bad_values_are_refused() {
        assert_eq!(parse_size("1400x900").unwrap(), (1400, 900));
        assert!(parse_size("10x10").is_err());
        assert!(parse_size("big").is_err());
        assert!(Spec::from_args(["--scale".into(), "3".into()]).is_err());
        assert!(Spec::from_args(["--window".into()]).is_err());
        assert!(Spec::from_args(["--theme".into()]).is_err());
    }
}
