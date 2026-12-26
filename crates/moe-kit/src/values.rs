//! Today's colours, measures and letters (`crates/moe-ui/src/theme.rs`, `scale.rs` and `sidebar_measures.rs`), copied, not imported: this
//! crate must not bring the old interface along. The tests here compare the numbers with those files while they exist.

use rune::{Color, PillStyle, Shadow, TextStyle};
use rune_kit::{
    BadgeMetrics, ButtonMetrics, BySize, DialogMetrics, FieldMetrics, IconButtonMetrics,
    KeybindMetrics, Kit, KitExt, PopoverMetrics, PopupRowMetrics, ProgressMetrics, SegmentedLook,
    SegmentedMetrics, StateColors, SwitchLook, SwitchMetrics, over,
};

use crate::icons;
use crate::motion::{Moves, colour_fast};

/// Today's design units are drawn 1.2 times larger; every measure below is already in points.
pub const ZOOM: f32 = 1.2;

const fn z(units: f32) -> f32 {
    units * ZOOM
}

pub const SP_1: f32 = z(4.0);
pub const SP_2: f32 = z(8.0);
pub const SP_3: f32 = z(12.0);
pub const SP_4: f32 = z(16.0);
pub const SP_5: f32 = z(24.0);
pub const SP_6: f32 = z(32.0);

// The shapes of Material 3 (`ShapeTokens.kt`, androidx, Apache 2.0), in points: extra small, small, medium, large and extra large. A row and a
// button are "full": half of their height.
pub const RAD_XS: f32 = 4.0;
pub const RAD_SM: f32 = 8.0;
pub const RAD_BASE: f32 = 12.0;
pub const RAD_MD: f32 = 16.0;
pub const RAD_LG: f32 = 28.0;
pub const RAD_ROW: f32 = ROW_LIST / 2.0;
/// "Large increased": the words of the person.
pub const RAD_BUBBLE: f32 = 20.0;
/// Between two pieces of one group: the lines of a list, the buttons of a group (`ListTokens.SegmentedGap`).
pub const SEGMENT_GAP: f32 = 2.0;
/// The page is a sheet over the window's own colour, with this much of it around.
pub const SHEET_GAP: f32 = 8.0;

pub const ROW_LIST: f32 = z(32.0);
/// A place of a project: they are many, and the conversations are under them.
pub const ROW_PLACE: f32 = z(27.0);
pub const ROW_MAIN: f32 = z(36.0);
/// A row with a title and a detail: their two lines and the space around them.
pub const ROW_TWO: f32 = LEAD_BASE + LEAD_SM + SP_2;
/// A small button: Material's extra small one, a little lower.
pub const SMALL_H: f32 = z(25.0);
pub const ROW_GAP: f32 = z(2.2);

pub const TXT_SM: f32 = z(12.0);
pub const TXT_MD: f32 = z(13.0);
pub const TXT_BASE: f32 = z(14.0);
pub const TXT_TITLE: f32 = z(16.0);
pub const TXT_HEAD: f32 = z(20.0);

pub const LEAD_SM: f32 = z(18.0);
pub const LEAD_MD: f32 = z(20.0);
pub const LEAD_BASE: f32 = z(21.0);
pub const LEAD_TITLE: f32 = z(24.0);
pub const LEAD_HEAD: f32 = z(27.0);

pub const TAB_PAD: f32 = SP_3;
pub const TAB_GAP: f32 = z(2.0);

/// `kit.rs`: the sizes of an icon, small to large, and the caret of a row that opens (`sidebar.rs`).
pub const IC_XS: f32 = z(11.5);
pub const IC_SM: f32 = z(14.0);
pub const IC_MD: f32 = z(17.0);
pub const IC_CARET: f32 = z(10.0);
pub const GLYPH: f32 = z(16.0);
pub const GLYPH_MD: f32 = z(20.0);
pub const GLYPH_LG: f32 = z(28.0);
/// The icon of the system's menu bar, in its own points: it does not follow the scale of the window.
pub const TRAY_ICON: f32 = 18.0;
pub const DOT: f32 = z(8.0);
pub const LINE: f32 = 1.0;

// The frame: `chrome.rs`, `sidebar_tabs.rs` (its switch is in `kit.rs`) and `sidebar_footer.rs`.
pub const SIDEBAR_W: f32 = z(248.0);
/// The bar at the top of the window, and the sidebar's foot.
pub const BAR_H: f32 = z(45.0);
/// Where the bar's first button starts: past the window's own three buttons, which only a Mac draws there.
pub const BAR_LEFT: f32 = if cfg!(target_os = "macos") {
    z(76.0)
} else {
    z(12.0)
};
/// The window's own buttons on a Mac: in the middle of the bar, as in `crates/moe/src/main.rs`.
pub const CHROME: rune::Chrome = rune::Chrome {
    full_size_content: true,
    traffic_lights: Some((21.0, 20.0)),
    drag_regions: true,
};
pub const BAR_GAP: f32 = z(2.0);
/// The chip of what is in progress and its list: `progress_chip.rs`.
pub const PROGRESS_CHIP_W: f32 = z(180.0);
pub const PROGRESS_LIST_W: f32 = z(300.0);
/// The list under the "Slow I/O" warning: `popovers.rs`.
pub const SLOW_IO_W: f32 = z(268.0);
/// Widest the full line of the tasks under the box gets: `tasks_chip.rs`.
pub const TASKS_FULL_W: f32 = z(320.0);
// The group column at the left of the sidebar: `group_column.rs`.
pub const GCOL_W: f32 = z(44.0);
pub const GCOL_TILE: f32 = z(30.0);
pub const GCOL_GAP: f32 = z(5.0);
pub const GCOL_DOT: f32 = z(6.7);
pub const GCOL_RING: f32 = z(10.0);
pub const GCOL_GLYPH: f32 = z(15.0);
/// The logo or the initial of a project on its tile.
pub const GCOL_LOGO: f32 = z(20.0);
pub const GCOL_RULE: f32 = z(17.0);
/// The project's name in the bar is cut at this width; the title has the rest.
pub const BAR_PROJECT_W: f32 = z(140.0);
/// The field the title becomes while it is being changed.
pub const RENAME_W: f32 = z(320.0);
/// The menus of a session and of what can be started are at least this wide.
pub const MENU_SESSION_W: f32 = z(260.0);
pub const MENU_NEW_W: f32 = z(230.0);
pub const SEG_H: f32 = z(28.0);
pub const SEG_ICON_W: f32 = z(36.0);
pub const SEG_RADIUS: f32 = SEG_H / 2.0;
pub const FOOTER_ROW_H: f32 = z(36.0);
pub const AVATAR: f32 = z(18.0);
pub const AVATAR_RADIUS: f32 = z(4.5);
pub const AVATAR_TEXT: f32 = z(8.5);

// The sidebar's rows: `sidebar_measures.rs` and `sidebar.rs`.
pub const SECTION_H: f32 = z(24.0);
pub const PROJECT_ICON: f32 = z(13.4);
/// A row with a card's agent: its name over its state.
pub const ROW_AGENT: f32 = z(54.0);
/// Where a session, a card's agent and the row that shows more of them start.
pub const PAD_SESSION: f32 = z(12.0);
pub const PAD_AGENT: f32 = z(26.0);
pub const PAD_MORE: f32 = z(49.0);
/// The dot at the end of a row.
pub const DOT_ROW: f32 = SP_1;
/// The clock before the time a usage limit ends.
pub const RESET_ICON: f32 = z(11.0);
/// How the dot of what is at work breathes (`sidebar_list.rs`, `pulse_animation`): gpui's `pulsating_between(0.4, 1.)` over a second, in
/// eight steps. These are its values at each step, and the curve in between is never drawn.
pub const PULSE_PERIOD: f32 = 1.0;
pub const PULSE_STEPS: f32 = 8.0;
pub const PULSE: [(f32, f32); 9] = [
    (0.0, 0.7),
    (0.125, 0.859),
    (0.25, 1.0),
    (0.375, 0.859),
    (0.5, 0.7),
    (0.625, 0.541),
    (0.75, 0.4),
    (0.875, 0.541),
    (1.0, 0.7),
];
/// The icon of a chat, and the bar beside the open session.
pub const CHAT_ICON: f32 = z(15.0);
pub const MARK_LEFT: f32 = z(1.0);
pub const MARK_W: f32 = z(2.0);
/// The check of a selected session, on a square as large as [`SP_4`].
pub const PICK_CHECK: f32 = z(10.5);

