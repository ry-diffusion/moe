# Cards are written by their project's code, MOE-1099, and the number stays the id

Status: accepted
Date: 2026-12-24
Card: #1123

## Context

Moe wrote every card as `#1099`. A number alone does not say which project it belongs to, and `#1099` reads as a GitHub issue or PR next to real ones. The user asked for Jira-like codes, coloured in the chat, and accepted that this breaks compatibility. Agents, notes, branches and old conversations are full of `#1099`, so what is already written must keep finding its card.

## Decision

1. The code. A project has a code of 2 to 5 letters A to Z, unique in the Host, and a card is written `<CODE>-<id>`. The id does not change. `moe_core::code` is the only place that reads or writes one; the Host, the tools, the current app and the Rune app use it.

2. What is accepted. `MOE-1099`, `moe-1099`, `#1099` and `1099` are the same card wherever a person or an agent names one. A code that is not the card's own is refused with the reason, never answered with the card of that number. In running text a bare number is not a card and the letters must be capitals (`utf-8` is a word).

3. Storage. Table `project_codes(project PRIMARY KEY, code UNIQUE)`, migration 13, additive. Existing projects get a code from their folder's name, the one with the most cards first and the oldest on a tie, so that a leftover entry of a few cards does not take the obvious code; a new one gets it with its first card or when the projects are listed. A suggestion that is taken is replaced by another; a code a person typed that is taken or invalid is refused (`code_taken`, `code_invalid`). Renaming a project does not change its code. After an edit the old letters stop finding cards; the number still does.

4. Colour. It comes from the project's folder, one of the eight in `moe-kit` (`code_pill`), each at 4.5:1 or more on its chip in both themes, which a test checks.

5. Output. Tools, notices, notes, prompts, session titles and messages to workers write the code. Numeric JSON fields (`"card": 1099`) stay, with `code` beside them.

6. Branches. A new card works on `moe/MOE-1099`. A card that has a branch keeps it, and the worktree folder stays `card-<id>`: the branch is the name people read, the folder is a key that caches, gates and running workers hold.

7. Versions (ADR 0016). The surface of the tools gets its first declared version, 2.0.0 (`moe_mcp::TOOLS_API`, in `_meta["moe/api"]` of `initialize`): the text of the answers and the names of new branches changed meaning. What 1.x sends and the numeric fields it reads still work. The protocol stays v1: `CardView.code`, `ProjectsReply.codes`, `EditProject.code` and the two reasons are additions, and an old client ignores them. The plugin API does not change.

8. The Rune app. In the words of a conversation, an agent's or a person's, the code of a card that exists is a chip: hover shows the title, a click, Enter or Space opens a small dialog with title, state and project. `#1099` is a chip only when that card is in the conversation's project. Code blocks, inline code, addresses and written links are left alone.

## Options considered

- Number the cards of each project from 1: nicer codes, but every old reference, branch and numeric field would point at another card.
- Compute the code from the folder name each time instead of storing it: two projects can have the same initials, and a renamed folder would change the code of every card.
- Colour from the code: editing the code would change the colour a person already knows.
- Rename `card` in the tools and in the protocol to a string: every client and every agent prompt breaks at once, for no gain over a field beside it.
- Protocol v2: nothing is removed from v1, so there is nothing for a second version to do.
- Rename the worktree folder too: running workers, caches and gates are keyed by `card-<id>`.

## Consequences

What breaks: a script that reads `#1099` or `card #1099` out of a tool's text, a notice or a note; a script that takes `moe/card-<id>` as the branch of a new card (read `branch` from the card instead); a project whose code is edited leaves its old codes in old text without a card.

The code is edited through the protocol (`EditProject.code`). The current app shows codes and has no field to edit one; the settings screen of the Rune app will.

The Rune app reads every card once after the list of sessions and follows `CardChanged`. If that read is refused, codes stay plain words. When there is a board screen, the click goes there and the dialog goes away.
