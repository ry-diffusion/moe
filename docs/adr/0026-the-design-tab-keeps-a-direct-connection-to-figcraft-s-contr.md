# The Design tab keeps a direct connection to FigCraft's control socket; headless falls back to figcraft-cli

Status: accepted
Date: 2026-12-02
Supersedes: ADR 0025
Card: #103

## Context

ADR 0025 had Moe reach FigCraft by spawning `figcraft-cli mcp` per call. The running app (`figcraft --control PORT`) already serves a documented control channel (docs/control-protocol.md in the FigCraft repository): JSON lines over TCP on 127.0.0.1:PORT. Every connection sends a token with its first request, and the app writes that token to ~/Library/Application Support/FigCraft/control/PORT.token, with PORT.pid next to it. figcraft-cli's --attach mode is a client of this same channel. Spawning a process for every screenshot costs startup time and gives no live link to the app. Embedding FigCraft's canvas was reconsidered and stays rejected. A macOS app cannot host another process's window, and linking FigCraft's crates would put egui inside gpui.

## Decision

The Design tab is a native dock pane (Moe > Design). When the FigCraft app is running, Moe finds it through the control directory (the PORT.pid of a live process plus its PORT.token) and keeps one persistent connection to the control socket. It sends the token and talks JSON lines off the UI thread, and reconnects when the app restarts. When the app isn't running (workers, gates, a .figcraft file in the repo), Moe falls back to `figcraft-cli` headless. The token is read from FigCraft's file at connect time and is never copied, logged or stored by Moe. Interactive editing stays in FigCraft: the tab shows rendered frames, selection and comments, and has "Open in FigCraft". Moe does not embed or fork FigCraft.

## Options considered

Spawning `figcraft-cli mcp --attach` per call (ADR 0025): it uses the public MCP, but every call pays process startup and nothing stays connected. A long-lived figcraft-cli MCP process: it keeps one connection, but adds a middle process and only exposes what MCP exposes. Embedding the canvas: there is no cross-process window hosting on macOS, and linking the crates means egui inside gpui. Forking FigCraft: too much maintenance.

## Consequences

Moe follows FigCraft's control protocol, which is documented, but is a second contract next to MCP. Version mismatches must show as an error in the tab. The token is a local secret: it is read when needed and never leaves the machine. Linking frames to cards (the trust layer, #111) builds on this connection and gets its own ADR.