// The notices: `toast.rs`.
pub const TOAST_W: f32 = z(320.0);
pub const TOAST_BOTTOM: f32 = z(110.0);
/// Where a notice's second line starts: under the title, after the mark.
pub const TOAST_INDENT: f32 = SP_2 + z(13.0);

/// Nothing to press is smaller than this, and a measure is allowed to be this far off before `check.rs` calls it wrong: Rune puts boxes on whole
/// pixels and a line of text is a fraction taller or shorter than its box.
pub const HIT_MIN: f32 = GLYPH_MD;
pub const ROUNDING: f32 = 1.0;

/// The line that shows where a row that is dragged will go.
pub const DROP_LINE: f32 = z(2.0);
/// The branch of the project under the pointer is cut at this width, so that the project's name keeps the larger part.
pub const BRANCH_W: f32 = z(56.0);
/// It gives way to the name down to this.
pub const BRANCH_LEAST: f32 = GLYPH_MD;
/// How much sooner than the words beside it something loses its width.
pub const GIVES_WAY: f32 = 1000.0;
/// The summary of a row, beside it.
pub const SUMMARY_W: f32 = z(280.0);
/// The pointer rests this long on a row before its summary shows, and is this long away before it goes.
pub const REST: std::time::Duration = std::time::Duration::from_millis(450);
pub const REST_AWAY: std::time::Duration = std::time::Duration::from_millis(120);

// The conversation: `chat.rs`, `chat_look.rs`, `items.rs`, `tools.rs`, `iobox.rs`, `task_card.rs` and `present.rs`.
/// The column of a conversation, and the space above each of its rows and above the first.
/// Its width is some 85 letters: more than that and the eye loses the next line.
pub const TALK_W: f32 = z(688.0);
pub const TALK_GAP: f32 = LEAD_BASE / 2.0;
pub const TALK_TOP: f32 = z(24.0);
/// A long message of the person shows this much, and its last lines fade.
pub const CUT_H: f32 = 9.5 * LEAD_BASE;
pub const CUT_FADE: f32 = 2.0 * LEAD_BASE;
/// What an open step shows of the command, of the output and of a subagent's calls, and what an open thought shows, before it scrolls.
pub const INPUT_H: f32 = z(160.0);
pub const OUTPUT_H: f32 = z(400.0);
pub const STEPS_H: f32 = z(240.0);
pub const THOUGHT_H: f32 = z(260.0);
/// The tallest picture, alone and in a strip, and the room of one that is not here yet.
pub const IMAGE_H: f32 = z(448.0);
pub const STRIP_H: f32 = z(240.0);
/// No picture of a conversation is drawn larger than this, so none is kept larger. The large one is another copy.
pub const PICTURE_MOST: [f32; 2] = [TALK_W, IMAGE_H];
/// Device pixels per point of what is decoded: a window that goes to a sharper screen needs nothing decoded again.
pub const PICTURE_SHARP: f32 = 2.0;
pub const PICTURE_W: f32 = z(240.0);
pub const PICTURE_H: f32 = z(160.0);
/// A drawing the agent wrote.
pub const DRAWING_H: f32 = z(420.0);
pub const CHART_H: f32 = z(240.0);
pub const THUMB_H: f32 = LEAD_BASE;
pub const THUMB_W: f32 = z(40.0);
pub const FILE_W: f32 = z(440.0);
/// The card of an artifact, and the tallest a drawing is in what it opens (`artifacts.rs`).
pub const ARTIFACT_W: f32 = z(332.0);
pub const ARTIFACT_DRAWING_H: f32 = z(520.0);
pub const FILE_ICON: f32 = z(36.0);
pub const PLAN_W: f32 = z(56.0);
/// The light over the bar of a plan that is worked on: how strong it is, and the seconds it takes to cross.
pub const BAND_INK: f32 = 0.75;
pub const BAND: f64 = 1.6;
/// A pie's names are this far from it, and at most this wide.
pub const PIE_GAP: f32 = 15.0;
pub const PIE_NAME_W: f32 = z(120.0);
/// A piece of a design (`design_chip.rs`).
pub const DESIGN_W: f32 = 380.0;
pub const DESIGN_ICON: f32 = z(56.0);
pub const DESIGN_FILL: f32 = 0.4;
/// A message that waits in the queue is this faint.
pub const QUEUED_INK: f32 = 0.60;
/// The column of members at the right of a group chat (`group_view.rs`).
pub const MEMBERS_W: f32 = z(200.0);
/// The least the conversation keeps beside that column; with less, the column comes over it when asked for.
pub const MEMBERS_LEAVE: f32 = z(360.0);
/// The column of "What do you want to create?" (`create.rs`), and the room over and under it.
pub const CREATE_W: f32 = z(640.0);
pub const CREATE_PY: f32 = z(40.0);
/// The most lines the box of the idea grows to.
pub const IDEA_LINES: usize = 12;
/// The author's initial beside a quote (`group_view.rs`).
pub const QUOTE_FACE: f32 = z(16.0);
/// The dialog with all of what went in a step and came out (`iobox.rs`), and how much of each shows before it scrolls.
pub const WHOLE_W: f32 = z(900.0);
pub const WHOLE_H: f32 = z(360.0);
/// The bar of a run, and the piece that crosses it when nobody knows how far it is.
pub const BAR: f32 = z(2.0);
pub const PIECE: f32 = 0.3;
/// A place of a queue.
pub const SQUARE: f32 = z(7.0);
/// The rule beside an open thought.
pub const RULE: f32 = 2.0;
/// Under a paragraph: 0.75 of the size of the letters.
pub const PARAGRAPH_GAP: f32 = 0.75 * TXT_BASE;
pub const CODE_PAD: f32 = 14.0;
/// A light goes over words that say something goes on in this many seconds.
pub const SHIMMER: f64 = 3.0;
/// A word that just came is all there after this many seconds.
pub const WORD_FADE: f32 = 0.15;
/// Enough for a soft movement, and half the work of a screen's 60.
pub const LOOP_RATE: f32 = 30.0;
/// The most frames a second for what moves with nobody touching it, such as a reply that arrives and the list that follows it: Rune
/// gives the screen's own rate again at once to a click, a key or a scroll.
pub const AMBIENT_RATE: f32 = 60.0;
/// The same while another window has the keyboard.
pub const UNFOCUSED_RATE: f32 = 15.0;
/// How long the words stay still before where they are is kept, in seconds.
pub const READ_SETTLE: f64 = 0.5;
/// What rounding leaves of the distance to the end of a conversation.
pub const END_SLACK: f32 = 1.0;
/// The page above is asked for this long before the first row shows.
pub const NEAR_TOP: f32 = z(600.0);
/// The search in a conversation, and how strong the colour of a row it found is: the one the person is at, and the others.
pub const FIND_W: f32 = z(310.0);
pub const FOUND_FILL: [f32; 2] = [0.14, 0.06];
pub const FOUND_LINE: [f32; 2] = [0.55, 0.22];
/// Your message's bubble is at most this wide.
pub const BUBBLE_W: f32 = z(512.0);
// The box where a message is written: `composer.rs`.
/// The send button with nothing to send, and the light over it under the pointer.
pub const OFF_FILL: f32 = 0.5;
pub const OFF_INK: f32 = 0.55;
pub const SOLID_HOVER: f32 = 0.12;
/// A permission shows this much of the command, a form this many rows, before they scroll (`ask.rs`, `chat_look.rs`).
pub const ASK_BODY_H: f32 = z(240.0);
pub const ASK_FADE: f32 = z(28.0);
pub const ASK_ROWS_H: f32 = 6.5 * ROW_LIST;
/// The name of an option has at most this share of its row.
pub const ASK_NAME: f32 = 0.6;
pub const ASK_RING: f32 = 0.60;
pub const ASK_BUTTON_H: f32 = z(24.0);
/// The menus of the row under the box, the width its branch may take, and the ring that says how full the model's window is.
pub const MENU_MODEL_W: f32 = z(220.0);
pub const MENU_MODE_W: f32 = z(280.0);
pub const MENU_MACHINE_W: f32 = z(260.0);
pub const CHIN_BRANCH_W: f32 = z(140.0);
/// `context_ring.rs` draws it 20 wide in a picture of 16: the line is 2.4 of those 20.
pub const RING: f32 = SP_4;
pub const RING_LINE: f32 = RING * 2.4 / 20.0;
/// Over this the ring is red, and over the other amber.
pub const USE_RED: f32 = 0.8;
pub const USE_AMBER: f32 = 0.6;
/// The panel over the ring, the square of a part of the window in it, and the part of the MCP tools.
pub const USE_W: f32 = z(268.0);
pub const USE_DOT: f32 = z(2.0);
pub(crate) fn mcp_ink() -> Color {
    hsl(0.06, 0.75, 0.55)
}
/// The clock of a sleeping account.
pub const IC_CLOCK: f32 = z(13.0);
/// What was picked and is on its way to the Host.
pub const LEAVING: f32 = 0.55;
/// The accent over the box while files are dragged over it.
pub const OVER_FILL: f32 = 0.06;
/// A picture attached to a message, and the widest a file is (`file_chip.rs`).
pub const PIECE_H: f32 = z(72.0);
pub const PILL_W: f32 = z(300.0);
pub const PILL_ICON: f32 = z(18.0);
pub const PILL_FILL: f32 = 0.4;

