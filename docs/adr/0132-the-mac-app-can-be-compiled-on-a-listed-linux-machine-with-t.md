# The Mac app can be compiled on a listed Linux machine with the macOS SDK, and is assembled here; the local build stays the default

Status: accepted
Date: 2026-12-23
Card: #1086

## Context

This Mac is short of CPU and memory while a Linux machine sits idle. Building for macOS needs Apple's SDK. Moe does not ship or copy it; whoever puts it on a host is responsible for checking Apple's terms. ADR 0124 runs tasks remotely but brings no files back.

## Decision

1. `MOE_BUILD_HOST=<name> ./bundle.sh` (task bundle-remote) compiles on that machine and does actool, codesign and the bundle here. Without the variable nothing changes; Autopilot keeps building locally. 2. The name is looked up in the user's task-hosts.toml (ADR 0124); no address enters the repository. 3. The SDK is put on the host by hand, in ~/.local/share/moe-macos-sdk, never in the repository and never by Moe. 4. The toolchain is Debian's clang-19 (17 or newer: the SDK headers need it) with the ld64.lld and llvm-ar rustup ships. 5. gpui-pre-apple's build script is gated on the compiling machine, so the script builds with a patched copy on the host, and stops if the lines it removes change.

## Options considered

OSXCross: builds cctools and ld64 for what clang and lld already do. A vendored gpui-pre-apple in the repository: would change every build for one opt-in path. run_task with `on`: nothing comes back but the output. A second Mac: there is none.

## Consequences

Rust compiles off this Mac. The SDK on the host must be copied again after an Xcode update if headers matter. A gpui upgrade may need the patch updated. The host needs tens of GB for its target. Measured on 2026-12-23 (debug, the Mac under load 24 to 65, one run each): cold 8m56s remote against 8m19s local; one file changed in moe-host, 1m58s against 1m30s. The gain is CPU freed here, not wall time, so the local build stays the default. Rollback: unset the variable; delete ~/.cache/moe/mac-cross and the SDK on the host.
