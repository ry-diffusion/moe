# The adapter serves script to Claude as its only tool

Status: accepted
Date: 2026-12-30
Card: MOE-1466

## Context

A shell line can do anything in a thousand ways, so Moe shows it as text. The person wants to see each thing an agent does, and asked for a conversation whose only tool is a script of ours, with no Bash beside it ([spec](../specs/2026-12-30-a-script-tool.md), [trials](../logbook/2026-12-30-a-code-mode-of-our-own.md)).

What makes a step of the conversation, asks for permission and hears the Stop is `moe-adapters`, the process of one conversation. Claude Code takes away its own tools with `--tools ""`, and lets its host serve tools without another process: a server of type `sdk`, whose MCP messages come in a `control_request` (`mcp_message`).

## Decision

With the setting on, a new conversation of Claude starts with `--tools ""` and one MCP server, the adapter itself, whose one tool is `script`.

- The script is JavaScript in QuickJS, a library in the adapter (`rquickjs`), a new engine for each script. It reaches nothing but the functions of `script/prelude.js`.
- Each function is a `tool_call` of its own (`<call>/1`, `<call>/2`…), with the look and the permission rules of the built-in tool it stands for. Claude's request for the script itself is always allowed: it does nothing, its steps do.
- The rules of the person's Claude settings that refuse something hold for the steps too, because Claude Code no longer sees them.
- The servers of Moe and the person's own connectors are clients of the script, and theirs start on first use. The web is a small Claude with only the web, so what a page says reaches no file.
- A conversation keeps the tools it began with. The setting is off until somebody turns it on.

## Options considered

- A tool in `moe mcp`, beside Moe's others: it is another process, which knows neither the permission mode nor the Stop, and its steps would need a way back into the conversation.
- Claude's own Code Mode (`REPL`): it exists only in the interactive terminal, and Bash stays beside it.
- QuickJS in WebAssembly, in the wasmtime of the plugins: safer against a bug of QuickJS, but the adapter would carry wasmtime, and the script already runs commands with the person's rights.
- Lua or Python: Lua has no `for await`, and no Python small enough has both that and the language the model writes. The model writes this shape of JavaScript already.

## Consequences

- Every edit is a step with its diff. A shell line that edits is refused, as in a Bash.
- A bug of QuickJS lives in the process of one conversation.
- The protocol of the `sdk` server is known from the source of the Agent SDK and not from a promise: try it again with each new version of Claude Code (`crates/moe-adapters/examples/serve.rs` is the adapter alone).
- Not reached: connectors on the network, of a claude.ai account and inside of Claude plugins; Claude's own subagents and background shells.
- What `$` started ends with the script and with the Stop. If the adapter is killed, and not closed, in the middle of a command, that command stays, as one of Claude's own Bash does.
- Codex keeps its own tools.
