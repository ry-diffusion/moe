# An agent another one started

Card MOE-1510. In the code: `moe_host::helper` (`helper`, `helper_is`, `helper_turn_done`, `stop_helpers`), the role `moe_core::HELPER`, and in a script `agent({name, prompt})`.

It is a session as any other, with a name and no card. Who started it is its parent, and only that one has it by its name.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| none | the parent asks with a name and a prompt | running | less than 8 of the parent are at work | it has the folder, the branch, the permissions and, if none was asked for, the model of the parent |
| running | it needs a permission | asks the person | | the person answers in its conversation, as with any other |
| asks the person | the person answers | running | | |
| running | its turn ends | done | | its last message is the answer; its agent goes and gives its memory back; the parent is told, unless it waits |
| running | its turn fails and is tried again, or waits for the plan of the account | running | | |
| running | its turn fails for good | failed | | what went wrong is the answer |
| running, asks the person | the parent is stopped | done | | its turn is stopped too |
| done, failed | the parent asks with the same name and another prompt | running | | it goes on from what it did before |

## What does not fit

- The parent asks for one that is running with another prompt: refused, it has to wait or give another name.
- A name the parent did not start: refused, though another session has one of that name.
- It asks for an agent, a card or a session of its own: refused. What it needs goes in its answer.
- The script of the parent ends before it: it goes on, and the script says how to wait for it again.
- Moe starts again: one that was running goes on as any session does, and the parent is told when it ends.