/// The panes of card MOE-1221. The columns of the manager; the least of a bar that uses anything; how far in each step of a process is; the
/// fill of a line that uses too much and of a plugin's banner.
pub const USE_CPU_W: f32 = z(44.0);
pub const USE_MEM_W: f32 = z(60.0);
pub const USE_DISK_W: f32 = z(60.0);
pub const BAR_MIN: f32 = 0.04;
pub const INDENT: f32 = SP_3;
pub const HOT_FILL: f32 = 0.10;
/// A frame of a design in the grid: how tall it may be, the first height and one step of it; how narrow and how wide its shape may make it.
pub const FRAME_H: (f32, f32) = (z(64.0), z(320.0));
pub const FRAME_FIRST_H: f32 = z(96.0);
pub const FRAME_STEP: f32 = 1.25;
pub const THUMB_SHAPE: (f32, f32) = (0.5, 3.0);
pub const PIN_LINE: f32 = z(2.0);
/// The least of the address of a page that is seen.
pub const ADDRESS_W: f32 = z(96.0);
/// The most of the band of an agent there is over the box; the rest scrolls.
pub const NOTICE_H: f32 = z(160.0);
/// The share of the window a large frame has.
pub const STAGE_ROOM: (f32, f32) = (0.86, 0.66);
/// What a small window keeps for the title over that frame and two lines of buttons under it.
pub const STAGE_REST: f32 = z(190.0);
pub const COMMENT_W: f32 = z(360.0);
pub const STAT_W: f32 = z(90.0);

// The panes beside a conversation: `dock.rs`.
/// A pane, or the conversation beside it, is never narrower or lower than this; a window with no room for both shows the pane alone.
pub const PANE_MIN: f32 = z(240.0);
pub const PANE_H_MIN: f32 = z(100.0);
/// How far from the line between two panes it can still be taken.
pub const SPLIT_HIT: f32 = 10.0;
/// The share of the conversation a pane opens with.
pub const PANE_SHARE: f32 = 0.8;

// The changes: `changes.rs`.
/// The colour behind a line that came or left, and behind words that say what is missing.
pub const ACT_LINE: f32 = 0.08;
pub const TINT: f32 = 0.10;

// The terminal: `terminal.rs`. It is dark in both themes, as the programs in it expect.
pub const TERM_TEXT: f32 = SP_3;
pub const TERM_LINE: f32 = 1.35 * TERM_TEXT;
pub const TERM_FILL: u32 = 0x0016_1616;
pub const TERM_INK: u32 = 0x00F2_F4F8;
pub const TERM_FAINT: u32 = 0x00A2_A9B0;
pub const TERM_PICKED: u32 = 0x0039_3939;
pub const TERM_CURSOR: f32 = 0.75;
/// A screen is never told to be smaller than this.
pub const TERM_LEAST: (u16, u16) = (20, 5);
pub const TERM_MOST: (u16, u16) = (600, 300);
pub const TERM_TAB_W: f32 = z(180.0);

// The board: `board_view.rs` and `board.rs`.
/// A lane is at least this wide, so that a title fits; the paused one folds to a strip.
pub const LANE_W: f32 = z(224.0);
pub const PAUSED_W: f32 = z(72.0);
/// In a low window the board scrolls instead of leaving its lanes no room for a card.
pub const LANES_H: f32 = z(320.0);
pub const DRAG_W: f32 = z(248.0);
/// How much of the sidebar's colour a lane has over the window's: dark, light.
pub const LANE_FILL: [f32; 2] = [0.62, 0.72];
pub const HEAD_FILL: f32 = 0.08;
pub const EMPTY_LINE: f32 = 0.65;
/// The edge of what is under the pointer or calls, and the one of an urgent card or a bundle.
pub const TINT_LINE: f32 = 0.65;
pub const URGENT_LINE: f32 = 0.45;
pub const PICKED_FILL: f32 = 0.14;
pub const BUNDLE_EDGE: f32 = 4.0;
pub const CARD_NOTE_INK: f32 = 0.55;
/// A guess for a card not measured yet.
pub const CARD_H: f32 = z(120.0);
/// A card in one line of the list, and the least its title and its note have there.
/// Where work is asked for.
pub const ASK_H: f32 = z(42.0);
pub const ISSUE_H: f32 = z(40.0);
/// What a card is set to, beside its page.
pub const ISSUE_SIDE: f32 = z(248.0);
/// The name of a property, before what it is.
pub const PROP_W: f32 = z(72.0);
pub const ISSUE_WORDS: f32 = z(160.0);
/// The open card.
pub const DIALOG_CARD_W: f32 = z(640.0);
/// The box where what a card asks is written, and the one of a decision.
pub const SPEC_LINES: usize = 10;
pub const DECISION_LINES: usize = 3;
/// The box of the rules of a project, which is a whole file.
pub const RULES_LINES: usize = 18;

/// A guess for a row not measured yet; Rune corrects it when the row is laid out.
pub const MESSAGE_H: f32 = z(60.0);
pub const DIALOG_W: f32 = z(400.0);
/// The dialog of a project (`dialogs.rs`).
pub const DIALOG_PROJECT_W: f32 = z(460.0);
/// The search of commands and the help: a row fits its explanation. The search keeps its height while the list changes.
pub const PALETTE_W: f32 = z(520.0);
/// Part of one more row shows at its end, so it is seen that the list goes on.
pub const PALETTE_H: f32 = z(420.0);
/// What "/" and "@" list: ten lines, all that "/" gives.
pub const OFFERED_H: f32 = 10.0 * ROW_LIST;

