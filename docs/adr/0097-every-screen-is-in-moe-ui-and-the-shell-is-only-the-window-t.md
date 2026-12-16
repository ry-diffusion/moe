# Every screen is in moe-ui and the shell is only the window, the platform and the actions (amends ADR 0050)

Status: accepted
Date: 2026-12-16
Card: #691

## Context

ADR 0050 split `moe-ui` from the shell and listed the screens that still read `Moe` as work for card #355. Cards #680 to #708 moved them one by one (composer, approval cards, sidebar, Settings, inspector, panels and dock, board, Design, bands, title bar, progress chip, popovers). What stayed in `crates/moe` was the frame itself (`impl Render for Moe`: the title bar, sidebar, chat, panes, bands, composer, inspector, toasts and splash put together), the toast stack, the splash, the rewind and edit-project dialogs, the card badge, and wrappers that only called a screen. A remote client (the native WebSocket one of ADR 0087 and the wasm one of #548) could draw each screen but not the window, so it would have had to copy the frame.

## Decision

Every screen, and the frame that composes them, is `impl Ui` in `moe-ui`. `Ui::frame` draws the whole window from `ShellReads` and `ShellActions` (and binds the window's key actions, now `moe_ui::actions`); `Ui::toast_stack`, `Ui::splash`, `moe_ui::dialogs` (rewind, edit project) and `card_badge::badge_element` draw what the shell drew. `ShellActions::begin_frame` is the one hook for what a frame needs before it draws and is not drawing (exits, placeholder, card titles, textures). The shell is the native window: its `Render for Moe` is the render guard plus `Ui::frame(self, window, cx)`; what it still draws is the native Settings rows (the listener and pairing, the push topic, the remote client: ADR 0077), the tray, and the body of tests. The shell reads the Host and implements the two traits; it holds no layout. A frame test in `crates/moe-ui/tests/frame_fake.rs` draws the whole window, light and dark, from a fake shell with no `moe` crate, which is what a remote client does; time comes through `crate::time` (web-time), never `std::time::Instant::now`.

## Options considered

Keep the frame in the shell and give the remote client its own copy: two frames drift, and every new screen is composed twice. Put the frame behind a single `ShellFrame` trait method: one more indirection with no gain, since `Ui::frame` already takes the two traits every other screen takes. Move the native Settings rows too: they call the listener, the Keychain and the push topic, which a browser cannot, so they stay behind `settings_native_item`.

## Consequences

A new screen is added once, in `moe-ui`, and appears in the desktop and in a remote client. The shell's `view/` keeps only what reads the Host to fill a screen's plain data (`title_bar_data`, `composer_props`, the menus' state) and the tests that need a whole `Moe`. A change to the frame's layout is checked by `characterization/frame_691.rs` (bounds per state in light and dark) and by the fake-shell test. The shell traits grew by one block of about thirty methods for the frame; a client implements them over what its transport carries. Menus built with the system's popup (the session and project menus) and the dialog that hosts Settings are still opened by the shell.
