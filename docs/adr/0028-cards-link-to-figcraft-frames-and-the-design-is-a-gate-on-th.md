# Cards link to FigCraft frames, and the design is a gate on the work

Status: accepted
Date: 2026-12-02
Card: #111

## Context

The Design tab (ADRs 0025/0026) shows FigCraft frames, but nothing ties a card to the screen it implements. Agents build UI from prose, reviewers can't check it against the design, and design changes after work starts go unnoticed. FigCraft exposes design_context, code-connect mappings, compare_design, comments and a ready-for-dev status through its MCP/control socket.

## Decision

Add a card↔frame link table in the board's SQLite (card, doc path, frame id, frame name, revision seen when linked). board_add accepts design refs, and the Design tab and lightbox can link a frame to a card. A worker's brief gets the linked frames' design_context and code-connect mappings. The reviewer runs compare_design on each linked frame, and a match puts a "checked against the design" badge on the card. FigCraft comments on linked frames become card notes, and agent replies are signed as the agent. A frame marked ready-for-dev proposes an inbox card. When a linked frame's revision moves past the one seen at link time while the card is in building or later, the card shows "design changed" with a compare action. All FigCraft I/O goes through moe-figcraft's control socket, off the UI thread. The token is never copied, logged or stored (ADR 0026).

## Options considered

Design refs as free text in the card spec: no checking, no change detection. Copy screenshots into the card: stale at once and heavy. Poll FigCraft per card: wasteful; use one events/revision watch per open document instead.

## Consequences

The board schema gains a table, with a migration. Briefs and reviews depend on FigCraft being reachable; without it they say so and carry on, never blocking. Comments flow both ways, so tests must use scratch documents only. The ready-for-dev → card step can create noise; it proposes cards in the inbox and never starts workers by itself.