/// The settings (`moe-ui`: `settings/nav.rs`, `settings/view.rs`): the menu, the widest a page gets, and the fields on its lines.
pub const SET_NAV_W: f32 = z(200.0);
pub const SET_PAGE_W: f32 = z(720.0);
/// The words of a line are never narrower: what changes it goes under them instead.
pub const SET_WORDS_MIN: f32 = z(200.0);
pub const SET_NUMBER_W: f32 = z(72.0);
/// The box of a file of rules, or of a bot's instructions, and the menu of a field at its smallest.
pub const SET_TEXT_ROWS: [usize; 2] = [4, 16];
pub const SET_MENU_W: f32 = z(200.0);
/// One module of a pairing code's QR, and the quiet band around it, in modules.
pub const QR_MODULE: f32 = 4.0;
pub const QR_QUIET: f32 = 4.0;

/// The bar at the foot of a phone: its height, the pill of the place in use, the dot of what waits and its words ("label medium").
pub const NAV_BAR_H: f32 = 72.0;
pub const NAV_PILL: (f32, f32) = (56.0, 32.0);
pub const NAV_DOT: f32 = 8.0;
pub const TXT_NAV: f32 = 12.0;
pub const LEAD_NAV: f32 = 16.0;

/// The start of the app: its column, the card of a project and the greeting ("headline medium", emphasized).
pub const HUB_W: f32 = z(760.0);
pub const HUB_CARD_W: f32 = z(168.0);
pub const HUB_CARD_H: f32 = z(120.0);
pub const TXT_HELLO: f32 = z(28.0);
pub const LEAD_HELLO: f32 = z(36.0);

pub const WINDOW: (f32, f32) = (1200.0, 800.0);
pub const WINDOW_MIN: (f32, f32) = (744.0 + GCOL_W, 480.0);

/// The palette: Oxocarbon, IBM Carbon's greys and hues (card MOE-1261). The names are the ones of `moe-ui` (`Pal`).
#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub chrome: Color,
    pub content: Color,
    pub card: Color,
    pub text: Color,
    pub muted: Color,
    pub subtle: Color,
    pub acc: Color,
    pub ink: Color,
    pub red: Color,
    pub amber: Color,
    pub green: Color,
    pub bubble: Color,
    pub button_ink: Color,
    pub m3: Roles,
}

/// The colour roles of Material 3 that `rune-kit` has no name for, filled with Oxocarbon: a container is a quiet surface of that colour, and
/// `on_` is the ink over it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Roles {
    pub container_low: Color,
    pub container: Color,
    pub container_high: Color,
    pub container_highest: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub tertiary_container: Color,
    pub on_tertiary_container: Color,
}

pub fn roles(k: &Kit) -> Roles {
    colours(k.dark).m3
}

pub fn colours(dark: bool) -> Colours {
    let c = |d: u32, l: u32| Color::srgb(if dark { d } else { l });
    Colours {
        chrome: c(0x1F1F1F, 0xECEFF6),
        content: c(0x161616, 0xFFFFFF),
        card: c(0x282828, 0xF2F4F8),
        text: c(0xF2F4F8, 0x161616),
        muted: c(0xA2A9B0, 0x4D5358),
        subtle: c(0xA2A9B0, 0x5B6268),
        acc: c(0x78A9FF, 0x0353E9),
        ink: c(0xFFFFFF, 0x000000),
        red: c(0xF2609F, 0xC92368),
        amber: c(0xFF832B, 0xB34A00),
        green: c(0x42BE65, 0x177A35),
        bubble: c(0x282828, 0xF2F4F8),
        button_ink: c(0x161616, 0xFFFFFF),
        m3: Roles {
            container_low: c(0x1C1C1C, 0xF6F8FC),
            container: c(0x1F1F1F, 0xECEFF6),
            container_high: c(0x282828, 0xE6EAF2),
            container_highest: c(0x333333, 0xDDE1E6),
            primary_container: c(0x0A3A8C, 0xD0E2FF),
            on_primary_container: c(0xD0E2FF, 0x001D6C),
            secondary_container: c(0x2B3A55, 0xD6E4FF),
            on_secondary_container: c(0xD0E2FF, 0x002D6C),
            tertiary_container: c(0x4A2A63, 0xE8DAFF),
            on_tertiary_container: c(0xE8DAFF, 0x31135E),
        },
    }
}

/// `sidebar_list.rs`: the hues a project's initial may be on.
const HUES: [f32; 8] = [0.02, 0.08, 0.13, 0.33, 0.52, 0.6, 0.75, 0.9];

/// The square behind a project's initial, always the same for the same folder name (`kit.rs`, `hash`).
pub(crate) fn initial_fill(dark: bool, folder: &str) -> Color {
    let hash = folder.bytes().fold(1469598103934665603u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(1099511628211)
    });
    hsl(
        HUES[(hash % HUES.len() as u64) as usize],
        0.55,
        if dark { 0.45 } else { 0.55 },
    )
}

/// Every part from 0 to 1, as GPUI's `hsla`.
pub(crate) fn hsl(h: f32, s: f32, l: f32) -> Color {
    let a = s * l.min(1.0 - l);
    let part = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    };
    Color::srgb_u8(part(0.0), part(8.0), part(4.0))
}

/// The colours a project may have: the code of its cards is written in one. (dark, light)
const INKS: [(u32, u32); PROJECT_INKS] = [
    (0x78A9FF, 0x0043CE),
    (0x42BE65, 0x0E6027),
    (0xFF832B, 0x8A3800),
    (0xBE95FF, 0x6929C4),
    (0xFF7EB6, 0x9F1853),
    (0x3DDBD9, 0x005D5D),
    (0xFF8389, 0xA2191F),
    (0x82CFFF, 0x00539A),
];
pub const PROJECT_INKS: usize = 8;

/// The same colours by name, for what tells one thing from another: the parts of a list, its icons and the states of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hue {
    Blue,
    Green,
    Orange,
    Purple,
    Pink,
    Teal,
    Red,
    Cyan,
}

pub fn hue(dark: bool, h: Hue) -> Color {
    let (d, l) = INKS[h as usize];
    Color::srgb(if dark { d } else { l })
}

/// The chip a card's code is drawn as in running text. `i` is one of [`PROJECT_INKS`].
pub fn code_pill(dark: bool, i: usize) -> PillStyle {
    let (d, l) = INKS[i % PROJECT_INKS];
    let ink = Color::srgb(if dark { d } else { l });
    PillStyle::new()
        .bg(ink.alpha(if dark { 0.16 } else { 0.12 }))
        .fg(ink)
        .radius(RAD_SM)
        .pad_x(SP_1)
}

/// A line of tools drawn as a pill: its height, its sides, its text and how much of the text colour fills it (dark, light).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pill {
    pub h: f32,
    pub px: f32,
    pub txt: f32,
    pub fill: (f32, f32),
}

/// A list drawn as a card with a thin outline, in place of the rule at its left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outlined {
    pub radius: f32,
    pub pad: f32,
}

/// What a style of the chat changes (`chat_look.rs`, `Look`), in points. The default is the look of the Rune app as it was before styles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatLook {
    pub row_gap: f32,
    pub bubble_radius: f32,
    pub bubble_px: f32,
    pub bubble_py: f32,
    pub tool_pill: Option<Pill>,
    pub steps_card: Option<Outlined>,
    pub plan_card: Option<Outlined>,
    pub thumb_radius: f32,
    pub ask_radius: f32,
    pub ask_pad: f32,
    pub ask_option_radius: f32,
    pub ask_option_gap: f32,
    pub ask_key_radius: f32,
    pub composer_radius: f32,
    /// How far the box reaches past the reading column on each side.
    pub composer_out: f32,
    /// The box's own surface; none is the card of the palette.
    pub composer_fill: Option<Color>,
    /// The box's own shadow: its drop, its blur and the opacity of black.
    pub composer_shadow: Option<(f32, f32, f32)>,
}

