//! The wire contract between a Moe daemon and its clients (ADR 0049, section 3; typed by ADR 0058).
//!
//! No I/O and no async: only data types, their serde shape and a few pure helpers, so the
//! crate builds for native and `wasm32-unknown-unknown`. The wire encoding is `MessagePack` with named fields in binary WebSocket frames (ADR 0063, module [`wire`]); the golden fixtures under
//! `tests/golden/v1/` are JSON renderings of the same serde types, and `tests/golden/v1-msgpack/` holds the bytes.
//!
//! * Handshake: [`HelloFrame`] from the client, [`WelcomeFrame`] from the daemon.
//! * Client to daemon: [`CommandFrame`] `{v, id, type, data}` carrying a [`Command`].
//! * Daemon to client: [`Envelope`] `{v, seq, ts, type, data}` carrying an [`Event`]. The answer to a command is
//!   `Event::Reply` with a typed [`Reply`]; a refusal is `Event::Error` with a [`ProtoError`]. No public type holds a
//!   `serde_json::Value`: `tests/it/typed.rs` keeps it that way.
//!
//! Compatibility rules (the golden fixtures under `tests/golden/v1/` make a change visible in
//! review): new optional fields and new event or command kinds are additive and do not bump
//! [`PROTOCOL`]; clients ignore unknown fields and decode unknown event kinds as
//! [`Event::Unknown`]. Renaming or removing anything, or changing a field's meaning, is a
//! breaking change: bump the major and add a `golden/v2` set.
//!
//! The session and board commands mirror the sessions MCP tools (`moe_mcp::tools()`) so one
//! handler can serve both transports; `tests/it/mcp_sync.rs` keeps them in step.

mod board;
mod code_map;
mod command;
mod envelope;
mod error;
mod event;
pub mod lanes;
mod model;
mod moving;
pub mod client;
#[cfg(not(target_arch = "wasm32"))]
pub mod forward;
pub mod exec;
pub mod mux;
pub mod pair;
mod panels;
mod devices;
mod machines;
mod group;
mod prefs;
mod read_model;
mod reply;
pub mod rows;
mod settings;
mod talk;
mod version;
pub mod wire;

pub use board::*;
pub use code_map::*;
pub use command::{Command, ViewAct, ViewShape};
pub use envelope::{CommandFrame, Envelope};
pub use error::{ErrorCode, ProtoError, Reason, RequestId};
pub use devices::*;
pub use machines::*;
pub use moving::*;
pub use group::*;
pub use event::{Event, NoticeLevel};
pub use panels::*;
pub use prefs::*;
pub use reply::*;
pub use talk::*;
pub use settings::{CouncilPick, SettingsValues};
pub use read_model::{IdleCompactState, ModelOpt, QueuedRead, SessionRead, SessionsRead};
pub use model::{Answers, Choice, Blocker, CardView, FrameRef, PersonaRef, Delivery, ImageRef, Lane, Now, PlanStatus, PlanStep, Remember, CodeAt, HubMark, SessionInfo, SessionPlace, SessionStatus};
pub use version::{ClientKind, Hello, HelloFrame, PROTOCOL, ProtoVersion, Welcome, WelcomeFrame};

// The moe-core types the protocol carries, so a client depends on one crate for the contract.
pub use moe_core::consequences::Report as Consequences;
pub use moe_core::{Item, Permission, Usage};
pub use moe_core::permrules::{PermRule, Verdict};
pub use moe_core::sidebar_layout::{LayoutOp, SidebarLayout, Slot};
