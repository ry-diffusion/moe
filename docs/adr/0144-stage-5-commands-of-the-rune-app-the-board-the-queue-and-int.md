# Stage 5 commands of the Rune app: the board, the queue and integration use the Host's own rules, and integrate enters the protocol for the host only

Status: accepted
Date: 2026-12-24
Card: MOE-1125

## Context

The Rune app talks only moe-proto (ADR 0135), and most board, queue and integration actions had no command: agents had MCP tools, and the current window called the Host directly. ADR 0141 set the pattern for writes in stage 2 (one Host path, a reason on every refusal, settings and permanent deletes for the host only). ADR 0064 says integrate, restart_app and plugin management are not protocol commands at all. That sentence cannot hold for integrate if the new app is to have the button.

## Decision

1. The stage 5 commands are served in moe-host/client_board.rs, for the window and the daemon, and end in the functions the agents' tools and the current app use. Where a rule only existed as text or inside the window, it moved to the Host and carries a typed reason (`Refusal`): starting a card, integrating, the settings of the Autopilot dialog, the team's picks, the sessions a batch migration selects.

2. `integrate_card` exists in the protocol and is LocalOnly. This changes only the sentence of ADR 0064 that integrate is not a command: the prohibition stays, no paired device or web client can integrate with any scope. restart_app and plugin management are still not in the protocol. The command asks the same checks as Autopilot (`integrate_check` for the card, `integrate_hold` for the checkout and the disk) and then the same start; there is no way to force it.

3. LocalOnly too: every setting (start queue, worker limits, team, base branch), the project's rules file, and `migrate_sessions`, because it also changes the engine new workers get. Reading is Read. Editing a card, bundles, designs, watched pull requests, starting, queueing and stopping a card are Control. The model of one card is Control: it changes that card, not a setting.

4. `set_project_rules` checks `.moe/worktree.toml` before writing it and commits it on the base branch, because an uncommitted change would hold every integrate. It is refused during an integrate, off the base branch or with uncommitted changes, and puts the old file back if the commit fails. A file git ignores is written and not committed.

5. The title and the spec of a card do not change while a worker holds it. When they change, the brief stored for the start queue is replaced, so Autopilot never starts the card with the old request.

6. Asking for work has no command: it is a message to the orchestrator (ADR 0007). Recording an ADR stays with the orchestrator as well; the app only lists and reads them.

## Options considered

Keep integrate out of the protocol and give the local app a side door: a second path beside moe-proto, against ADR 0135. Rejected.
Allow integrate, or migrate_sessions, to devices with Control: contradicts ADR 0049 and ADR 0064, and nothing in stage 5 needs it. Rejected.
Write the rules file and leave the commit to the user: the dirty checkout stops Autopilot with no visible cause. Rejected.
Copy the checks into the new commands: two rules that drift apart. Rejected.

## Consequences

The daemon now serves set_autopilot, set_gate, set_fsd and set_council_pick, which it used to answer with not_available. Every refusal of these commands has a Reason the app can translate. On a paired device or the web the LocalOnly controls are shown disabled with the reason, and that includes migrating all sessions (S27), which the actions map had left open. PROTOCOL stays 1: everything is additive. A later stage that brings restart_app or plugins into the protocol needs its own ADR.
