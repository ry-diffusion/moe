# The live conversation in the Rune app: shared words, rows with stable keys, and pictures asked for by what is on screen

Status: accepted
Date: 2026-12-24
Card: MOE-1102

## Context

Stage 3 of the Rune migration (ADR 0135) asks that a running session show in the new app what it shows in the current one: text as it comes, steps, diffs, pictures, runs, sub-steps. The rules for what a step, a group of steps, a thought, an error or a run says lived in moe-ui, which depends on GPUI. The owner wants the look of the current app (2026-12-24), and text that is being read must never move when something new arrives. MOE-1193 asks for behaviour to be tested in the model, without a window.

## Decision

1. What the conversation says is shared, not copied: the words and the grouping rules move to moe-core (`steps`, `say`, `present`, `moe_cards`, `tasks/card`, `group_chat`) and moe-proto (`rows`), and moe-ui re-exports or calls them. The current app stays the default and its output does not change.
2. How it looks is copied as values into moe-kit (`talk.rs`, `values.rs`), as ADR 0149 did, with rows in the table that compares them with moe-ui. moe-kit still does not know moe-core: callers hand it words, fenced code and icon paths.
3. Rows are derived in the model from the items the Host sent. A row's key is the Host's index of its first item, so neither a new item nor an older page renames a row, and a revision moves when anything but an append happens. The list sticks to its end only while the end is on screen; otherwise nothing above or on screen moves.
4. The window tells the model which rows are on screen and whether the first one is near; the next tick asks for the pictures of those rows and for the page above. A picture is decoded off the model, by an effect.
5. Runs are asked for again only while one in the open conversation goes on. A still conversation asks for no frame and no read.
6. After a reconnection the new page is merged over what is held, so the pages read before stay. If more than a page arrived while the link was down, the older ones are dropped and are read again when the person scrolls to them.
7. The messages that wait for the agent are read with `GetComposer` when the session changes, after something is done to one of them, and every two seconds while there are some. No event tells of them (ADR 0143). A Host that refuses the read is not asked again for that conversation.
8. A group chat has its own rows over all the width, with the rules of `moe_core::group_chat`. A participant is shown by an initial, not by a drawn character.

## Options considered

Copying the rules into moe-rune: quicker, but the two apps would drift until the GPUI one goes. Making moe-kit depend on moe-core: fewer arguments, but the kit would know the product. Keys by position in the held window: every row would be renamed when an older page arrives, and the reading position lost. Asking for every picture of the page at once: simpler, but a long conversation would fetch and decode what nobody sees.

## Consequences

A change to what a step says is made once, in moe-core, and shows in both apps. The two sets of measures are kept equal by the table's test until moe-ui goes.

Not in this stage, each with its own card: fork, rewind, retry, edit, cancel a run or open it in the terminal, find in the conversation, the plan and chapters panel, opening an artifact, the large picture, downloading or opening a file, the level of detail, the pull request notice. Answering a permission or a question belongs to the composer.

`GetBlob` answers for a picture of a conversation that was not saved yet, because a client asks for it as soon as its step is on screen. Its scope does not change (ADR 0064): the window reaches the Moe of this computer with control and shows pictures; paired with another machine it only reads, so there a picture says that it is not available, and the runs say only what the conversation tells.

The protocol does not send that a background task woke the agent after its turn (so nothing says that it works then), or the size of a picture that was delivered as a file: the screen does without them instead of guessing. A queued message says how many pictures and files it has, not which, because that is all the Host sends. One queued from another window shows at the next change of the session.

Since MOE-1179 the Host also sends when the turn started, why a session failed and, with each page, the artifacts, the sizes of the pictures and which messages have a copy of the files. The conversation (MOE-1217) shows them where the current app does. No event brings what a page says besides its items, so an artifact or a picture that comes live makes one read of the page of that item, and nobody waits for it. Whether a message has a copy is read again when the person is asked about going back to it. A Host from before that sends none of it, and the screen is as it was: no time, the row of the artifact with its button, the default room for a picture, and going back with the files offered and refused by the Host. It is known by `last_activity`, which came with the same version.

Taking a queued message back to edit it and replying in a group chat come with the composer (MOE-1103), and so does "X is typing", which the current app draws there. The list of the members of a group comes with the group chat of stage 7 (MOE-1106). A press on a piece of a design opens the Design tab once there is one (MOE-1105). The logo of a project comes with MOE-1179.