impl Default for ChatLook {
    fn default() -> Self {
        Self {
            row_gap: TALK_GAP,
            bubble_radius: RAD_BUBBLE,
            bubble_px: SP_4,
            bubble_py: SP_3,
            tool_pill: None,
            steps_card: None,
            plan_card: None,
            thumb_radius: SP_1,
            ask_radius: RAD_LG,
            ask_pad: SP_4,
            ask_option_radius: RAD_MD,
            ask_option_gap: LINE * 2.0,
            ask_key_radius: RAD_SM,
            composer_radius: RAD_LG,
            composer_out: 0.0,
            composer_fill: None,
            composer_shadow: None,
        }
    }
}

impl KitExt for ChatLook {
    fn derive(k: &Kit) -> Self {
        Self {
            composer_fill: Some(roles(k).container_high),
            ..Self::default()
        }
    }
}

pub fn chat_look(k: &Kit) -> ChatLook {
    *k.ext::<ChatLook>()
}

/// The kit the conversation is drawn with, in the style the person picked (Settings, `chat_style`). Everything outside the chat keeps `k`. A
/// style this version does not know is the default.
pub fn chat_kit(k: &Kit, style: &str) -> Kit {
    if style != "antigravity" {
        return k.clone();
    }
    let dark = k.dark;
    // The greys are the proposal's (`Look::ANTIGRAVITY`); the light theme keeps the palette's accent and status colours (ADR 0111).
    let base = colours(dark);
    let c = |d: u32, l: u32| Color::srgb(if dark { d } else { l });
    let text = c(0xF5F5F5, 0x1A1A1A);
    let secondary = c(0x9B9B9B, 0x6B6B6B);
    let surface = c(0x202020, 0xF0F0F0);
    let mut p = Colours {
        content: c(0x161616, 0xFAFAFA),
        card: surface,
        bubble: surface,
        text,
        muted: secondary,
        subtle: secondary,
        ..base
    };
    if dark {
        (p.acc, p.green) = (Color::srgb(0x6293EA), Color::srgb(0x5EBE6F));
        (p.red, p.amber) = (Color::srgb(0xE26A60), Color::srgb(0xDCA23E));
    }
    let mut chat = painted(p, dark, *k.ext::<Moves>());
    let (quiet, selected) = if dark { (0.06, 0.10) } else { (0.05, 0.09) };
    chat.c.hover = text.alpha(quiet);
    (chat.c.surface_hover, chat.c.surface_raised_hover) = (chat.c.hover, chat.c.hover);
    chat.c.layer_03 = text.alpha(selected);
    let base = TextStyle::new(z(16.4 / 1.2), 400.0).lh(z(24.25 / 1.2));
    let medium = TextStyle {
        weight: 500.0,
        ..base
    };
    (chat.ty.ui, chat.ty.body) = (base, base);
    (chat.ty.ui_medium, chat.ty.body_medium) = (medium, medium);
    // Its buttons are pills.
    (chat.radius.xs, chat.radius.sm) = (ROW_LIST, ROW_LIST);
    (chat.radius.md, chat.radius.lg) = (ROW_LIST, ROW_LIST);
    chat.set_ext(ChatLook {
        row_gap: z(15.0),
        bubble_radius: z(22.0 / 1.2),
        bubble_px: z(22.0 / 1.2),
        bubble_py: z(12.5),
        tool_pill: Some(Pill {
            h: z(34.0 / 1.2),
            px: z(14.0 / 1.2),
            txt: z(15.3 / 1.2),
            fill: (0.06, 0.05),
        }),
        steps_card: Some(Outlined {
            radius: z(16.0 / 1.2),
            pad: z(16.0 / 1.2),
        }),
        plan_card: Some(Outlined {
            radius: z(15.0),
            pad: z(16.0 / 1.2),
        }),
        thumb_radius: z(8.0 / 1.2),
        ask_radius: z(20.0 / 1.2),
        ask_pad: z(15.0),
        ask_option_radius: z(10.0),
        ask_option_gap: z(4.0 / 1.2),
        ask_key_radius: z(7.0 / 1.2),
        composer_radius: z(20.0),
        composer_out: z(19.0 / 1.2),
        composer_fill: Some(c(0x262626, 0xFFFFFF)),
        composer_shadow: Some((z(8.0 / 1.2), z(20.0), if dark { 0.28 } else { 0.10 })),
    });
    chat
}

/// `rune-kit`'s values, all replaced by ours.
pub fn kit(dark: bool, moves: Moves) -> Kit {
    painted(colours(dark), dark, moves)
}

