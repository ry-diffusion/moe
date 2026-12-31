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

## The same day, later: built in Moe, and with nothing beside it

The person read the above and asked for `script` to be the only tool, with no Bash. It was built in the adapter ([ADR 0213](../adr/0213-the-adapter-serves-script-to-claude-as-its-only-tool.md)) and tried through it, with the real Claude Code, by `crates/moe-adapters/examples/serve.rs`.

The seven tasks again, once in each model, and two more on Sonnet (a build read as it goes, and a plain talk): 16 runs. The check called 15 of them right, once an expected number of ours was corrected. The other one was read by hand and is right too: the check of the translation did not count a message with a plural. Opus took from 8 to 50 s, Sonnet from 6 to 25 s. No script broke. All the edits were steps with their diff.

Then nine cases, on Sonnet, for what a task does not show:

| Case | What happened |
|---|---|
| The mode that asks | Only the new file asked; the reads did not |
| A refusal | Nothing was written, and Claude said so |
| Plan mode | A plan, and no file changed |
| The mode that accepts edits | The edit went on; the command asked |
| A question to the person | The answer reached the script |
| The person's connectors | Named from their Claude settings; one started when it was asked about |
| The web | An answer with its source in 19 s |
| The person writes in the middle | Answered at once; the script's result came later, by its number |
| Stop | The turn ended in 0.1 s, **and the command stayed alive** |

The last one was a real defect. A script saw the Stop at its next tenth of a second, and by then the adapter had closed with the conversation: `sleep 60` was left with no parent. Now the Stop itself ends the commands, before it returns (`Scripts::stop`). Tried again with the real Claude Code: nothing stays, and the other eight are as in the table.

Two more came from looking at the recordings:

- **A trial wrote in the person's real task board.** Two of the runs, which had their connectors and asked for nothing, followed the person's own instructions and registered their made-up work there. The two entries were marked as a mistake of the trial. The trial now refuses every connector of the person's.
- That refusal would not have held: a rule for a whole connector (`mcp__name`) is Claude Code's own to apply, and it no longer sees the call. The script applies it now, and the ones with a `*` (`Hands::may`).

Drawn from the recordings, each script counted as one more command in the caption of its group ("ran a command, used the board" when no command ran). It counts as its steps now (`step_counts`).

## The same day, last: on for everybody, and for a conversation that exists

The person asked for the script to be on from the start, and whether a conversation that exists can pass to it (MOE-1472). It was thought that its history, full of calls to tools that are gone, would make Claude call them again. Tried with the real Claude Code, on Opus and on Sonnet: a conversation that was told a secret word and used Write and Bash was resumed with only the script, asked for the word and for an edit, and then resumed with its own tools again.

Both models said the word, edited through the script at the first try (two steps, no call to a tool that is gone) and wrote the right line. Going back worked in both. Each turn took from 5 to 8 s.

Then with a history full of the old tools: 27 different calls of Bash and Read, one by one, before the change. Both wrote a file with the word and the names of three files they had seen, and counted its lines, by the script and with no failure, in 6 and 7 s.

The first run of the trial had called Sonnet wrong once. It looked for the word in the first 260 letters of the answer, and Sonnet said it after them. A check has to read the whole answer.

Not tried: a conversation of many hours. The change drops the prompt cache, so its next message is read whole once.

## The same evening: what runs in the background, and every conversation

The person pressed the change and it was refused, because this agent waited for a CI in the background: "the agent is working", which was not true to what they saw (MOE-1475). Moe names what would stop now and asks.

Before writing "it stops" in that question, it was tried with the real Claude Code: `sleep 3174` left by Bash in the background, and the adapter closed. **The command stayed alive.** Claude starts each of these in a process group of its own, and Moe ends an agent by the group of the agent. So every stop of a conversation, for months, marked these tasks as stopped and left them running with no parent. An agent is ended now with every process below it (`ProcessGroup::kill_tree`), and the test of the holder has one that leads its own group.

Still so: when the agent dies by itself, what it left has lost its parent already, and nothing finds it.

The person then asked for the script in every conversation (MOE-1479, ADR 0215). One from before passes with its next message, which is when its history is read again anyway if its agent had stopped.

## The same night: Codex too

Codex 0.180 has no switch for "only this tool" (MOE-1480). Tried with the real one, by `codex app-server`:

| Way | What happened |
|---|---|
| `dynamicTools`, a tool the client answers | works, but only in `thread/start`: a conversation that exists cannot be given one |
| `shell_tool` and `unified_exec` off | no shell; `apply_patch` is still there |
| `environments: []` in each turn | no shell and no `apply_patch`: "No execution environment is selected for this turn" |
| a server of MCP given in the thread's config | works in a new conversation and in one that is resumed |

So the script is a server for Codex, which starts it itself. The process it starts only carries lines to a socket of the adapter, where the steps, the permissions and the Stop already were.

Then six cases by Moe's adapter, with a configuration of Codex made for the trial and none of the person's connectors: all six right at the first try. It fixed a sum, ran the tests by the queue and moved a card; a conversation that began with its own tools said its secret word and went on by the script; in the mode that asks, the edit was asked about, `git push` was refused by a rule of Codex, and `touch` by the person; a message in the middle of `sleep 25` was answered in 1.5 s and the result came later; Stop took 0.1 s and left no process; it saw a picture.

Learned on the way: what is given to Codex with `-c` does not reach a thread that has a config of its own, so a trial cannot turn connectors off that way. It needs a `CODEX_HOME` of its own.

**A drawing that failed when the computer was busy.** The release before this one stopped on `every_state_is_drawn_talk`: two pointers were missing from one picture, in one theme. The made-up page behind them was decoded on another thread, and with three builds at once it was not there at the third second. It is waited for now.

## 2026-12-31: how it is used, after 2548 scripts

Read from the transcripts of the conversations that had it (MOE-1504):

| What | How much |
|---|---|
| Half of the scripts take | 0.23 s; 80% less than 1 s; 122 more than 60 s |
| Failed | 4.4%: 19 stopped at ten minutes, all of them waiting for a task; 17 called a tool that does not exist; 12 something that is not a function |
| Commands by `$` | 3439: 37% git, 20% only read or searched |
| Scripts that slept and looked again in a loop | 47 |

The agents went back to the shell where the script had no way: to search out of the project, to see the lines around what was found, and to read what a task of another script had said. Each has a function now, and the shell refuses these with its name. A script that reaches ten minutes with a task running ends well and says how to wait for it again.

