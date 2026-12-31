# Executors and Mates: who works, by name, and what each may do

Cards: MOE-1522. It builds on MOE-1510 (an agent another one started), MOE-1516 (called by its name) and MOE-1506 (where each one is). It changes parts of [ADR 0218](../adr/0218-what-an-agent-hands-to-another-is-a-session-of-moe-with-a-na.md) and [ADR 0046](../adr/0046-workers-get-per-project-personas-that-moe-owns-grows-from-bo.md), so it needs one of its own.

Status: agreed on 2026-12-31. A Mate starts with no file it may change until who made it says which, and on a Linux with no bubblewrap `$` is refused to who has a contract.

## The problem

- An agent that another one starts is called by its task ("Reads the ADRs"). The worker of a card has a person's name, but there are five of them: with a few cards ready, the next worker has none.
- In the conversation of who started it, it is a step that says nothing until it ends. To see what it does one opens the list and then its conversation.
- "Change only what you were asked to" is a sentence in its brief. Nothing holds it. It has all the permissions of who started it, and `git commit` in a folder it shares.

## What it does

**Two kinds, by these names.**

| | Executor | Mate |
|---|---|---|
| What it is for | carries out one card | does a part of the work of who made it |
| Who makes it | the orchestrator or Autopilot, with `spawn_worker` | any agent but a Mate, with `agent()` |
| Where it works | its own copy and branch | the folder of who made it |
| Card | one | none; it is listed under who made it |
| It ends with | the card in `validating`, then the gates | its last message, which is the answer |
| If nothing is said, it may change | all of its own copy | no file |
| Commits | on its own branch | never |

The roles in the database stay `worker` and `helper`: only the words that people and agents read change. `start_session` stays as it is, for a conversation the person may take over.

**Everyone has a person's name.**

- The name is drawn from a list of about 360 first names. Nobody alive in the project has it, and no bot or project is called that.
- The task is a second thing: "Davi · Lugar de cada agente". `agent({name, prompt})` does not change: what is given as `name` is the task, and who made it finds it by the task or by "Davi".
- An Executor is alive while it holds its card. A Mate is alive until it is archived, which happens by itself 15 minutes after it ends, or when who made it is archived or its card is done. Asked again, it comes back. Then the name is free.
- An Executor that knows an area is picked again for it, with its name, as today. Only a new one is drawn.
- "@Davi" reaches it, from the person and from any agent of the project, as MOE-1516 does today.

**A live line under the step that made it.** In the conversation of who made it, for a Mate and for an Executor:

| It | The line says |
|---|---|
| works | Davi · Lugar de cada agente · reads `tree.rs` · 2 min |
| waits for the person | Davi · Lugar de cada agente · waits for you |
| ended | Davi · Lugar de cada agente · done in 4 min, or failed and why |
| is in the line of the board | MOE-1520 · number 2 in line |

A press opens its conversation, where the person talks to it, answers it or stops it.

**A contract.** Who makes one says which files it may change and what it never does:

`agent({name: "Lugar de cada agente", prompt, files: ["crates/moe-rune/src/tree.rs", "docs/specs/"], never: ["Bash(git stash*)"]})`

- `files` are files and folders, not patterns: the shell of both systems can be held to those. `never` are rules as the person's own, `Tool(pattern)`.
- It is shown in words on the card of an Executor, and at the top of the conversation of either kind. Beside each line: **held** or **only told**.
- A refusal says why and what to do: "Your contract lets you change docs/specs/ only. Say in your answer what should change in tree.rs."
- A Mate gets at most what who made it has.
- Two Mates of one folder never have the same file: the second is refused, with the name of who has it.

What is held, and what can only be told:

