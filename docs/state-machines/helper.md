# An agent another one started

Card MOE-1510. In the code: `moe_host::helper` (`helper`, `helper_is`, `helper_turn_done`, `stop_helpers`), the role `moe_core::HELPER`, and in a script `agent({name, prompt, files, never})`.

It is a session as any other, with no card. The parent, who started it, says its task ("Reads the ADRs"), and Moe draws a person's name nobody else in the project has: it is "Davi · Reads the ADRs". The parent asks for it by the task or by the name, and everybody else by the name.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| none | the parent asks with a name and a prompt | running | less than 8 of the parent are at work, and the contract is one it may have | it has the folder, the branch, the permission mode, a contract and, if none was asked for, the model of the parent; its brief says who else is at work in the project, with the task and the files of each |
| running | it needs a permission | asks the person | | the person answers in its conversation, as with any other |
| asks the person | the person answers | running | | |
| running | its turn ends | done | | its last message is the answer; its agent goes and gives its memory back; the parent is told, unless it waits, with the answer when it has at most 4,000 letters |
| running | its turn fails and is tried again, or waits for the plan of the account | running | | |
| running | its turn fails for good | failed | | what went wrong is the answer |
| running, asks the person | the parent is stopped | done | | its turn is stopped too |
| done, failed | the parent asks with the same name and another prompt | running | | it goes on from what it did before |
| done, failed | the parent is archived, or 15 minutes passed since it ended | archived | archiving by itself is on, the person did not bring it back by hand, and it is not on the screen | in the pass of each minute; its name is free again |
| archived | the parent asks for it again | running | Moe archived it | |

## What it may change

Card MOE-1522. In the code: `moe_core::contract` (the rules), `moe_host::contract` (who gets which, where it is kept), `Hands::held` in `moe-adapters/src/script/hands.rs` (each step) and `script/held_shell.rs` (what a command writes, MOE-1537). A contract is `files`, files and folders of the project, and `never`, rules as the person's own. It is saved with the session, in `sessions.contract`.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| none | the parent asks with no files | no file | | it answers with what it would change |
| none, no file | the parent asks with files | some files | all of them are in the contract of the parent, and no other one at work in the folder has them | what the parent never does goes for it too |
| some files | the parent asks with no files | some files | the same | |
| some files | the parent gives others, with a prompt or, while it works, without one | some files | the same | it holds from the next step, and the agent is told |
| any | the person says the files, in its conversation (`SetContract`) | no file, some files | no other one at work in the folder has them; the contract of the parent does not count | what it never does stays; it holds from the next step, and the agent is told, or reads it with its next message when it rests |
| some files | another one of the folder gets one of them | the files that are left | it rests | it reads what it has in the next prompt of the parent, or in the refusal of a step |

| A step | Without a contract | With one |
|---|---|---|
| `edit`, `write` out of `files`, links followed | the rules of the person, then the mode | refused before both, in `bypassPermissions` too |
| any tool a script calls that `never` names, `moe.run` and the command of its task too | the rules of the person, then the mode | refused before both |
| `run_in_terminal`, `open_terminal_tab` with a command | runs | refused: it is the person's own shell |
| `$` that changes a file out of `files`, by any program | runs | starts, and the system refuses the write; the temporary folders and the caches of cargo and npm stay open |
| `$` that writes to `.git` | runs | refused by the system to a helper; the worker of a card writes what a commit on its branch needs |
| `$` where nothing can hold it: Linux with no bubblewrap or no user namespaces, Windows | runs | refused, with why and what to install. Never an open shell |
| `moe.run` with a shell operator in its arguments | runs in `bypassPermissions`, refused in the other modes | refused in every mode |

Only the script holds it, so an agent that has a contract works by the script whatever the person's setting says. An agy has no script: its contract is only told.

The worker of a card may have one too (`spawn_worker` with `files`); with none it may change all of its copy. It is kept in the log of the card, with what the person changed in it, so Autopilot starts it again with the same, and what its branch changed is compared with it before the card goes to validating ([card](card.md)).

## Called by its name

Card MOE-1516. A helper has the name that was drawn for it, and the worker of a card the name of who works on it. In one project:

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| any | the person writes "@Lia where are you?" in a conversation of the project | called | one agent has that name | the words go to her conversation as the person's; the agent of the conversation they were written in is not called |
| called | her turn ends | answered | | what she said is in the conversation where she was called, under her name |
| any | an agent sends a message to "@Lia" | | one agent has that name | she gets it with the name of who sent it, and answers the same way |

Two with one name: nobody gets it, and who called is told who they are. A name nobody has: the words are for the agent of the conversation, as any others.

## What does not fit

- The parent asks for one that is running with another prompt: refused, it has to wait or give another name.
- A name the parent did not start: refused, though another session has one of that name.
- It asks for an agent, a card or a session of its own: refused. What it needs goes in its answer.
- `files` with a pattern, an absolute path or `..`, and a rule of `never` that would refuse nothing: refused, with why, and nobody starts.
- `files` that another one at work in the folder has, or that the parent may not change: refused, with the name of who has it or what the parent may give. The person is refused only the first.
- The person gave it more than the parent has: the parent is refused its next prompt until it says `files` it may give.
- A contract that cannot be read, or a helper from before the contracts: it may change no file.
- An agent started by a Moe from before the contracts, still at work when Moe is updated: nothing holds it until its turn ends.
- The script of the parent ends before it: it goes on, and the script says how to wait for it again.
- Moe starts again: one that was running goes on as any session does, and the parent is told when it ends.
