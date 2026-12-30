# A script tool, so each step of an agent has a name

Card: MOE-1466. The trial behind it is [in the logbook](../logbook/2026-12-30-a-code-mode-of-our-own.md).

Status: proposed. Nothing of it is built in Moe. The person has not agreed yet.

## The problem

A Bash call is one text. When an agent reads three files, changes two and runs the tests in one line, the person sees the line and its output, not the five things. The guard of MOE-1467 makes the edits visible; the rest stays text.

## What it does

- One more tool of Moe, `script`, for Claude and Codex. It takes JavaScript with top-level `await`; the last expression is the answer, as in Claude's own Code Mode.
- The script reaches the world only by these, and each call is a step in the conversation, with the look it already has when an agent does it alone:

| Verb | The step |
|---|---|
| `file(p).text()`, `.lines(a, b)`, `.json()`, `.exists()` | Read, with the lines |
| `glob(g)`, `grep(re, {glob})` | Searched, with how many it found |
| `edit(p, old, new)`, `edit(p, [[old, new], …])` | Edited, with the diff |
| `write(p, text)` | Created, with the text |
| `moe.run(task)`, and `for await (const line of it.output())` | the task, live, in its queue |
| `` $`git status` `` | Ran, as a Bash of today |

- `edit` works as Claude's Edit: the old text exactly, in one place, all or nothing, and an error says where the text almost is. `write` refuses a file that exists. `$` goes through the same guard as Bash.
- A step obeys the permission mode of the conversation: where a Bash or an edit would ask, the script waits for the answer.
- Stopping the turn stops the script and what it started.

## What it does not do

- It does not take Bash away. In the trial agents chose `script` when it was the only one; whether they choose it beside Bash is the first thing to find out.
- No network, no packages, no files outside of the project.
- Nothing is kept from one script to the next.

## How anybody checks it

- The tasks of the trial again, inside of Moe: as many right as with Bash, and every edit with its diff.
- A script of six verbs shows six steps, in order, while it runs.
- A script that never ends stops with the turn, and leaves no process.

## Still open

- Whether Bash stays beside it or is turned off when a conversation starts. The trial only has the second.
- Whether the engine runs in the wasmtime Moe already has, or as a library.
- Anthropic may turn its own Code Mode on for `-p`. Moe already draws `REPL`; then this one may not be needed for Claude.
