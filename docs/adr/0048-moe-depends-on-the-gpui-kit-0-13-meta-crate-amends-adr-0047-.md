# Moe depends on the gpui-kit 0.13 meta-crate (amends ADR 0047 point 1 and 4)

Status: accepted
Date: 2026-12-08
Card: #337

## Context

ADR 0047 kept gpui-pre, gpui-component and gpui-kit-assets pinned separately to avoid import churn and asked for approval of that deviation from card #322. The user approved moving to the whole kit (card #337), so one version bump moves the stack and gpui-base, AccessKit and test support come from the same place. Cargo.lock grew by about 64 packages: AccessKit, Wayland/X11 (kit default features, not built on macOS) and the optional gpui-fast family (locked but not compiled while the feature is off).

## Decision

Amends ADR 0047 (left unedited). Points 2 and 3 of 0047 (Rust 1.100, headless tests) stand. Point 1 changes and the open point 4 is closed by the user's explicit approval ("pode migrar pro gpui-kit inteiro agora"): the workspace Cargo.toml has one pin, `gpui = { package = "gpui-kit", version = "=0.13.0", features = ["syntect"] }`. Cargo renames the kit to `gpui`, because gpui-kit re-exports gpui at its root, so every `use gpui::...` keeps compiling. gpui-component is reached as `gpui::component`, the kit assets as `gpui::assets`, and the platform as `gpui::application()`; those paths were rewritten mechanically in one commit. No direct gpui-pre, gpui-pre-platform, gpui-component or gpui-kit-assets pin remains. Default kit features stay on (gpui-pre backend with font-kit and runtime_shaders, component, assets, x11/web-threads for portability); gpui-fast stays off; test-support is enabled only as a moe dev-dependency feature.

## Options considered

Keep the separate pins (0047): no churn but two version sets to bump. A `pub use` shim per crate root: needs `use crate::gpui` in every file, more churn than a Cargo rename. default-features = false: smaller lock, but loses x11/web portability for no gain on macOS. Chosen: Cargo rename plus one mechanical `gpui_component::` to `gpui::component::` rewrite.

## Consequences

Bumping the stack is one edit to the gpui-kit pin. `use gpui::component::...` is the path for components; tracing filters keep using the real crate name gpui_component. Reverting the two commits of card #337 restores 0047's layout. gpui-base is now available (the #311/#315 morph wrapper around Dialog is the candidate it could replace); not adopted in this card.
