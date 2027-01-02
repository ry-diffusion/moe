//! The integration tests of moe-daemon as one test binary (card #820, ADR 0118): each file was its own binary that linked the
//! whole crate (~60 MB each), so every test build linked dozens of them. The files left in tests/ are in nextest's run-alone
//! group, read outside the crate or re-run their own binary by name (`ports_607`), so the test cache (ADR 0117) can still keep this binary.
mod central_1378;
mod browser_543;
mod devbox_605;
#[cfg(unix)]
mod design_1312;
mod design_1585;
#[cfg(unix)]
mod devices_1224;
#[cfg(unix)]
mod exec_1385;
mod links_1293;
#[cfg(unix)]
mod machines_1224;
mod headless_564;
mod linux_service;
#[cfg(unix)]
mod local_1133;
mod mcp_561;
mod moves_1610;
mod no_gpui;
mod pair_listener;
mod remote_546;
mod secrets;
mod streams_606;
mod term_608;
mod token_store_542;
mod web_723;
mod writes_634;
mod ws;
mod ws_client_604;
