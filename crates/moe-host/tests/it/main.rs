//! The integration tests of moe-host as one test binary (card #820, ADR 0118): each file was its own binary that linked the
//! whole crate (~60 MB each), so every test build linked dozens of them. The files left in tests/ are in nextest's run-alone
//! group, read outside the crate or re-run their own binary by name (`ports_607`), so the test cache (ADR 0117) can still keep this binary.
mod actor;
mod autopilot_533;
mod autopilot_tick_533;
mod bots_616;
mod bots_restart_616;
mod card_codes_1123;
mod daemon_hub_488;
mod deliver_512;
mod done_effects_562;
mod effects_563;
mod file_blob_727;
mod headless_writes_634;
mod move_exec_559;
mod no_gpui;
mod orchestra_511;
mod participants_647;
mod permission_537;
mod persist_536;
mod present_files_699;
mod queue_737;
mod reattach_565;
mod restart_557;
mod send_message_560;
mod spawn_533;
mod spawn_551;
mod spawn_745;
mod stage2_1124;
mod starter_624;
mod stop_lane_615;
mod stop_signal_671;
mod test_db;
mod turn_534;
mod turn_wait_650;
mod watchers_571;
mod watches_535;
