# An agent another one started

Card MOE-1510. In the code: `moe_host::helper` (`helper`, `helper_is`, `helper_turn_done`, `stop_helpers`), the role `moe_core::HELPER`, and in a script `agent({name, prompt})`.

It is a session as any other, with no card. The parent, who started it, says its task ("Reads the ADRs"), and Moe draws a person's name nobody else in the project has: it is "Davi · Reads the ADRs". The parent asks for it by the task or by the name, and everybody else by the name.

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
- The script of the parent ends before it: it goes on, and the script says how to wait for it again.
- Moe starts again: one that was running goes on as any session does, and the parent is told when it ends.
