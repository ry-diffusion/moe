# Autopilot compiles Moe's rebuild on the listed machine, and dist/Moe.app is replaced only by a complete app (amends ADR 0132)

Status: accepted
Date: 2026-12-24
Card: MOE-1164

## Context

ADR 0132 kept Autopilot's rebuild of Moe on this Mac. On 2026-12-24 that local build failed after bundle.sh had already deleted dist/Moe.app, and left a cut binary there. Holders, MCP servers and task runners all start from that binary, so nothing new could start ("os error 88"), not even the task that rebuilds the app.

## Decision

1. Autopilot's rebuild compiles on the machine that the project's bundle-remote task names in MOE_BUILD_HOST, when the user listed that machine in task-hosts.toml. It takes no heavy slot of this Mac then. Without the task or the machine it builds here, as before. If the listed machine fails, the rebuild fails: it does not fall back to a local build. This changes only the line of ADR 0132 that says Autopilot keeps building locally; plain ./bundle.sh stays local. 2. bundle.sh assembles, signs and verifies the app in dist/.Moe.app.new and puts it in place with two renames in the same folder. A failure at any step deletes the temporary folder and keeps the previous app. 3. On macOS the binary is checked (Mach-O header, segments inside the file, signature present) before a holder, an MCP server or a task runner starts from it, and the error says that the app in dist is broken and to run bundle-remote.

## Options considered

Fall back to a local build when the machine is down: it loads the Mac this decision is meant to free, and the previous app still works. One atomic swap (renamex_np): no shell command offers it; the next bundle.sh puts the previous app back if a run is killed between the two renames. Running the binary to test it: slower than reading its header, on every connect.

## Consequences

A failed rebuild no longer stops new sessions. During a bundle dist holds two apps, so it needs that much more disk for a moment. There is an instant between the two renames with no dist/Moe.app. While the listed machine is off, Autopilot does not restart Moe with new cards; the failure notice says so.
