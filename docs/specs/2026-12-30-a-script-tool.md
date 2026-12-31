# A script tool, so each step of an agent has a name

Cards: MOE-1466, MOE-1472, MOE-1480, MOE-1504. The trials behind it are [in the logbook](../logbook/2026-12-30-a-code-mode-of-our-own.md); how it is built is in [ADR 0213](../adr/0213-the-adapter-serves-script-to-claude-as-its-only-tool.md).

Status: agreed on 2026-12-30, with one change to what was proposed: `script` is not one more tool beside Bash, it is the only one.

## The problem

A Bash call is one text. When an agent reads three files, changes two and runs the tests in one line, the person sees the line and its output, not the five things. The guard of MOE-1467 makes the edits visible; the rest stays text.

## What it does

- A new conversation of Claude has one tool, `script`. There is no Bash, Read, Edit or Write beside it. One of Codex has no shell and no `apply_patch`; what it has besides files and commands (its web search, its pictures, its subagents) stays (MOE-1480). It takes JavaScript with top-level `await`; the last expression is the answer, as in Claude's own Code Mode.
- The script reaches the world only by these, and each call is a step in the conversation, with the look it already has when an agent does it alone:

| Function | The step |
|---|---|
| `file(p).text()`, `.lines(a, b)`, `.json()`, `.exists()` | Read, with the lines |
| `glob(g)`, `grep(text or RegExp, {glob, before, after})`, in the project or in any folder that is named | Searched, with how many it found |
| `graph.find`, `graph.users`, `graph.read`, `graph.rename` | Searched, read, and each file edited with its diff (MOE-1507, MOE-1535) |
| `edit(p, old, new)`, `edit(p, [[old, new], …])` | Edited, with the diff |
| `write(p, text)` | Created, with the text |
| `moe.run(task, args)`, and `for await (const line of it.output())` | the task, in its queue |
| `moe.task(name or id)` | waits for a task that runs already, started by this script or not |
| `` $`git status` `` | Ran, as a Bash of today |
| `agent({name, prompt})` | another agent of Moe does a part, by its name, and this is its answer (MOE-1510) |
| `show(p)` | a picture, for the agent and the person |
| `ask({question, options})` | the question, with its buttons |
| `web(question)` | Searched the web |
| `moe.board_move({…})` and every tool of Moe | the tool, as today |
| `figcraft.export({…})`: the person's own connectors | the tool, as today |

- `edit` works as Claude's Edit: the old text exactly, in one place, all or nothing, and an error says where the text almost is. `write` refuses a file that exists. `$` goes through the same guard as Bash, for tasks and for edits by hand, and a command that only reads or searches is refused with the function to use. A script sleeps two minutes in all at most: what ends is awaited, not looked at in a loop.
- A step obeys the permission mode of the conversation, one by one. A file of the project is read freely. In plan mode an edit is refused. Where a Bash or an edit would ask, the script waits for the answer. What the person's Claude settings refuse stays refused, and for Codex the commands its rules forbid (`~/.codex/rules`).
- Stop ends the script and what `$` started. A task of the queue goes on, as it does today.
- "Show scripts", in the detail menu of a conversation, shows each script as it was written in the place of its steps.
- The person can write while a script runs: the script answers at once, goes on with a number, and `result(number)` gives what it gave.
- Whom the person talks to is not held at all (MOE-1516). In the orchestrator, and in a conversation of the person's own, a script that waits for more than 30 seconds goes on by itself, the turn may end, and what it gives comes as a message. The worker of a card waits, as nobody talks to it.
- The end of a task that a script waits for is told to the script. The agent gets a message of it only when the script went away first; the conversation shows it anyway.
- New conversations have it from the start, unless the setting "Claude and Codex with only the script" is off (MOE-1472; it was off at first).
- One that exists passes to the script with its next message, unless something its agent left still runs in the background (MOE-1479). It keeps its history, and a line in the conversation says where the tools changed. "Use only the script", in its own menu, changes that one at once, or takes it back, and what the person chose there stays. Not while the agent works. When it left something running in the background, Moe names it and asks first, because the change stops it (MOE-1475).

## An agent that runs since before an update

An agent goes on when Moe restarts, with the adapter of the Moe that started it: what is mended in the script does not reach it (MOE-1536). Moe writes down which version started each one. With the next message an old one starts again by itself, when nothing of it runs and the provider forgot its history already (an hour without a word), since then that costs nothing. Before that, "Update the agent" in the menu of the conversation does it, and the next message reads the whole conversation again, once.

## What it does not do

- agy keeps its own tools: it speaks to Moe by itself, with no adapter of ours.
- Codex's sandbox does not hold a script: Moe asks before each command, unless the mode of the conversation lets it go. A rule of Codex that says "prompt" is not read either.
- A server of Codex on the network, or one of which the person set more than how to start it (its folder, which tools it may use), stays with Codex and is not a function of the script.
- A connector on the network (HTTP), the ones of a claude.ai account and the ones inside of a Claude plugin are not reached.
- Claude's own subagents, its background shells and its plan button are gone: `agent`, `moe.run_in_terminal` and the permission menu do that.
- No packages, and nothing is kept from one script to the next.

## How anybody checks it

- The tasks of the trial again, by Moe's own adapter: as many right as with Bash, and every edit with its diff.
- A script of six functions shows six steps, in order, while it runs.
- A script that never ends stops with the turn, and leaves no process.
- In each permission mode, what asks and what is refused is what the tool alone would do.
- A conversation that used Bash and Edit goes on with only the script and remembers what was said before, and back.

## Still open

- Anthropic may turn its own Code Mode on for `-p`. Moe already draws `REPL`; then this one may not be needed for Claude.
- A PDF is read only as the text `pdftotext` gives.
