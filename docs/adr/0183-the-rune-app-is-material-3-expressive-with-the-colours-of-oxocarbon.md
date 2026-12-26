# 0183. The Rune app is Material 3 Expressive, with the colours of Oxocarbon

Status: accepted (2026-12-26). Replaces the look of 0135 item 4 (the measures of the current interface). Keeps 0178 (Oxocarbon).

## Context

The new app had copied the measures of the old one, so that nobody had to learn it again. The person who uses it asked for the whole interface in Material 3 Expressive: its shapes, its lists, its movement and the way its apps are organised, on the computer and on the phone.

## Decision

- **Measures** come from the token files of androidx (`ShapeTokens`, `ListTokens`, `ButtonSmallTokens`, `SegmentedMenuTokens`, `NavigationBarTokens`, `DialogTokens`, `TypeScaleTokens`; Apache 2.0) and, for what is drawn on a desktop, from `m3-svelte` (Apache 2.0). They are in `crates/moe-kit/src/values.rs` and nowhere else.
- **Colours** are the roles of Material filled with Oxocarbon (`Roles`): a surface is told from another by its tone, not by a line. A line stays only around what is typed in, where it is the only thing that says "write here" (3:1). Every ink on every surface is held to 4.5:1 by a test, in both themes.
- **Shapes**: buttons and rows are full and get squarer while pressed; lists are segmented, with large corners at their ends and 2 points between two lines; the page is a sheet with corners of 28 over the window's own colour.
- **Movement** is the "expressive" scheme: what moves bounces (damping 0.6 and 0.8), what changes colour does not. With Reduce Motion nothing travels.
- **The loader** goes through the seven shapes of `LoadingIndicator`. The steps between two shapes are made once and shown in turn, so it costs no layout.
- The tests that compared the measures with the old interface are gone. The old interface itself does not change.

## Options

- Material only in the movement: what was decided hours before, and taken back by the person.
- Dynamic colour from the wallpaper: the app has a palette the person chose.

## Consequences

The old look is not a reference any more: a difference from it is no defect. A new part starts from the androidx token of the same name.