fn painted(p: Colours, dark: bool, moves: Moves) -> Kit {
    let a = |d: f32, l: f32| if dark { d } else { l };
    // A surface is told from another by its tone, not by a line around it.
    let border = p.ink.alpha(0.0);
    // Around what is typed in: there the line says "write here", so it keeps 3:1 with the surface (WCAG 1.4.11).
    let button_border = p.ink.alpha(a(0.40, 0.45));
    let shadow = Color::srgb(0x000000).alpha(a(0.36, 0.10));
    let fill = p.ink.alpha(a(0.10, 0.07));
    let raised = p.m3.secondary_container;
    let mut k = Kit::neutral(dark);

    let c = &mut k.c;
    (c.page, c.bg_base, c.bg_deep) = (p.content, p.content, p.chrome);
    // The third is see-through: a skeleton stands out on the sidebar as it does on the conversation.
    (c.layer_01, c.layer_02, c.layer_03) = (p.card, p.bubble, fill);
    c.layer_04 = over(p.ink.alpha(a(0.28, 0.30)), p.content);
    (c.bg_inverse, c.bg_contrast, c.bg_icon_button_contrast) = (p.text, p.acc, p.acc);
    (c.bg_button_neutral, c.bg_accent) = (raised, p.acc);
    // A flat button, as today's: no light on its upper half.
    c.submit_highlight = Color::TRANSPARENT;
    (c.submit_fg, c.submit_icon) = (p.button_ink, p.button_ink);
    (c.text_base, c.text_strong, c.std_text) = (p.text, p.text, p.text);
    (c.text_muted, c.text_weak, c.text_faint) = (p.muted, p.muted, p.subtle);
    (c.text_inverse, c.text_invert_strong) = (p.content, p.content);
    (c.text_contrast, c.text_accent) = (p.button_ink, p.acc);
    (c.icon_base, c.icon_muted, c.icon_faint) = (p.text, p.muted, p.subtle);
    (c.icon_inverse, c.icon_contrast, c.icon_accent) = (p.content, p.button_ink, p.acc);
    (c.icon_weaker, c.std_icon, c.std_icon_strong) = (p.muted, p.muted, p.text);
    c.std_icon_invert = p.content;
    // The muted one is today's `line`: the rules between the sidebar, the bar and the conversation.
    let line = p.ink.alpha(0.10);
    (c.border_base, c.border_muted, c.border_strong) = (border, line, button_border);
    (c.border_weak, c.std_border, c.border_disabled) = (border, border, border);
    (c.border_hover, c.border_active, c.border_focus) = (button_border, p.acc, p.acc);
    c.hover = p.ink.alpha(a(0.08, 0.05));
    c.pressed = p.text.alpha(a(0.16, 0.09));
    let quiet = over(fill, p.content);
    (c.surface_base, c.surface_weak, c.surface_disabled) = (quiet, quiet, quiet);
    (c.surface_raised, c.surface_raised_base, c.surface_float) = (p.card, p.card, p.text);
    (c.surface_hover, c.surface_raised_hover) = (c.hover, c.hover);
    let status = |s: Color| StateColors {
        bg: s.alpha(a(0.16, 0.12)),
        fg: s,
        border: s.alpha(a(0.40, 0.40)),
        icon: s,
    };
    (c.success, c.warning) = (status(p.green), status(p.amber));
    (c.danger, c.info) = (status(p.red), status(p.acc));

    let drop = Shadow {
        y: z(4.0),
        blur: z(20.0),
        color: shadow,
        ..Shadow::default()
    };
    k.elevation.raised = vec![drop];
    k.elevation.floating = vec![drop];
    k.elevation.overlay = vec![drop];
    k.elevation.md = vec![drop];
    k.elevation.button_neutral = vec![];
    let ring = Shadow {
        spread: LINE,
        color: button_border,
        ..Shadow::default()
    };
    k.elevation = std::mem::take(&mut k.elevation).with_input(vec![ring]);
    k.elevation.button_contrast = vec![];

    let letter = |size: f32, lead: f32, weight: f32| TextStyle::new(size, weight).lh(lead);
    let (base, medium) = (
        letter(TXT_BASE, LEAD_BASE, 400.0),
        letter(TXT_BASE, LEAD_BASE, 500.0),
    );
    (k.ty.ui, k.ty.body, k.ty.ui_compact) = (base, base, letter(TXT_BASE, LEAD_SM, 400.0));
    (k.ty.ui_medium, k.ty.body_medium) = (medium, medium);
    (k.ty.text_small, k.ty.text_small_medium) = (
        letter(TXT_MD, LEAD_MD, 400.0),
        letter(TXT_MD, LEAD_MD, 500.0),
    );
    (k.ty.small, k.ty.text_xsmall) = (
        letter(TXT_SM, LEAD_SM, 400.0),
        letter(TXT_SM, LEAD_SM, 400.0),
    );
    (k.ty.small_medium, k.ty.text_xsmall_medium) = (
        letter(TXT_SM, LEAD_SM, 500.0),
        letter(TXT_SM, LEAD_SM, 500.0),
    );
    k.ty.mono = letter(TXT_MD, LEAD_MD, 400.0).mono();

    (k.radius.xs, k.radius.sm, k.radius.md) = (RAD_SM, RAD_SM, RAD_BASE);
    (k.radius.lg, k.radius.xl) = (RAD_MD, RAD_LG);
    k.glyph = icons::glyphs();
    k.segments_fit_labels = true;

    k.motion.control = moves.fast();
    k.motion.overlay = moves.base();
    k.motion.disclosure = moves.base();
    let quick = (colour_fast().into(), colour_fast().into());
    k.motion.hover = Some(quick);

    // The ring of `elevation.md` is the outline; the popover's own border would draw it twice.
    k.metrics.popover = Some(PopoverMetrics {
        border_width: 0.0,
        ..PopoverMetrics::kit(&k)
    });

    // One size of each control, whatever size a `rune-kit` part asks for.
    let m = &mut k.metrics;
    m.button = Some(every(ButtonMetrics {
        height: ROW_LIST,
        padding_x: SP_4,
        radius: ROW_LIST / 2.0,
        icon: GLYPH,
    }));
    m.icon_button = Some(every(IconButtonMetrics {
        size: GLYPH_LG,
        radius: GLYPH_LG / 2.0,
        icon: IC_MD,
    }));
    m.switch = Some(every(SwitchMetrics {
        track_width: z(40.0),
        track_height: z(24.0),
        knob_width: z(18.0),
        knob_height: z(18.0),
        inset: z(3.0),
    }));
    m.switch_look = Some(SwitchLook {
        sheen: false,
        knob_depth: false,
        track_border: 0.0,
        track_border_off: border,
        track_border_on: border,
    });
    m.field = Some(FieldMetrics {
        height: ROW_LIST,
        large_height: ROW_MAIN,
        padding_x: SP_4,
        radius: RAD_MD,
        focus_width: 2.0,
        focus_offset: 0.0,
    });
    m.segmented = Some(SegmentedMetrics {
        height: ROW_LIST,
        padding_x: TAB_PAD,
        radius: ROW_LIST / 2.0,
        inset: TAB_GAP,
        gap: TAB_GAP,
    });
    m.segmented_look = Some(SegmentedLook {
        track_fill: p.m3.container_high,
        track_border_width: 0.0,
        track_border_color: border,
        indicator_fill: p.m3.secondary_container,
        indicator_border_width: 0.0,
        indicator_border_color: border,
        active_ink: p.m3.on_secondary_container,
        inactive_ink: p.muted,
        flat: true,
    });
    m.progress = Some(ProgressMetrics {
        height: z(4.0),
        border_width: 0.0,
        track_radius: z(2.0),
        fill_radius: z(2.0),
    });
    m.badge = Some(BadgeMetrics {
        height: z(20.0),
        padding_x: SP_2,
        radius: z(10.0),
        border_width: 0.0,
    });
    m.dialog = Some(DialogMetrics {
        radius: RAD_LG,
        padding: SP_5,
        title: Some(letter(TXT_HEAD, LEAD_HEAD, 500.0)),
        fill: Some(p.card),
        border_width: 0.0,
        border_color: Some(border),
        close_button_size: None,
    });
    m.popup_row = Some(PopupRowMetrics {
        height: ROW_LIST,
        radius: RAD_BASE,
        selected_fill: Some(p.m3.secondary_container),
    });
    m.keybind = Some(KeybindMetrics {
        height: LEAD_SM,
        padding_x: SP_1,
        radius: RAD_SM / 2.0,
        border_width: 0.0,
        border_color: border,
        label: letter(TXT_SM, LEAD_SM, 500.0),
        fill: None,
        text_color: None,
    });
    k.set_ext(moves);
    k
}

