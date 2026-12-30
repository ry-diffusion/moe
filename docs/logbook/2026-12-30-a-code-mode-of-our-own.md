# A code mode of our own, tried against Bash

Cards: MOE-1466 (the trial), MOE-1467 (the guard that came out of it). Spec that follows from it: [a script tool](../specs/2026-12-30-a-script-tool.md).

## Why

The person wants to see what an agent does. A shell line can do anything in a thousand ways, so Moe shows it as text. A script whose only verbs are ours (`edit`, `read`, `grep`, `moe.run`) says exactly what each step is.

Claude Code has a Code Mode (the tool `REPL`), but only in the interactive terminal: with `-p`, which is how Moe runs it, the tool is not there (tried three times).

## What was measured

In 351 conversations of Moe, three weeks: Bash is 71% of the calls, and 84% of its calls already join about four commands. So one script for many steps saves few turns. In 9,807 shell lines of this project, 788 edited its files by hand, with no diff to show.

The engine, for a script that starts a build and reads its lines as they come: QuickJS in WebAssembly 0.13 ms per script and half a megabyte; Lua 0.02 ms, with no `for await`; Monty 0.13 ms, with no `async for`; CPython in WebAssembly 11 ms and 32 MB. JavaScript was chosen, and with it the shape of Claude's own Code Mode, which the model already knows.

The trial: seven tasks on a copy of this repository, each with an automatic check, on Opus 5.6 and Sonnet 5.6, twice each, four at a time. 100 runs, all of them right.

| | Runs | Middle time | Cost of all | Steps | Runs where Moe can show the edit |
|---|---|---|---|---|---|
| Editing, Bash | 16 | 32 s | $2.18 | 4.5 | 2 |
| Editing, Bash with the guard | 16 | 28 s | $2.54 | 5 | 7 |
| Editing, `script` | 16 | 19 s | $2.24 | 4 | 16 |
| Editing, Claude's own Code Mode | 16 | 26 s | $2.75 | 13.5 | 12 |
| Reading, Bash | 12 | 8 s | $0.59 | 2.5 | |
| Reading, `script` | 12 | 7 s | $0.57 | 2 | |
| Reading, Claude's own Code Mode | 12 | 8 s | $0.99 | 3.5 | |

## What it says, and what it does not

- The agents are as right with `script` as with Bash, at the same cost. What changes is what the person sees: every edit, in every run.
- It is faster at editing here. The runs shared one computer, and the same task in the same mode took from 16 s to 165 s, so take that as a hint.
- The guard of the trial did not look at the folder the shell was in, so it missed edits that the one in Moe finds: all four runs of the task `conserto`.
- Not tried: the engine inside of Moe's own wasmtime, Codex without its shell, long conversations, the permission modes that ask.

## Learned

- Claude Code itself tells the model, in the mode without permissions, that it may edit through the shell. An instruction of ours loses to that; a refusal does not ([ADR 0212](../adr/0212-the-bash-guard-refuses-a-project-file-edited-by-hand-in-the-.md)).
- `edit` with the old text exact and in one place only did not fail once in 80 uses. Claude's own Edit, which works the same way, failed 3 times in 934.