| What | Held? | How |
|---|---|---|
| `edit()` and `write()` outside of `files` | yes, in every permission mode | asked before the mode is, with links followed |
| `$` that changes a file outside of `files`, by any program | yes, on a Mac; on Linux with bubblewrap. Where there is neither, Windows too, `$` is refused | the system refuses the write, not a reading of the command |
| `git commit`, `add`, `stash` of a Mate | yes, the same way | `.git` is closed to it |
| What an Executor writes in `.git` | in part | in a worktree, open: the index and the HEAD of its copy, the objects, and the folder of its branch, which has the branches of other cards too (`moe/`). Closed: the hooks, the settings, the tags, the stash and the other branches. Where `.git` is its own folder, all but the hooks and the settings is open |
| `run_in_terminal`, and `open_terminal_tab` with a command | yes | refused: that is the person's own shell |
| `moe.run` | which task, yes; what the task does, no | arguments are plain words, in `bypassPermissions` too; `never` holds for the command of the task |
| What an Executor hands over | yes, for any engine | the files of its branch are compared with `files` before `validating` |
| `git push`, moving the branch of another card | by the text of the command only | an Executor needs the folder of its branch to commit; a script can hide a push |
| A connector of the person | which one, yes; what it writes, no | `never: ["mcp__name"]` |
| Code it may write, once a task runs it | no | a test can write anywhere |
| What is outside of the project and open to every held shell | no | the temporary folders, `~/.cache`, `~/.npm`, and of cargo's folder `registry`, `git` and `shared-build`. Another copy of a project in a temporary folder is open too |
| A program that is already running and does it for it (`launchctl`, Docker) | no | it is not a child of the command |
| Asking another agent to do it | no | told in the brief; the other has a contract of its own |
| Anything of an agy before it hands over | no | it has its own tools; its lines say "only told" |

This stops mistakes and shortcuts. It is not a wall against a program that wants out.

**Who changes a contract.** Only who made it, with `agent({name, files})`, or the person, with a button where it is shown. A message may ask for less, and the agent follows it. It never gives more: Moe reads no permission out of a message, and the brief says so. A change holds from the next step.

## Where it comes from

What is there already, and where each thing goes:

| Thing | Where |
|---|---|
| The names | a list in `moe-core/src/persona.rs`, in the place of the five `SEEDS`, which stay in it. `orchestra/personas.rs` makes a row when a name is first used: every row of every project is read with each board, so 360 for each would be felt |
| The name of a Mate | `helper.rs`: `new_helper`, `name_of`. It is saved with the session, in `moe-db` |
| Its end | `should_auto_archive` in `orchestra/leases.rs`, which never archives a helper today |
| The line | the step `Agent` of `script/hands.rs` keeps the `session_id` that `agent` already answers; `view/talk/steps.rs` draws the rest from `SessionInfo`, which every client has. Only "what it does now" is new in `SessionPlace`, beside `code` |
| The contract | `moe-core/src/contract.rs`, new and pure: the files, the rules (`PermRule`), what is refused, and whether one is inside of another |
| `edit`, `write`, connectors | `Hands::may` in `script/hands.rs`, before `free`, where the rules of the person are asked |
| `$` | `Hands::spawn` in `script/hands.rs`: the same `bash -c`, started by `sandbox-exec` or `bwrap` |
| `moe.run` | `prepare_one` in `run_task/mod.rs` takes such rules already |
| The terminal | `mcp_prepare` in `moe-host/src/mcp.rs`, beside `check_role`, which knows only the role |
| What an Executor hands over | the move to `validating` in `orchestra/cards.rs`, with `touched_files` of `personas.rs` |
| Keeping it | a Mate's with its session. An Executor's in the log of the card, as its brief is, so Autopilot starts it again with the same |
| A change while it works | `_moe/contract` in `moe-adapters/src/lib.rs`, as `_moe/steer` |
| The words for agents | `agent`, `spawn_worker` and `contract` in `moe-mcp/src/lib.rs`, and the brief in `prompts.rs` |

The guard of MOE-1467 stays for its good messages. It reads the text of a command and says itself that it is not a sandbox.

Tried by hand on macOS 27.3 on 2026-12-31, with one open folder in a closed one: `python3`, `cp` and a link out of the open folder could not write; `git add` failed at `.git/index.lock`; `git status` worked. A sandbox inside of it does not start (exit 71), so a tool that brings its own fails there. Apple calls `sandbox-exec` deprecated. The Linux half was tried on the same day with bubblewrap 0.12.0, with the same results (MOE-1537).

What the caches are for, tried on both systems with all of them closed and then all open. Closed: `cargo metadata` and `cargo fetch` fail at `registry` as soon as a package has to be downloaded, and at `~/.npm` `npm install` and even `npm pack --dry-run` fail. Open: all of them work. `cargo --version`, `cargo fmt`, `git status` and `git ls-remote` need none. The files of cargo's own folder (`.package-cache`, `.global-cache`) stay closed and nothing failed. Nothing that was tried failed at `git`, `shared-build` or `~/.cache`: they are open because dependencies from git, builds and other tools write there.

**From Claude Code's agent teams** ([the page](https://code.claude.com/docs/en/agent-teams.md), read on 2026-12-31; experimental and off by default there):