fn every<T: Copy>(m: T) -> BySize<T> {
    BySize {
        mini: m,
        small: m,
        regular: m,
        large: m,
        extra_large: m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn old(file: &str) -> Option<String> {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../moe-ui/src");
        std::fs::read_to_string(ui.join(file)).ok()
    }

    /// The number written after `before` in one of the current interface's files.
    fn written(file: &str, before: &str) -> f32 {
        let source = old(file).unwrap_or_else(|| panic!("no {file}"));
        let at = source
            .find(before)
            .unwrap_or_else(|| panic!("{file} no longer has {before}"));
        let rest = &source[at + before.len()..];
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.');
        let n = rest[..end.unwrap_or(rest.len())].trim_end_matches('.');
        n.parse()
            .unwrap_or_else(|_| panic!("{file}: no number after {before}"))
    }

    /// The table of ADR 0149: (what, the file, what is before its number there, ours in points). They go away with the old interface; until then
    /// the two must not drift apart. `--no-capture` prints it.
    const TABLE: &[(&str, &str, &str, f32)] = &[
        ("space 1", "scale.rs", "SP_1: f32 = ", SP_1),
        ("space 2", "scale.rs", "SP_2: f32 = ", SP_2),
        ("space 3", "scale.rs", "SP_3: f32 = ", SP_3),
        ("space 4", "scale.rs", "SP_4: f32 = ", SP_4),
        ("space 5", "scale.rs", "SP_5: f32 = ", SP_5),
        ("space 6", "scale.rs", "SP_6: f32 = ", SP_6),
        ("radius small", "scale.rs", "RAD_SM: f32 = ", RAD_SM),
        ("radius medium", "scale.rs", "RAD_MD: f32 = ", RAD_MD),
        ("radius large", "scale.rs", "RAD_LG: f32 = ", RAD_LG),
        ("row", "scale.rs", "ROW_LIST: f32 = ", ROW_LIST),
        ("search row", "scale.rs", "ROW_MAIN: f32 = ", ROW_MAIN),
        ("text small", "scale.rs", "TXT_SM: f32 = ", TXT_SM),
        ("text medium", "scale.rs", "TXT_MD: f32 = ", TXT_MD),
        ("text base", "scale.rs", "TXT_BASE: f32 = ", TXT_BASE),
        ("text title", "scale.rs", "TXT_TITLE: f32 = ", TXT_TITLE),
        ("text head", "scale.rs", "TXT_HEAD: f32 = ", TXT_HEAD),
        ("line small", "scale.rs", "LEAD_SM: f32 = ", LEAD_SM),
        ("line medium", "scale.rs", "LEAD_MD: f32 = ", LEAD_MD),
        ("line base", "scale.rs", "LEAD_BASE: f32 = ", LEAD_BASE),
        ("line title", "scale.rs", "LEAD_TITLE: f32 = ", LEAD_TITLE),
        ("icon slot", "scale.rs", "GLYPH_MD: f32 = ", GLYPH_MD),
        ("icon button", "scale.rs", "GLYPH_LG: f32 = ", GLYPH_LG),
        ("icon extra small", "kit.rs", "IC_XS: f32 = ", IC_XS),
        ("icon small", "kit.rs", "IC_SM: f32 = ", IC_SM),
        ("icon medium", "kit.rs", "IC_MD: f32 = ", IC_MD),
        ("switch height", "kit.rs", "SEG_H: f32 = ", SEG_H),
        ("switch segment", "kit.rs", "SEG_ICON_W: f32 = ", SEG_ICON_W),
        ("switch radius", "kit.rs", "SEG_RADIUS: f32 = ", SEG_RADIUS),
        ("bar height", "chrome.rs", "BAR_H: f32 = ", BAR_H),
        ("sidebar width", "chrome.rs", "SIDEBAR_W: f32 = ", SIDEBAR_W),
        (
            "progress chip",
            "progress_chip.rs",
            "max_w(z(",
            PROGRESS_CHIP_W,
        ),
        (
            "progress list",
            "progress_chip.rs",
            "v_flex()\n            .w(z(",
            PROGRESS_LIST_W,
        ),
        (
            "slow I/O list",
            "popovers.rs",
            "let p = Pal::of(cx);\n        v_flex()\n            .w(z(",
            SLOW_IO_W,
        ),
        (
            "tasks line",
            "tasks_chip.rs",
            "let mut line = h_flex().min_w_0().max_w(z(",
            TASKS_FULL_W,
        ),
        ("group column", "group_column.rs", "COL_W: f32 = ", GCOL_W),
        ("group tile", "group_column.rs", "TILE: f32 = ", GCOL_TILE),
        ("group gap", "group_column.rs", "TILE_GAP: f32 = ", GCOL_GAP),
        (
            "group dot",
            "group_column.rs",
            "const DOT: f32 = ",
            GCOL_DOT,
        ),
        (
            "group ring",
            "group_column.rs",
            "DOT_RING: f32 = ",
            GCOL_RING,
        ),
        (
            "bar start",
            "chrome.rs",
            if cfg!(target_os = "macos") {
                "target_os = \"macos\")]\n        let left_pad = "
            } else {
                "not(target_os = \"macos\"))]\n        let left_pad = "
            },
            BAR_LEFT,
        ),
        (
            "bar gap",
            "chrome.rs",
            "\"tb-left\".into()).flex_none().h_full().gap(z(",
            BAR_GAP,
        ),
        (
            "bar project",
            "chrome.rs",
            "\"tb-project\".into()).min_w_0().max_w(z(",
            BAR_PROJECT_W,
        ),
        (
            "title field",
            "chrome.rs",
            "= if m.renaming {\n            div().w(z(",
            RENAME_W,
        ),
        (
            "row gap",
            "sidebar_measures.rs",
            "ITEM_GAP: f32 = ",
            ROW_GAP,
        ),
        (
            "row radius",
            "sidebar_measures.rs",
            "ITEM_RADIUS: f32 = ",
            RAD_ROW,
        ),
        (
            "project icon",
            "sidebar_measures.rs",
            "PROJECT_ICON: f32 = ",
            PROJECT_ICON,
        ),
        (
            "section",
            "sidebar_measures.rs",
            "SECTION_H: f32 = ",
            SECTION_H,
        ),
        ("agent row", "sidebar.rs", "AGENT_ROW_H: f32 = ", ROW_AGENT),
        (
            "agent start",
            "sidebar.rs",
            "self.session_row(reads, w, ",
            PAD_AGENT,
        ),
        (
            "session start",
            "sidebar.rs",
            "self.session_row(reads, s, if b == NO_BRANCH && main { ",
            PAD_SESSION,
        ),
        (
            "more start",
            "sidebar.rs",
            "\"agents-more\", cid))\n                            .w_full()\n                            .h(z(ROW_H))\n                            .pl(z(",
            PAD_MORE,
        ),
        ("caret", "sidebar.rs", "ph!(\"caret-down\") }, ", IC_CARET),
        (
            "chat icon",
            "sidebar.rs",
            "icon(ph!(\"chat-circle\"), ",
            CHAT_ICON,
        ),
        (
            "mark start",
            "sidebar.rs",
            "div().absolute().left(z(",
            MARK_LEFT,
        ),
        (
            "selected check",
            "sidebar.rs",
            "icon(ph!(\"check\"), ",
            PICK_CHECK,
        ),
        ("mark width", "sidebar.rs", "bottom(z(SP_2)).w(z(", MARK_W),
        (
            "footer row",
            "sidebar_footer.rs",
            "FOOTER_ROW_H: f32 = ",
            FOOTER_ROW_H,
        ),
        ("avatar", "sidebar_footer.rs", "AVATAR: f32 = ", AVATAR),
        (
            "reset icon",
            "sidebar.rs",
            "icon(ph!(\"clock\"), ",
            RESET_ICON,
        ),
        (
            "avatar radius",
            "sidebar_footer.rs",
            "AVATAR_RADIUS: f32 = ",
            AVATAR_RADIUS,
        ),
        (
            "avatar letters",
            "sidebar_footer.rs",
            "AVATAR_TEXT: f32 = ",
            AVATAR_TEXT,
        ),
        (
            "project dialog",
            "dialogs.rs",
            ".title(t_title.clone())\n            .w(z(",
            DIALOG_PROJECT_W,
        ),
        ("session menu", "chrome.rs", "menu.min_w(z(", MENU_SESSION_W),
        ("new menu", "sidebar_top.rs", "menu.min_w(z(", MENU_NEW_W),
        ("notice width", "toast.rs", "TOAST_W: f32 = ", TOAST_W),
        (
            "notice bottom",
            "toast.rs",
            ".right(z(SP_4)).bottom(z(",
            TOAST_BOTTOM,
        ),
        (
            "notice detail",
            "toast.rs",
            ".pl(z(SP_2) + z(",
            TOAST_INDENT - SP_2,
        ),
        (
            "talk top",
            "chat.rs",
            "-> f32 {\n    if first {\n        ",
            TALK_TOP,
        ),
        (
            "find bar",
            "chat.rs",
            ".right(z(SP_4))\n                .w(z(",
            FIND_W,
        ),
        ("bubble", "chat_look.rs", "USER_MAX_W: f32 = ", BUBBLE_W),
        (
            "command",
            "tools.rs",
            "div().w_full().min_w_0().max_h(z(",
            INPUT_H,
        ),
        ("output", "tools.rs", "t.id), ", OUTPUT_H),
        ("subagent", "tools.rs", ".max_h(z(", STEPS_H),
        ("thought", "items.rs", ".max_h(z(", THOUGHT_H),
        ("picture", "iobox.rs", "IMAGE_MAX_H: f32 = ", IMAGE_H),
        ("strip", "iobox.rs", "STRIP_H: f32 = ", STRIP_H),
        (
            "no picture, wide",
            "iobox.rs",
            "PLACEHOLDER_W: f32 = ",
            PICTURE_W,
        ),
        (
            "no picture, high",
            "iobox.rs",
            "PLACEHOLDER_H: f32 = ",
            PICTURE_H,
        ),
        ("drawing", "items.rs", "svg_view(svg, ", DRAWING_H),
        ("chart", "artifacts.rs", "div().w_full().h(z(", CHART_H),
        ("thumb", "chat_look.rs", "THUMB_MAX_W: f32 = ", THUMB_W),
        ("file", "present.rs", ".max_w(z(", FILE_W),
        ("artifact", "artifacts.rs", ".w(z(", ARTIFACT_W),
        (
            "artifact drawing",
            "artifacts.rs",
            "svg_view(&a.content, ",
            ARTIFACT_DRAWING_H,
        ),
        ("file icon", "present.rs", ".size(z(", FILE_ICON),
        (
            "plan bar",
            "items.rs",
            "\"plan-track\".into()).relative().overflow_hidden().w(z(",
            PLAN_W,
        ),
        ("design", "design_chip.rs", ".size(z(", DESIGN_ICON),
        ("members", "group_view.rs", "MEMBERS_W: f32 = ", MEMBERS_W),
        ("create column", "create.rs", ".max_w(z(", CREATE_W),
        (
            "quote face",
            "group_view.rs",
            "QUOTE_FACE: f32 = ",
            QUOTE_FACE,
        ),
        (
            "whole step",
            "iobox.rs",
            "open_dialog(window, cx, title, ",
            WHOLE_W,
        ),
        (
            "whole step, high",
            "iobox.rs",
            "format!(\"io-dlg-{k}-{n}\"), ",
            WHOLE_H,
        ),
        ("queue place", "tasks_chip.rs", "SQ: f32 = ", SQUARE),
        ("run icon", "task_card.rs", "const IC: f32 = ", GLYPH),
        ("lane", "board_view.rs", "d.flex_1().min_w(z(", LANE_W),
        (
            "paused",
            "board_view.rs",
            "PAUSED_STRIP_W: f32 = ",
            PAUSED_W,
        ),
        (
            "dragged card",
            "board.rs",
            "v_flex()\n            .w(z(",
            DRAG_W,
        ),
    ];

    #[test]
    fn the_chat_style_has_the_numbers_of_the_current_interface() {
        let Some(look) = old("chat_look.rs") else {
            return;
        };
        for said in [
            "row_gap: 15.,",
            "txt: 16.4 / 1.2,",
            "lead: 24.25 / 1.2,",
            "bubble_radius: 22. / 1.2,",
            "bubble_px: 22. / 1.2,",
            "bubble_py: 12.5,",
            "tool_pill: Some(Pill { h: 34. / 1.2, px: 14. / 1.2, txt: 15.3 / 1.2, fill: (0.06, 0.05) }),",
            "steps_card: Some(Card { radius: 16. / 1.2, pad: 16. / 1.2 }),",
            "plan_card: Some(Card { radius: 15., pad: 16. / 1.2 }),",
            "thumb_radius: 8. / 1.2,",
            "ask_radius: 20. / 1.2,",
            "ask_pad: 15.,",
            "ask_option_radius: 10.,",
            "ask_option_gap: 4. / 1.2,",
            "ask_key_radius: 7. / 1.2,",
            "composer_radius: 20.,",
            "composer_out: 19. / 1.2,",
            "Shadow { y: 8. / 1.2, blur: 20., alpha: (0.28, 0.10) }",
            "Tones { bg: 0x161616, surface: 0x202020, raised: 0x262626, text: 0xF5F5F5, secondary: 0x9B9B9B, status: Some([0x6293EA, 0x5EBE6F, 0xE26A60, 0xDCA23E]), quiet: 0.06, selected: 0.10 }",
            "Tones { bg: 0xFAFAFA, surface: 0xF0F0F0, raised: 0xFFFFFF, text: 0x1A1A1A, secondary: 0x6B6B6B, status: None, quiet: 0.05, selected: 0.09 }",
        ] {
            assert!(look.contains(said), "chat_look.rs no longer has {said}");
        }
        for dark in [false, true] {
            let k = kit(dark, Moves::default());
            assert_eq!(chat_kit(&k, "claude").c.bg_base, k.c.bg_base);
            assert_eq!(chat_look(&chat_kit(&k, "experimental")), chat_look(&k));
            let chat = chat_kit(&k, "antigravity");
            for surface in [
                chat.c.bg_base,
                chat.c.layer_02,
                chat_look(&chat).composer_fill.unwrap(),
            ] {
                for ink in [chat.c.text_base, chat.c.text_muted] {
                    assert!(contrast(ink, surface) >= 4.5, "dark {dark}");
                }
            }
        }
    }

    #[test]
    fn the_dot_breathes_as_the_current_one() {
        let Some(list) = old("sidebar_list.rs") else {
            return;
        };
        for said in [
            "Duration::from_millis(1000)",
            "pulsating_between(0.4, 1.)",
            "with_steps(8)",
        ] {
            assert!(list.contains(said), "sidebar_list.rs no longer has {said}");
        }
        for (at, value) in PULSE {
            let t = (at * std::f32::consts::TAU).sin();
            let breath = (t * t * t + t) / 2.0;
            let theirs = 0.4 + 0.6 * (breath + 1.0) / 2.0;
            assert!(
                (theirs - value).abs() < 0.001,
                "{at}: {theirs}, not {value}"
            );
        }
    }

    #[test]
    fn the_projects_initial_has_the_hues_of_the_current_interface() {
        for (file, tuple) in [
            ("sidebar_measures.rs", "if dark { 0.16 } else { 0.09 }"),
            (
                "sidebar_list.rs",
                "[0.02, 0.08, 0.13, 0.33, 0.52, 0.6, 0.75, 0.9]",
            ),
            (
                "sidebar_list.rs",
                "hsla(hue, 0.55, if p.dark { 0.45 } else { 0.55 }, 1.)",
            ),
        ] {
            let Some(source) = old(file) else { return };
            assert!(source.contains(tuple), "{file} no longer has {tuple}");
        }
        assert_eq!(hsl(0.0, 1.0, 0.5), Color::srgb(0xFF0000));
        assert_eq!(hsl(1.0 / 3.0, 1.0, 0.5), Color::srgb(0x00FF00));
    }

    /// WCAG's contrast between two solid colours.
    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (a.luminance(), b.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn a_cards_code_is_readable_on_its_chip_in_every_project_colour() {
        for dark in [false, true] {
            let k = kit(dark, Moves::default());
            // The conversation, and a person's bubble in it.
            for surface in [k.c.bg_base, k.c.layer_02] {
                for i in 0..PROJECT_INKS {
                    let pill = code_pill(dark, i);
                    let (ink, chip) = (pill.fg.unwrap(), over(pill.bg.unwrap(), surface));
                    let is = contrast(ink, chip);
                    assert!(is >= 4.5, "dark {dark}, colour {i}: {is}");
                }
            }
        }
    }

    #[test]
    fn words_a_buttons_edge_and_the_idle_dot_stand_out_in_both_themes() {
        for dark in [false, true] {
            let k = kit(dark, Moves::default());
            for surface in [k.c.bg_base, k.c.bg_deep, k.c.layer_01] {
                for ink in [
                    k.c.text_base,
                    k.c.text_muted,
                    k.c.text_faint,
                    k.c.text_accent,
                    k.c.danger.fg,
                    k.c.warning.fg,
                    k.c.success.fg,
                ] {
                    assert!(contrast(ink, surface) >= 4.5, "dark {dark}: {ink:?}");
                }
            }
            for surface in [k.c.bg_base, k.c.bg_deep] {
                let edge = over(k.c.border_strong, surface);
                assert!(contrast(edge, surface) >= 3.0, "dark {dark}: the edge");
                assert!(contrast(k.c.icon_muted, surface) >= 3.0, "the idle dot");
                let bar = over(k.c.layer_03, surface);
                assert!(contrast(bar, surface) >= 1.1, "dark {dark}: the skeleton");
            }
            assert!(contrast(k.c.text_base, k.c.bg_button_neutral) >= 4.5);
            assert!(contrast(k.c.submit_fg, k.c.bg_accent) >= 4.5);
            let m = roles(&k);
            for (ink, surface) in [
                (m.on_primary_container, m.primary_container),
                (m.on_secondary_container, m.secondary_container),
                (m.on_tertiary_container, m.tertiary_container),
                (k.c.text_muted, m.container_highest),
                (k.c.text_base, m.secondary_container),
            ] {
                assert!(contrast(ink, surface) >= 4.5, "dark {dark}: {ink:?}");
            }
        }
    }
}
