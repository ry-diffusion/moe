//! Moe's views and view state (ADR 0049 section 2, amended by ADR 0050).
//!
//! Depends only on `gpui`, `moe-proto`, `moe-core`, `moe-i18n` (and `serde`): it must compile for
//! `wasm32-unknown-unknown`. Anything the browser cannot do goes through [`platform::Platform`].
//! Every screen, and the frame that composes them (`Ui::frame`), lives here (ADR 0097); the shell reads the Host through `shell::ShellReads` and
//! acts through `shell::ShellActions`.

pub mod actions;
pub mod ask;
pub mod frame;
pub mod regions;
pub mod bands;
pub mod sidebar;
pub mod sidebar_list;
pub mod sidebar_measures;
pub mod sidebar_footer;
pub mod sidebar_tabs;
pub mod sidebar_top;
pub mod card_badge;
pub mod chrome;
pub mod session_index;
pub mod settings;
pub mod sidebar_recent;
pub mod composer;
pub mod context_ring;
pub mod menu;
pub mod perf;
pub mod popovers;
pub mod progress_chip;
pub mod create;
pub mod design;
pub mod dialogs;
pub mod design_chip;
pub mod design_ref;
pub mod time;
pub mod exit;
pub mod file_chip;
pub mod present;
pub use moe_core::group_chat;
pub mod group_column;
pub mod group_view;
pub mod kit;
pub mod mirror;
pub mod artifacts;
pub mod avatar;
pub mod browser;
pub mod blast;
pub mod board;
pub mod board_view;
pub mod autopilot_dialog;
pub mod board_plain;
pub mod changes;
pub use moe_core::diff;
pub mod dock;
pub mod chat;
pub mod chat_look;
pub mod avatar_art;
pub mod avatar_stage;
pub mod inspector;
pub mod iobox;
pub mod items;
pub mod last_view;
pub mod lightbox;
pub mod markdown;
pub mod mention;
pub mod morph;
pub mod motion;
pub mod nav;
pub mod platform;
pub mod plugin;
pub mod read_cache;
pub mod reveal;
pub mod shell;
pub mod scale;
pub mod search;
pub mod shimmer;
pub mod side;
pub mod slash;
pub mod slow;
pub mod spinner;
pub mod splash;
/// Card #816: the offscreen render of a view to a PNG (tests and the `moe-snapshot` tool only).
#[cfg(all(any(test, feature = "snapshot"), any(target_os = "macos", target_os = "linux")))]
pub mod snapshot;
pub mod status;
pub use moe_core::suggest;
pub mod task_card;
pub mod taskmgr;
pub mod tasks_chip;
pub mod tasks;
pub mod terminal;
pub mod tab;
pub mod theme;
pub mod tiles;
pub mod link_chip;
pub mod owner;
pub mod toast;
pub mod tools;
pub mod ui;
pub mod welcome;

pub use moe_core::{ansi, text};

pub use ui::Ui;
