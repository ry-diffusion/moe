#![allow(clippy::doc_markdown)] // "FigCraft" is a product name, not code
//! FigCraft behind Moe's Design tab (ADR 0026): a client of the running app's control socket
//! (newline-delimited JSON on 127.0.0.1, token from the app's own file) and, with no app, of
//! `figcraft-cli` headless. Plain std: no GPUI, so its tests run without a window.

mod client;
mod discover;
mod layers;
#[cfg(feature = "native")]
pub mod native;
mod platform;
mod proto;
mod source;
mod zoom;

pub use client::Client;
pub use discover::{Found, Token, control_dir, control_pids, discover, start_app};
pub use layers::{Layer, facts, fractions, hit, parse_layers, to_page};
pub use proto::{Error, parse_reply, request_line};
pub use zoom::{ZOOM_MAX_REAL, clamp_pan, clamp_zoom, to_view, zoom_at};
pub use source::{Comment, Reply, ReadyFrame, DocInfo, Frame, Outline, Page, Source, cache_key, find_figcraft_file};

pub type Result<T, E = Error> = std::result::Result<T, E>;
