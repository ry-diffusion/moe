# The agent that leaves writes down the whole conversation for the next one (amends ADR 0017 and 0122)

Status: accepted
Date: 2026-12-26
Cards: MOE-1335, MOE-1334

## Context

A switch to another engine built its handoff from the transcript: at most 32 messages after the last compaction. The text of a compaction was thrown away, so a conversation that had compacted once lost everything before it. The 5-hour limit counted as reached at 99%, which left no room for one more turn of the agent that knew it all.

## Decision

1. **The summary of a compaction is kept** in its item (`Item::Compact::summary`), as Claude writes it. It goes whole into the handoff, up to 120 thousand characters, followed by what came after it.
2. **A switch waits for the agent that leaves** (`Session::leaving`). If it is there, has quota for one more turn, knows more than 15 thousand tokens and did not write a fresh summary, it compacts first, with the order to write for an agent that knows nothing. A turn that runs is stopped first; the next agent goes on with it.
3. **An agent with no compaction Moe can read** (Codex keeps its own, encrypted) is asked for the summary in a turn. Its answer becomes the summary of the item and leaves the conversation.
4. **The switch is never held.** An error, no quota, a second press or four minutes, and it goes on with the last summary kept and what came after.
5. **The 5-hour limit counts as reached at 97%** (`FULL_AT`), for the notice, the sleep and the switch. The other 3% are for that one turn. The weekly windows stay as they were.
6. **Who comes back takes up its own conversation.** The mark of a switch keeps the token of the conversation the agent of before has, with its account (`Item::Migrated::left`). A switch back to the same engine and account resumes it, if its file is still on the disk, and the handoff has only what happened meanwhile. Without the file it starts anew, with the whole handoff. Clearing the conversation or going back in time forgets the tokens.

## Options considered

- Sending the whole transcript to the next agent: rejected, five days of conversation do not fit in any of them.
- Keeping the summaries in a table of their own: rejected, the item is where the conversation was cut, and it is saved, copied and deleted with it.
- Making 97% a setting: left out until somebody wants another number.

## Consequences

- A switch of a big conversation takes about a minute and a half. The screen says for whom the agent writes.
- 3% of each 5-hour window is not used by ordinary turns.
- A phone that opens the page of the transcript with a compaction gets its summary too, some 30 KB.
- Going back to Antigravity starts a new conversation: its store is not looked into.
