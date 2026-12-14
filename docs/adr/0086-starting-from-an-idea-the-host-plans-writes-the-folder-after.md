# Starting from an idea: the Host plans, writes the folder after a yes, and opens the starter cards (amends ADR 0007)

Status: accepted
Date: 2026-12-14
Card: #624

## Context

The user wants to type "a Roblox game about X" and have Moe do the rest, without jargon. ADR 0007 says only the orchestrator creates cards, so that requests are triaged in one place. A brand-new folder has no orchestrator and no board yet, and the plan the user approves already names the first cards.

## Decision

moe-host::starter owns the flow. plan(idea, parent) is pure (kind, folder-safe free name, plan steps and starter cards as Fluent keys); nothing is written until the user confirms. Host::create_project then writes the folder (refusing any existing directory, removing partial output on failure), makes a git repo on main with one commit, adds the project, and opens the starter cards listed in the approved plan. This is the one case where cards exist before an orchestrator: the user approved that exact list, and the orchestrator is started right after with a brief naming the cards, so it triages from there on. The Roblox layout is Rojo's own place template (default.project.json with src/shared, src/server, src/client, .luau files, rokit.toml pinning rojo 7.7.1). Steps that depend on the user outside Moe are SetupId values with an action (open page / copy command) and a Moe-side check (Studio installed, rojo installed, a 200 on 127.0.0.1:34872/api/rojo); steps Moe cannot see are confirmed by the user. The folder picker flow stays under "Advanced". No protocol command was added: the shell calls the Host in-process like the other project doors.

## Options considered

Let the orchestrator create every card: rejected, the agent runs only after the project exists and a fake agent could not prove the first cards. Add a proto command now: rejected, project doors are in-process today; a remote client can get one in a later card.

## Consequences

A new project opens with cards and a running orchestrator in one step. The web/remote client has no Create screen until a proto command exists. Setup checks poll TCP on localhost only. Texts are in Fluent en and pt-BR with a test that both have the keys.
