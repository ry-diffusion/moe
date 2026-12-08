//! Unix process handling for plugin children. shortcut: the group logic is moe-acp's (the single source);
//! do not re-implement kill/group here.

use std::process::Command;

pub use moe_acp::ProcessGroup;

/// Puts the child in its own process group so [`ProcessGroup::kill_tree`] reaches its grandchildren.
pub fn configure_command(cmd: &mut Command) {
    moe_acp::configure_child(cmd, true);
}

#[cfg(test)]
pub fn link_dir(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}
