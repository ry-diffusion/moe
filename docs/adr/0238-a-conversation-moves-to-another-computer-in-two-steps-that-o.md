# A conversation moves to another computer in two steps that only its origin decides

Status: accepted
Date: 2027-01-02
Card: MOE-1610

## Context

MOE-1610, part of MOE-1607. The person asked for one Moe on every computer, and to take a conversation from one to another whole: what was said, what the engine remembers, and the code with what is not committed yet. Two Hosts never talk to each other: the window is connected to both (ADR 0233) and a hub only passes bytes along (ADR 0192). So whatever leads the move may fall, or be closed, between any two steps. What may never happen is two computers answering the same conversation. A test with invented conversations showed that each engine takes a conversation up again from one file under the same id, and that Claude refuses one of another account.

## Decision

1. Who decides. The window leads; each Host keeps its own side of the move in the table moves and trusts nothing it is told without a proof. The origin alone decides how a move ends, once: it closes, or it gives up. This is a commit in two phases with the origin as the coordinator.

2. The proofs. When it packs, the origin draws two secrets and puts only their sha256 in the package. Closing gives the first one away, after the origin wrote, to the disk, that the conversation moved. The destination opens only with it. Giving up gives the second, and a destination that is ready lets go only with it. So the destination cannot open before the origin stopped, nor drop what the origin already gave away, whatever the window does or when it falls. A package also names the one Host it is for, by an id each Host draws for itself, so it cannot be opened in two places.

3. Nothing in between answers. A conversation that is leaving, that moved or that waits is locked in the Host: no message goes out, no agent starts or is attached again, and it is not cleared, rewound, sent to another engine or deleted. The lock comes from the same rows, read together with the conversations when Moe opens: if one cannot be read, neither is. To fall between closing and opening leaves both locked, and every step may be asked for again with the same answer.

4. Keys. The conversation has a new key at the destination, and both sides keep the other's. Coming back is another move, with another key: the old row at the origin stays as it is, read only.

5. What leaves. Only a conversation of the person (role chat), with nothing at work: no turn, message in line, question without an answer, task, terminal, watch or helper. One of an issue, an orchestrator, a helper, a group and the Hub stay. The folder has to be of a repository with an origin address and a commit, with no merge or rebase half done. Nothing is stopped by itself but the agent that rests.

6. The package is one file, in a folder of Moe's that only its owner reads (0700, and 0600 for the file): a list with the name, size and sha256 of each part, then the parts. They are the conversation, its pictures and uploaded files, the one file of the engine, and a git bundle of a hidden ref, refs/moe/moves/<id>, with what is not committed, over the commits the destination said it has. It is deleted when the move ends either way, and is never in the log. What git ignores never goes; neither does what is inside a repository in the repository. Both are listed by name.

7. At the destination the package is data from outside. Its size and sha256 are checked before it is read, and every part before anything is written. No name in it becomes a path: each part is of a known kind, the key, the folder and the branch are chosen here, and the place of the engine's file is made again from the id. The engine's file has to say the same id where it says one (Claude, Codex). Git reads the bundle with its own checks on and the project's hooks off.

8. Where it is put. The code goes in a working copy of its own, in Moe's folder, on the branch it had, or on a new name when that one exists there; what was not committed is not committed there either. The main folder of the project is not touched, and no file that exists is written over. The plan of what will be written is saved before the first write, so a fall at any point can be cleaned and done again.

9. With words alone. When the engine is not there, or its file is not found, or is already at the destination, or the person chose it, the conversation goes with the summary that a change of engine already makes (ADR 0017), and it is said with the next message.

10. Accounts. When the engine is on another account there, or one of the two is not known, the move does not start without an answer of the person: whole, or with words. The question and the answer are kept on both sides. Moe never passes --allow-account-switch by itself.

11. Writes of the table moves are on the disk before the answer leaves (synchronous FULL for them alone): with the setting of ADR 0040 a loss of power could take back a closing whose secret was already given.

12. It is off until the setting move_conversations is on. Off, no move begins; one that began can still be ended, and the locks hold.

## Options considered

One Host sends to the other: they do not know each other, and ADR 0192 keeps the hub from reading. The destination opens by a word of the window: a window that falls, or asks twice, leaves two that answer. A lease with a time, as the cards have: two clocks, and a computer that slept would think it still has it. The same key on both: lists of the window know a conversation by its key (ADR 0233). A tar with the files: names of the package would become paths. Copying the code into the project's folder: it may have work of the person. Deleting at the origin: nothing could be recovered.

## Consequences

A destination whose origin is gone for good stays locked: the conversation is read there and a fork of it goes on, but it does not open. Coming back to a computer with Codex or Antigravity finds the old file of the engine there and goes with words; Claude does not, because its file is in a folder named after the working copy. What was staged and not committed arrives as not staged. Stashes, other branches, the saved points of each message (ADR 0020) and the saved Views stay at the origin. The origin keeps its folder, its branch and the engine's file as they were. A Moe from before this, opened on the same database, does not know the lock. The states are in docs/state-machines/move.md. This is the base (a); the commands and the window (b) and the screen (c) come after.
