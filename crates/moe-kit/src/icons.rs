//! Today's icons (Phosphor, MIT, `assets/icons/phosphor`) and letters (Atkinson Hyperlegible Next, OFL, `assets/fonts`).

use rune::Icon;
use rune_kit::Glyphs;

macro_rules! phosphor {
    ($($name:ident $file:literal),* $(,)?) => {
        $(pub static $name: Icon = Icon::svg(
            concat!("moe-", $file),
            include_str!(concat!("../../../assets/icons/phosphor/", $file, ".svg")),
        );)*
        /// Every icon, by its file name.
        pub static ALL: &[(&str, &Icon)] = &[$(($file, &$name)),*];
    };
}

// Only the ones a part or a screen uses; the others in that folder come here with their first use.
phosphor! {
    ARCHIVE "archive",
    ARROW_CLOCKWISE "arrow-clockwise",
    ARROW_DOWN "arrow-down",
    ARROW_UP "arrow-up",
    ARROW_SQUARE_OUT "arrow-square-out",
    ARROWS_LEFT_RIGHT "arrows-left-right",
    ARROWS_OUT "arrows-out",
    BOOKMARK_SIMPLE "bookmark-simple",
    CARET_DOWN "caret-down",
    CARET_LEFT "caret-left",
    CARET_RIGHT "caret-right",
    CARET_UP "caret-up",
    CHAT_CIRCLE "chat-circle",
    CHECK "check",
    CHECK_CIRCLE "check-circle",
    CLOCK "clock",
    CLOUD "cloud",
    CODE "code",
    COLUMNS "columns",
    COPY_SIMPLE "copy-simple",
    DATABASE "database",
    DOTS_THREE "dots-three",
    DOWNLOAD_SIMPLE "download-simple",
    FILE_TEXT "file-text",
    FOLDER_SIMPLE "folder-simple",
    GEAR_SIX "gear-six",
    GIT_BRANCH "git-branch",
    GIT_FORK "git-fork",
    GIT_MERGE "git-merge",
    GITHUB_LOGO "github-logo",
    GLOBE_SIMPLE "globe-simple",
    HOUSE "house",
    LAPTOP "laptop",
    LIGHTNING "lightning",
    LIST_CHECKS "list-checks",
    MAGNIFYING_GLASS "magnifying-glass",
    MAGNIFYING_GLASS_MINUS "magnifying-glass-minus",
    MAGNIFYING_GLASS_PLUS "magnifying-glass-plus",
    PACKAGE "package",
    PAPER_PLANE_TILT "paper-plane-tilt",
    PENCIL_SIMPLE "pencil-simple",
    PLAY "play",
    MINUS "minus",
    PLUS "plus",
    SHIELD "shield",
    SIDEBAR_SIMPLE "sidebar-simple",
    SIDEBAR_RIGHT "sidebar-simple-right",
    SLASH_CIRCLE "slash-circle",
    STOP "stop",
    TERMINAL_WINDOW "terminal-window",
    TREE_STRUCTURE "tree-structure",
    WARNING_CIRCLE "warning-circle",
    WRENCH "wrench",
    X "x",
}

/// The icon at one of the paths of `moe_core::ph!`, which the shared rules name their icons with.
pub fn at(path: &str) -> &'static Icon {
    let file = path
        .strip_prefix("phosphor/")
        .and_then(|p| p.strip_suffix(".svg"));
    let found = ALL.iter().find(|(name, _)| Some(*name) == file);
    debug_assert!(found.is_some(), "{path} is not one of the icons here");
    found.map_or(&FILE_TEXT, |(_, icon)| icon)
}

macro_rules! engine {
    ($file:literal) => {
        Icon::svg(
            concat!("moe-agent-", $file),
            include_str!(concat!("../../../assets/agents/", $file, ".svg")),
        )
    };
}

static CLAUDE: Icon = engine!("claude");
static CODEX: Icon = engine!("codex");
static AGY: Icon = engine!("agy");

/// The mark of the engine a session runs on, in its own colours, by the engine's code.
pub fn engine(code: &str) -> Option<&'static Icon> {
    match code {
        "claude" => Some(&CLAUDE),
        "codex" => Some(&CODEX),
        "agy" => Some(&AGY),
        _ => None,
    }
}

/// The icon with this file name.
pub fn named(file: &str) -> Option<&'static Icon> {
    ALL.iter().find(|(name, _)| *name == file).map(|(_, i)| *i)
}

/// Whether it is one of those: their colours are theirs.
pub(crate) fn is_engine(i: &'static Icon) -> bool {
    [&CLAUDE, &CODEX, &AGY].iter().any(|e| std::ptr::eq(*e, i))
}

/// `rune-kit`'s own drawings, replaced where we have ours.
pub(crate) fn glyphs() -> Glyphs {
    Glyphs {
        check: &CHECK,
        check_small: &CHECK,
        chevron_down: &CARET_DOWN,
        chevron_up: &CARET_UP,
        caret_right: &CARET_RIGHT,
        close: &X,
        clear: &X,
        copy: &COPY_SIMPLE,
        search: &MAGNIFYING_GLASS,
        ..rune_kit::glyphs::DEFAULT
    }
}

/// For `AppSpec::fonts`.
pub static FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Regular.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Medium.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext-Bold.ttf"),
];

/// For `AppSpec::families`: words and code. Code uses the fixed-width letters of the system, as today when no better one is installed.
pub const FAMILIES: (&str, &str) = ("Atkinson Hyperlegible Next", "ui-monospace");
