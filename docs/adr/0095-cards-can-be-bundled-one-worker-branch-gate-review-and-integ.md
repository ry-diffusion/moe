# Cards can be bundled: one worker, branch, gate, review and integrate for a set of inbox cards (amends ADR 0019, 0051, 0052, 0085)

Status: accepted
Date: 2026-12-15
Card: #696

## Context

A card takes about 7 h end to end and most of it is waiting: each card passes alone through a consequences report, the council, a spawn, a gate of about 40 minutes, a diff reading and an integrate. Cards of one set (a screen split in steps, sibling cards on the same files) pay that several times and conflict with each other (#683, #701 and #703 needed three merges each). The user asked for something like feature sets that gather everything of one set to do at once. The name chosen is "Pacote" (en: bundle).

## Decision

1. Data (moe-db, schema 10, ADR 0040): `cards.pack_id` (the bundle a card belongs to) and `cards.bundle` (this card is a bundle), both additive; every existing card keeps NULL/0 and behaves as before. A bundle is an ordinary card, so WIP counts it as one (only the bundle has a session) and its lane, lease, branch and gate are the card's own.
2. Membership: 1 to 6 members (`MAX_MEMBERS`), cards of the bundle's project, in the inbox with no worker, not bundles, in no other bundle. Only the orchestrator creates and changes bundles, with the MCP tool `board_bundle` (create: title + cards; change: bundle + add/remove; add only while the bundle is in the inbox) or `board_add`'s `bundle` field. A worker, reviewer, bot or untrusted caller is refused.
3. Members stay visible with their own spec and log but never run alone: Autopilot does not pick them, `spawn_worker` and `integrate` refuse them with the way out, and `board_move` of a member is refused (by the database, the Host cache and the MCP path) until the bundle is done; the way out is to move the bundle or to `remove` the member first. They get no consequences report of their own.
4. Dependencies (ADR 0019): the bundle's dependencies are derived, the union of its members' dependencies that are not members, kept in `card_deps` so every reader sees them; setting them on the bundle is refused. Any dependency write that would make a bundle wait for itself through a chain of outside cards is refused and rolled back, at creation and on later writes.
5. Report and brief: the bundle's spec is the orchestrator's text followed by each member's title and spec, so one consequences report covers them together. The worker's brief is the bundle's brief and decisions, then each member in order with its own decisions, and asks for one commit per member ("card #N") and a `complete: #A, #B` line in the note of the move to validating. The reviewer is told to check each member's checklist.
6. Gate and integrate (ADR 0051, 0052): one gate and one integrate for the bundle. When it lands the bundle moves to done, the members listed as complete follow it to done, and the others leave the bundle and wait in the inbox with a note. Without a `complete:` line every member counts as complete (the gate and the reviewer checked each one) and the log says so.
7. Sensitive diff (ADR 0085): the hold and the decision belong to the bundle: one `leu o diff #<bundle>: ...` releases it; a decision naming a member does not.
8. MCP compatibility: `board_list` keeps every field it had. A bundle adds `bundle: {members: [{card, title, lane}]}` and a member adds `bundle_of: <id>`; other cards are unchanged.

## Options considered

- Members as plain dependencies of one card, with no data model: the orchestrator juggled it by hand (it rewrote scopes in the log) and nothing stopped a member from starting alone, so the work was paid twice. Rejected.
- A "feature set" with its own table and lanes: more schema and a second board model. A bundle as a card with a `pack_id` on its members reuses the lanes, lease, gate and WIP as they are. Rejected.
- Moving every member's lane together with the bundle: members would carry stale leases and gates and a partly done bundle could not return its unfinished members. Members stay in the inbox until the bundle lands. Rejected.

## Consequences

One worker, gate, review and integrate for a set, and no conflicts between its members. The review is larger, so the limit is six. The pack_id column stays after a revert and leaves bundles as orphan cards to clean by hand; the pre-migration backup of ADR 0040 covers the rollback. The board screen for bundles is a separate card (#697): until it lands a bundle shows as a plain card and its members as inbox cards. A bundle never retries members on its own: an incomplete member goes back to the inbox and the orchestrator decides.

### Update (card #865): cards the consequences gate parked

A card in `needs_you` with no worker (no session, no lease) whose note is the very question the consequences gate asked for its current spec's report may join a bundle; it leaves `needs_you` for the inbox as part of the join, its log stays. Any other `needs_you` card is refused with its own reason. The gate's code path for single cards is unchanged. A bundle's gate report is its own with each axis raised to the worst of its members' reports (irreversible when one is), so starting it needs the `acknowledged` the highest member would.
