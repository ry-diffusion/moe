# A conversation that goes to another computer

MOE-1610 and [ADR 0238](../adr/0238-a-conversation-moves-to-another-computer-in-two-steps-that-o.md). In the code: `moe-db/src/moves.rs` (what is kept), `moe_host::moving` (the steps), `Session::moving` (the lock). Each Host keeps its side: the same move is a row `out` in the origin and a row `in` in the destination. The window takes the package, the receipt and the proofs from one to the other.

Each event below but the falls is a command of the window ([ADR 0238](../adr/0238-a-conversation-moves-to-another-computer-in-two-steps-that-o.md), `moe-host/src/moving/serve.rs`), and needs control. The steps of a move that began are taken only from the window that leads it.

It is off until the setting `move_conversations` is `1`. Off, nothing goes from `none`; every other row of these tables holds, and the list of the moves tells all there are. Off and with none, it is refused.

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

The list of the moves is answered only when each conversation that was asked to leave before it is `packing` or was refused. When that takes more than 10 seconds the Host says it is busy, and the window asks again.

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
| a window | its connection ends, or it asks for nothing in 60 seconds | nobody | no step of this move is at work | |
| a window | the same, while a step of this move is at work | the same | | it may lead again from a new connection, whatever other moves it leads |
| any | a step from who does not lead | the same | | refused |

## The window

In `moe-ui/src/moving.rs`. It keeps nothing of a move on its own disk: after any fall it asks both Hosts where they are, and decides from that alone. What it carries is dropped when the next request leaves. Each step is asked for when the one before was answered.

| Step | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| before | go | leave | both said how it would go, and nothing has to be waited for | |
| before | 2 seconds went by | before | the origin has something to wait for, or the line to it fell | it is asked again, so the question is of now |
| before | the question is closed | | the person did not say to go | nothing began, and nothing is kept |
| before | one of the two is not reached, or its switch is off | before | | nothing can begin from what they said before; when both are there they are asked again, and the person says again what goes |
| leave | the question is closed | leave | | the move goes on: its card, over the box of the conversation, has the way to stop it |
| leave | give up | give up | | after the origin answers |
| leave | the origin has the package | lead | | |
| leave | the origin refuses | before | | the person is told why: in the question, or in a notice when that one was closed or is of another conversation by now |
| lead | both Hosts let it lead | look | | their lists are asked for again |
| look | both lists came | pack | origin packing or packed; destination none or arriving | |
| look | both lists came | receive | origin packed or moved; destination waiting | |
| look | both lists came | settle | origin moved; destination open | |
| look | both lists came | give up | origin undone, or the person gave up before it closed | |
| look | both lists came | stopped | they do not fit together | the person is told |
| pack | the package is there | carry | | asks the destination how much it has |
| carry | a piece was written | carry | some is missing | reads the next from there |
| carry | all is there | receive | | |
| receive | the receipt | close | the person did not give up | from here there is no way back |
| close | the proof of closing | open | | |
| open | it opened | settle | | |
| settle | the origin knows, or refuses | ended | | it goes on there |
| give up | the proof of giving up | drop | | |
| drop | the destination let it go | ended | | it stays; a folder somebody changed there is said |
| any but leave | a Host is busy, or asked for fewer requests | the last step that may be asked for again | | 2 seconds later |
| any but leave | a Host says this window does not lead, or that the step does not fit | lead | at most 5 times | 2 seconds later |
| any | the line to one of the two fell, or it left the account | away | | what was asked of it is not waited for; one that is in the account again is known by the id of its Host |
| away | both are reached; to give up, the origin is enough | lead | the origin has the move | |
| away | the origin is reached and never began it | before | | the person is told that it did not go |
| away | the origin is reached and has it: only its answer was lost | lead | | the question is closed, as with the answer |
| before | the origin has the move after all: the request came late | left in the middle | | the person is not told any more that it did not go; they finish it or give it up |
| lead | another window leads | stopped | | the person is told |
| any but leave | another refusal | stopped | | it does not lead any more, and the person is told |
| stopped | finish, or give up | lead | | |
| before close | give up | give up | | after the answer to the step at work |

While a step is at work, who leads is said again to both every 20 seconds. Where another window leads, the list is asked for again every 20 seconds, for no Host tells that a window went away.

A window that opens tells of each move that no window ended, and offers to finish it or to give it up. One that is moved at the origin and open at the destination is not one of these: it ended, and only the origin was not told.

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
