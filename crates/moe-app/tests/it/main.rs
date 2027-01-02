//! The integration tests of moe-app as one test binary (ADR 0118, MOE-1214): a new file goes here, with its `mod` line. Only `mod` lines in this
//! file: that is what lets scripts/test-cache.py run again only the modules that changed.
#[cfg(unix)]
mod actions;
#[cfg(unix)]
mod common;
#[cfg(unix)]
mod desk;
#[cfg(unix)]
mod local_channel;
#[cfg(unix)]
mod moving;
#[cfg(unix)]
mod owner;
mod real_host;
#[cfg(unix)]
mod settings;
mod slow_server;
