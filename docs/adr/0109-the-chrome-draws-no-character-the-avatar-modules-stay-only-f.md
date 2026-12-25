# The chrome draws no character; the avatar modules stay only for the group chat and the transcript rollback (amends ADR 0108)

Status: accepted (amended by [ADR 0164](0164-no-character-is-drawn-anywhere-the-group-chat-shows-an-initi.md))
Date: 2026-12-19
Card: #732

## Context

Cards #626, #636 and #643 put a drawn character on the welcome screen and in the sidebar's footer. On 2026-12-18 the user asked for the character to leave the whole UI outside the transcript. ADR 0108 (card #734) already removed it from a session's messages but keeps the avatar code compiled: the rollback switch MOE_CHAT_LOOK=0 draws the transcript of before with it, and the group chat of the Chat tab (ADR 0090) still draws the Fujoshi's.

## Decision

1. No character is drawn in the chrome: the welcome screen has a title and its ways to start, and the sidebar's footer has a plain avatar (a small rounded square with the user's initials) beside the name and its context. 2. `avatar_stage::Slot` keeps only `Voice(session)`; the `Hero` and `Footer` places and what only they used are deleted. 3. `avatar.rs`, `avatar_art.rs` and `avatar_stage.rs` stay while the group chat and the MOE_CHAT_LOOK=0 rollback use them; card #755 deletes them, with the rollback, after the user approves the new look. 4. This amends ADR 0108 only by adding that the chrome has no character; its four points stand.

## Options considered

Deleting the three modules now: rejected, it would break the rollback ADR 0108 promises and change the group chat (ADR 0090) without a decision of its own. Keeping the character behind a disabled flag in the chrome: rejected, the user asked for it to go, and a flag is one more path to test. A logo in place of the welcome character: not asked for; the approved frames have none.

## Consequences

Easier: the footer and the welcome screen make no animated view, so an idle window has no avatar timer. Harder: none for the user; the stage's "lead" rule now only compares transcript avatars. Next: card #755 removes the modules and the rollback. Card #627 (rigged avatars) has no place left to show in the chrome.
