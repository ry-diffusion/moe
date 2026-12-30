# Codex reaches the script as a server it starts, and has no environment of its own

Status: accepted
Date: 2026-12-30
Card: MOE-1480

## Context

ADR 0215 made the script the only tool of every conversation of Claude, and left Codex with its own. The person asked for it in every session. Codex has no switch for one tool only, and it does not take tools from its client in a conversation that exists: `dynamicTools` is only in `thread/start`. What was tried with the real Codex 0.180 is in docs/logbook/2026-12-30-a-code-mode-of-our-own.md.

## Decision

- The script is an MCP server for Codex, given in the config of each thread, in new conversations and in resumed ones. It is `required`: a conversation without it would have nothing to work with.
- That server is `moe acp script <socket>`, which only carries lines to a socket of the adapter (`script/door.rs`). The scripts run in the adapter, as Claude's do, so the steps, the permissions and the Stop are the same code.
- Codex loses its shell by `shell_tool` and `unified_exec`, and `apply_patch` by `environments: []` in the start of the thread and in each turn. Its web search, its pictures, its subagents and its servers on the network stay.
- The person's servers that are a command are turned off for the thread and become functions of the script, but for one of which they set the folder or which tools it may use.
- A command that a rule of Codex forbids is refused in the script (`forbidden`). A steer is sent before the running script is let go, so that Codex finds it when it reads again.
- A conversation of Codex from before passes with its next message, by the same rule as Claude's.

## Options considered

- `dynamicTools` for new conversations and MCP for the others: two ways to keep, and the first one gives nothing the second does not.
- An MCP server on a local port: any program of the computer could reach it. The socket is in a folder only the person reads.
- Run the scripts in the process Codex starts: it is outside of the adapter, and would need a way back for each step, permission and Stop.
- Leave `apply_patch`: its edits are already drawn, but then half of the work would go around the script.

## Consequences

- Codex's sandbox does not hold what a script does. In the modes that ask, Moe asks before each command, where Codex asked only for what left the sandbox. A rule of Codex that says "prompt" is not read.
- `environments` is experimental in Codex: when it changes, `apply_patch` may come back beside the script. Only a trial with the real Codex shows it.
- agy has no adapter of ours and keeps its own tools.
