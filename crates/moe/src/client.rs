//! The in-process hub and its client (ADR 0049, phase 1.3). The code lives in `moe-host` since the Host moved to its own
//! thread (card #502): the actor serves the hub there. This path stays for the shell.

pub use moe_host::hub::*;
