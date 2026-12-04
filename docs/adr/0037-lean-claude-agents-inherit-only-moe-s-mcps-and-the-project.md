# Lean Claude agents inherit only Moe's MCPs and the project

Status: accepted
Date: 2026-12-03
Card: #215

Refines [ADR 0004](0004-own-acp-adapters.md) and [ADR 0018](0018-multi-account-agent-profiles.md); keeps [ADR 0024](0024-committed-moe-memory-md-is-injected-into-chat-orchestrator-a.md).

## Context

Every worker and reviewer is a fresh Claude Code that loaded the user's whole global config: ~195 commands and skills, ~20 plugins, a dozen global MCP servers. Measured on one trivial first turn (same brief, `claude -p`, sonnet): full config 35.4k prompt tokens (23.0k cache-create + 12.4k cache-read), lean 22.3k (all cache-create); init went from 195 commands / 38 MCP servers / 20 plugins to 0 / 0 / 6. Dozens of sessions a day pay that.

## Decision

A Claude **worker or reviewer** (card sessions) starts "lean" when the project's "Agentes enxutos" option is on (default on; per-project setting `lean:<project>`, board worker menu). The adapter then adds `--strict-mcp-config --disable-slash-commands --setting-sources project,local`.

Inherits: the login (credentials are not a setting), CLAUDE.md files and AGENTS.md, the project memory and `.moe/memory.md` (ADR 0024), the project's `.claude/settings*.json`, the MCP servers in the project's own `.mcp.json` (the adapter merges them back, since `--strict-mcp-config` would drop them; Moe's own names win), the MCPs Moe passes (board, plugins), and the profile's `CLAUDE_CONFIG_DIR` (ADR 0018).

Does not inherit: user-level MCP servers, all skills and slash commands, user-level settings (plugins, hooks, permissions, env).

Kept on purpose: MCP server names listed one per line in the project's committed `.moe/lean-keep` are copied from the user's Claude config (`.claude.json`) into the agent's MCP set (e.g. `figcraft`). The file is read from the card's project path (the main checkout), not the worktree, so it applies once merged to the checkout. Skills cannot be kept selectively: `--disable-slash-commands` is all or nothing.

Coordinator, chat, side sessions and Codex are unchanged.

## Consequences

Smaller, faster first turns and less plan usage. Agents lose global skills/MCPs unless listed; a project that needs them turns the option off or lists the MCP. User-level hooks and permission rules do not apply to workers (Moe's own permission flow does). Claude Code keeps 6 plugins that come from outside user settings.
