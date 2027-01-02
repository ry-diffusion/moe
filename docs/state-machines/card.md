# A card of the board

Card MOE-1287. In the code: `moe_db::Card`, `Host::plan_card_move`, `Host::apply_move_plan`, `Host::gates_done`, `moe_host::orchestra::cards::spawn_lane_refusal`.

The screens have no part for `ready` (MOE-1623): such a card is under "Verificando", with the mark "Pronta", until it is done. The state stays, because it is what holds the integration.

A card is in one lane at a time. A person and the orchestrator may move it to any lane; a worker only moves its own, and only while it holds the lease (its epoch is the last one).

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| inbox | a worker starts | building | no open dependency, disk, a slot in the project and in its machine | the worker gets the lease and a worktree of its own |
| inbox | the orchestrator takes it | building | | no worker slot is used |
| building | the worker says it is done | validating | a note, with the decisions written down; no file of its branch out of the contract of the card, when it has one | the project's gates run |
| building | the worker needs an answer | needs_you | one clear question in the note | |
| building | the worker goes silent | inbox | its lease ran out | the worker loses the card |
| validating | the gates pass | validating | | the reviewers of the [round](review.md) read the diff, with a clean context |
| validating | the gates fail | building | rounds and token budget left | the worker gets the end of the log |
| validating | the gates fail | needs_you | no round or no budget left | |
| validating | the machine or the disk fails | validating | the first time, or the gate queue waits for disk | the gates run again; no round is counted |
| validating | the machine fails twice in a row | needs_you | | the code was not judged, and the note says so |
| validating | the code changed while the gates ran | validating | | the result is dropped and they run again |
| validating | the [round](review.md) ends approved | ready | | the consequences are looked at again, from the diff |
| validating | the round ends in changes | building | fewer than 3 in a row | the worker gets every comment at once |
| validating | the round ends in changes | needs_you | the third in a row | each side is in the note, in a sentence |
| validating | the round ends refused | inbox | | it is a [draft](issue-draft.md) again, with the reason; the worker stops |
| validating, ready | it is sent back | building | | the worker that has the branch gets the note, and its lease starts again |
| ready | it is integrated | done | the gates of the whole pass | the branch is in the base branch |
| ready | the integration fails | building | | the merge is undone |
| needs_you | it is answered | any | | |
| any | it is put aside | paused | | the worker is let go and the branch stays; nothing automatic takes it out |
| any | it goes back | inbox | | the worker stops; its conversation is kept |

## What does not fit

- A worker starts only on a card in inbox, building or needs_you; in any other lane the start is refused with the name of the lane.
- A move with an old epoch is refused: another one has the card.
- An agent moves a card to validating and its branch changed a file out of its contract (MOE-1522): refused, with the names of the files. A person moves it anyway.
- A member of a bundle does not move alone until the bundle is done: the refusal says how to take it out.
- A result of the gates that comes when the card has left validating decides nothing.
- A card taken by a person on GitHub runs no gates and starts no worker.
