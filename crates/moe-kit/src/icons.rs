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
    ARROW_CLOCKWISE "arrow-clockwise",
    ARROW_DOWN "arrow-down",
    BOOKMARK_SIMPLE "bookmark-simple",
    CARET_DOWN "caret-down",
    CARET_LEFT "caret-left",
    CARET_RIGHT "caret-right",
    CARET_UP "caret-up",
    CHAT_CIRCLE "chat-circle",
    CHECK "check",
    CHECK_CIRCLE "check-circle",
    CODE "code",
    COPY_SIMPLE "copy-simple",
    DOTS_THREE "dots-three",
    FOLDER_SIMPLE "folder-simple",
    GEAR_SIX "gear-six",
    MAGNIFYING_GLASS "magnifying-glass",
    PLUS "plus",
    SIDEBAR_SIMPLE "sidebar-simple",
    WARNING_CIRCLE "warning-circle",
    X "x",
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
