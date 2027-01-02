# A conversation that goes to another computer

MOE-1610 and [ADR 0238](../adr/0238-a-conversation-moves-to-another-computer-in-two-steps-that-o.md). In the code: `moe-db/src/moves.rs` (what is kept), `moe_host::moving` (the steps), `Session::moving` (the lock). Each Host keeps its side: the same move is a row `out` in the origin and a row `in` in the destination. The window takes the package, the receipt and the proofs from one to the other.

Each event below but the falls is a command of the window ([ADR 0238](../adr/0238-a-conversation-moves-to-another-computer-in-two-steps-that-o.md), `moe-host/src/moving/serve.rs`), and needs control. The steps of a move that began are taken only from the window that leads it.

It is off until the setting `move_conversations` is `1`. Off, nothing goes from `none`; every other row of these tables holds.

## At the origin

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| none | ask | none | it may leave (below) | says what would stay, by name, and about how much would go; nothing changes |
| none | leave | packing | it may leave (below) | the conversation is locked, its agent that rests is stopped, and the plan is kept |
| none | leave | none | | refused, with why; nothing changes |
| packing | the package is ready | packed | | its size and sha256 are kept |
| packing | it cannot be made | undone | | what was made is deleted, the conversation is as it was, and why is said |
| packing | Moe opens again | packing | | locked. It is packed again when asked, or given up |
| packing | pack again | packing | nobody is packing it now | what was half made is deleted first |
| packed | pack again | packed | the package is there | the same answer: the package, its size and sha256, and what stays |
| packed | read a piece, from a place in it | packed | who asks is who began the move | at most 512 KiB of the package |
| packed | read a piece | packed | it is another device, whatever it may do | refused |
| any other | read a piece | the same | | refused |
| packed | close, with the receipt of the destination | moved | the receipt is of this move and this package | on the disk first; then the package and the hidden ref are deleted, and the **proof of closing** is given |
| packed | close, with another receipt | packed | | refused |
| packing, packed | give up | undone | nobody is packing it now | on the disk first; then the package and the hidden ref are deleted, the conversation takes messages again, and the **proof of giving up** is given |
| moved | close again, with the same receipt | moved | | the same proof |
| moved | the destination says it opened | settled | | |
| moved, settled | give up | the same | | refused: to bring it back is another move |
| undone | give up again | undone | | the same proof |
| undone | close | undone | | refused |

## At the destination

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| none, arriving | put a piece | the same | it begins where the last one ended, all of the package fits on the disk, and it is not bigger than it was said to be | it is written at the end of the package; the answer is how much is here |
| none, arriving | put a piece that begins elsewhere, or an empty one | the same | | nothing is written; the answer is how much is here |
| waiting, open, undone | put a piece | the same | | refused |
| none | receive | arriving | the package is for this Host, whole, and everything in it is as it says; there is room on the disk; the project is of the same repository | what will be written is kept first; then the code, the file of the engine, the uploaded files and the conversation are put in their places |
| none | receive | none | | refused, with why; nothing was written. A package that is not as it should be is deleted, and is carried again |
| none | give up | none | | the package, if one came, is deleted |
| arriving | all is in its place | waiting | | the conversation is there, locked, with its new key; the package is deleted; the **receipt** is given |
| arriving | something fails | none | | what was written is taken back; the package stays, to try again |
| arriving | Moe opens again, and receive or give up is asked | none | nobody is receiving it now | what was written is taken back; then it is received again, or it ends there |
| waiting | receive again | waiting | | the same receipt |
| waiting | open | open | the proof of closing | it takes messages |
| waiting | open | waiting | with no proof, or another | refused |
| waiting | give up | undone | the proof of giving up | the conversation and the file of the engine are deleted; the working copy and its branch too, when nobody changed them |
| waiting | give up | waiting | with no proof, or another | refused |
| undone | give up again | undone | the proof of giving up | what the first did not finish deleting is deleted; when it did, nothing |
| undone | give up again | undone | with no proof, or another | refused |
| undone | receive, open | undone | | refused |
| open | open again | open | | nothing |
| open | give up | open | | refused |

## Who leads

In the memory of each Host, by move. It keeps two windows from doing the same work and saying two things; what keeps two computers from answering is above.

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| nobody | a window leads | that window | no step of it is at work | |
| nobody | the conversation begins to leave | the window that asked | | |
| a window | the same window leads again | the same | | its steps are taken from its new connection, when the old one fell |
| a window | another window leads | the same | | refused |
| a window | it says that it does not lead any more | nobody | | |
| a window | its connection ends, or it asks for nothing in 60 seconds | nobody | no step of it is at work | |
| any | a step from who does not lead | the same | | refused |

## The conversation

| Row of the move | It is | Takes messages, starts an agent, is cleared, rewound, deleted or sent to another engine |
| --- | --- | --- |
| out: packing, packed | leaving | no |
| out: moved, settled | moved | no, for good |
| in: arriving, waiting | waiting | no |
| in: open; any: undone; none | as any | yes |

It can always be read, and a fork of it is another conversation.

## What falls where

| It fell | Origin | Destination | How it goes on |
| --- | --- | --- | --- |
| while packing | locked | nothing | pack again, or give up |
| while the package is carried | locked | nothing | carry the rest, or give up |
| while receiving | locked | arriving | receive again, or give up on both |
| before closing | locked | waiting | close and open, or give up at the origin and then at the destination |
| after closing, before opening | moved | waiting | close again gives the same proof, and it opens. There is no way back from here |
| after opening | moved | open | say it to the origin |

Between closing and opening nobody answers. At no row of this table do two answer.

## What may leave

A conversation of the person, in the folder of a repository that has an origin address and a commit. It waits, with what it waits for, while there is: a turn, an agent that starts or is attached again, a compaction, a message in line or one Moe is to send again, a question or permission with no answer, a task or a terminal, a watch, a helper at work, its text still being read, or a merge, rebase, cherry-pick, revert or bisect half done in the folder. One of an issue, an orchestrator, a helper, a member, a side chat, a group or the Hub does not leave.

With the engine on another account, or one of the two accounts not known, it leaves only with the person's answer.

## What does not fit

- Moe opens after an end that it did not finish cleaning: it deletes then what that end should have. A package or a half of one that is of no move that goes on is deleted after 7 days.
- Two that ask to move the same conversation: one begins, the other is refused.
- A step asked for while the same move is at work in this Host: refused, and it can be asked again.
- A number of a move that is not one: refused before anything is read.
- The file of the engine exists at the destination: it is not touched. The move is refused, and may be received with words alone.
- The branch exists at the destination: it is not touched. The working copy has another name of branch.
