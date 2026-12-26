# 0188. Every agent is told what each folder of docs is for

Status: accepted (2026-12-26). Card MOE-1287. Builds on 0184 (the Docs part of a project's list).

## Context

The app shows five folders of a project's `docs/`: decisions, specs, plans, logbook and state machines. The orchestrator had only been taught the first, so the other four stayed empty in every project. Its instructions are also read once, with the first message of its life, so a better text would not reach the ones that already exist.

## Decision

- One text says what goes in each folder, how a file there is named, when it is written and when it may change (`moe_core::docs::RULES`). It also says what does not need a document: small work has its card.
- It is in the orchestrator's brief, with the newest files of each folder, and in the instructions of Moe's MCP server, which every session reads each time it connects. That is how the conversations of before learn it.
- A worker is told to read what the folders have about its area, to tick the step of the plan it finishes, and to change the table of a state machine in the same commit as its code.

The set of folders and the idea of an append-only logbook with evidence come from looking at how Dune organizes its own; the text is ours.

## Options

- A tool for each folder, as `adr` is: a number has to be reserved for a decision, but the others are files with a date, and an agent writes a file by itself.
- Refusing to integrate a change that breaks these rules: first they have to be used.

## Consequences

Each session starts with about 450 more tokens. Nothing checks yet that a logbook entry was only added to.
