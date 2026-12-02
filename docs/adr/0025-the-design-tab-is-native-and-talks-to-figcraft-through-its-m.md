# The Design tab is native and talks to FigCraft through its MCP; FigCraft is not embedded

Status: superseded by [ADR 0026](0026-the-design-tab-keeps-a-direct-connection-to-figcraft-s-contr.md)
Date: 2026-12-02
Card: #103

## Context

The user wants designs to be part of plans: a Design tab in Moe, design references that agents build from, and a design check that adds trust before a card is accepted. FigCraft is open source (MIT or Apache-2.0), written in Rust with egui. It ships `figcraft-cli mcp`, which either attaches to the running app (`--attach <control port>`, 9230 by default) or runs headless on a file. Its tools include screenshot (PNG), inspect_document, design_context, compare_design, export and render, plus wait_for_changes, which only emits comment events today. Moe already has a one-shot stdio MCP client (moe-plugins/src/mcp.rs).

## Decision

Moe gets a native dock pane, Design, under Moe > Design. It reaches FigCraft only through `figcraft-cli mcp`: attached when the app is running, headless on a `.figcraft` file in the project otherwise. Calls run off the UI thread, and their results are cached per document and frame. Screenshots are drawn as images; refresh happens on tab focus, by hand, and on a slow poll while the tab is visible. The binary is looked up on PATH and in ~/.local/bin. Without FigCraft, the tab says how to get it and nothing else in Moe changes. Linking design frames to cards, briefs and reviews (the trust layer) is decided in its own ADR.

## Options considered

A wasm plugin with a new image node in the WIT (the first proposal) was rejected: plugins can't reach the board, worker briefs or reviews, and those are where design references matter. Embedding FigCraft's crates was rejected: it would put a second UI toolkit (egui) inside gpui, add a large dependency tree and couple Moe to FigCraft's internals. A fork was rejected for the maintenance cost.

## Consequences

Moe depends on FigCraft's MCP tool names and shapes. Errors and missing tools show in the tab instead of failing silently, and the one-shot client needs a variant that returns image content. With no document events, the view can be up to a poll interval stale. Headless mode lets workers and gates use designs committed in the repo without the app open.