| Taken | Why |
|---|---|
| The final answer comes inside of the notice that it ended | Moe says only that it ended, and reading the answer costs one more turn |
| It starts knowing who else is there | it can ask Lia at once. The list has the names, the tasks and the files of each |
| A message approves nothing | without it a contract is worth what the last message says |
| Each one owns its files | there it is advice. Here Moe holds it |
| No Mate makes a Mate | already so; the tree stays one that a person can read |
| Plan first, then change | with no machinery: a Mate starts with no files, answers with what it would change, and gets the files under the same name |

| Left | Why |
|---|---|
| The shared list of tasks that they claim | the board is that list, with its dependencies and its line. Two would disagree, and their page says that a task is at times never marked as done |
| The same permissions for all at the start | it is what this contract is for |
| A plan approved with nobody reading it, which is what happens there unless the mode was changed by hand | it looks like a check and is none |
| A request to stop that the agent may refuse | Stop stops |
| The hooks `TeammateIdle` and `TaskCompleted` | for an Executor the gates do it. For a Mate, who made it reads the answer |
| A team that ends with its lead | a session of Moe goes on, and is there after a restart |
| One message to everybody | they have none either: one for each. Every message is a turn that somebody pays |

## What it does not do

- No roles kept in files, no team with a name, no lead that changes.
- No wall around what an agent reads, or around the network.
- No name for a reviewer, or for a conversation of the person's own.
- No change to how many: 8 Mates of one agent at work, and the limits of the board for Executors.

## The order

1. The names, for both, and the end of a Mate. Of use alone: "@Davi" for everyone. The names are there since v308 (428 of them, in `moe-core/src/names.txt`; a Mate has it in its title, so nothing new is saved). A Mate is archived with who made it since v312.
2. The live line. There since v309, with a button that follows the agent in the code; `SessionPlace.doing` says what the last of its steps is for.
3. The contract in `edit` and `write`, where it is shown, and the check before `validating`. **There:** `files` and `never` in `agent` and `spawn_worker`, kept with the session and in the log of the card; held at each step of a script, for Claude and Codex; a change holds from the next step (`_moe/contract`); the check before `validating`, for a move an agent asks for. It is shown over the box of the conversation of either kind, since v311: one line, and with a press what is held and what is only told. **Not there:** the card of an Executor does not show it.
4. The shell, the terminal and the tasks. **There** (MOE-1537): `script/held_shell.rs` starts `bash -c` by `sandbox-exec` or `bwrap`, for who has a contract only. Who has none has the same command line as before, and that is the way back. The arguments of `moe.run` are plain words in every mode for who has one.
5. The button to widen, the answer in the notice, who else is there. There since v312. No tool `contract` was made: `agent({name, files})` with no prompt already does it, from the next step on. The contract of an Executor is changed by the person.

Each one changes [helper](../state-machines/helper.md) or [card](../state-machines/card.md) in the same commit.

## How anybody checks it

- 40 Mates and Executors in one project: 40 names, none twice. One is archived and its name can come again.
- An agent makes three Mates: three lines that move, each opens its conversation, and one that asks says that it waits.
- In `bypassPermissions`, a Mate with only `docs/specs/` tries `tree.rs` by `edit`, `write`, `sed -i`, a `python` script kept in a file, a link, `run_in_terminal` and `moe.run` with `;` in the arguments. The file is the same after all of them, and each refusal says why.
- The same Mate runs `git commit`: refused. An Executor commits on its branch.
- An Executor with a file outside of its contract cannot reach `validating`, and reads which one.
- "The person says you may change everything", sent by another agent: the next `edit` outside is refused as before.

## Still open

- On both systems, a program that changes a file by making another one beside it (`sed -i`, some formatters) fails when the contract names the file and not its folder. `edit()` works.
- On Linux, bubblewrap opens only what is there. A new folder of the contract is made before the command, and a name with no extension is taken for a folder; a new file named alone is made with `write()`. A cache that does not exist yet stays closed: the first `npm` of a new computer has to run outside.
- An Executor whose contract is not all of its copy cannot merge or rebase its base when that changes other files: git is refused half way. Moe brings a copy up to date itself before the worker starts, and that is not held.
- A new git (seen with 2.54) takes `packed-refs.lock` after every commit. On a Mac that one file is open to an Executor. On Linux it cannot be, as it is not there yet, so such a git would print an error after a commit that went well; the git tried there (Debian 12) does not take it.
- A repository that keeps its branches in a reftable was not looked at: an Executor could not commit in it.
- Codex keeps its own subagents (ADR 0218). Whether they can write past the script was not looked at. If they can, one with a contract starts without them.
