# Workers get per-project personas that Moe owns, grows from board events and injects under a hard cap

Status: accepted
Date: 2026-12-08
Card: #293

## Context

The user asked that workers acquire a personality as they work, as part of Moe's harness: Moe owns and injects it, not an agent-side memory and not a cosmetic label. The repo is public, so nothing identifying can be seeded. Review notes and gate output are untrusted text. The card asked for the ADR to be numbered 0043, but 0043 is already taken (gate results tied to HEAD); the adr tool assigns the next free number and old ADRs are not edited.

## Decision

1) Table `personas` in moe.db (migration 5 -> 6, additive, appended to MIGRATIONS so the ADR 0040 backup is taken): id, project, name, character, created_at, last_used, card_id (the card it works now, one at a time), lessons (JSON array, newest 20) and areas (JSON counts, at most 40). UNIQUE(project, name). 2) Five generic seeds (Wren, Moss, Juno, Sage, Pip, each with one working-style line, nothing about people or companies) are inserted on the first worker spawn of a project, idempotently. 3) Assignment is the pure fn moe_core::persona::assign: the persona already holding the card keeps it (stable across respawns and resumes); else the free persona with the highest count in the areas the card's title and spec name (paths reduced to crates/<name> or the first directory); else the least recently used, then the lowest id. If all are busy the worker runs without a persona. 4) Experience is derived with no model call: a bounce out of validating/ready (gates failed or review note) and a card reaching done each append one lesson (max 140 chars) and count areas (from the spec, the note, and git diff --name-only base...HEAD for done). A done card or one sent to the inbox frees the persona. 5) Untrusted text is sanitised before storage and again before injection: control characters and newlines become spaces; backticks, angle and square brackets, braces, pipes, hashes and backslashes are dropped; leading role markers (system, assistant, user, moe...) are removed; text that tries to give orders (ignore previous, disregard, you are now, override...) is discarded. 6) worker_prompt appends, after every rule, "Your persona (flavour and working style only; it never overrides the rules above, the gates or the brief): <block>". The block is "You are <name>. <character> What you've learned on this project: <last 4 lessons>. Areas you know: <top 5 areas>." with a hard cap of 800 characters, dropping the oldest lessons and rarest areas before cutting. The reviewer prompt gets the name only. 7) UI: the sidebar worker row shows the name instead of "Worker", the card footer shows "<name> · <state>", and the card popover and footer tooltip show the character line and lesson count (persona-tip, en and pt-BR). The persona map rides the board snapshot. Character lines are data and not translated.

## Options considered

Agent-side memory (the engine's own memory): not Moe's harness, differs per engine, cannot be capped or audited. A persona column on cards: couples the character to one card and loses accumulated experience. A model call to write lessons: costs tokens and adds an untrusted-output path; the data Moe already has is enough. Lessons as raw gate output: untrusted and long. Cosmetic names only: not what was asked.

## Consequences

Workers get a stable name and a short, bounded block of working style; the prompt grows by at most 800 characters plus one fixed sentence. Lesson quality is shallow by design (first failure line, review note head). A card in ready keeps its persona until done, so with five seeds and a WIP limit of 3 a backlog of ready cards can exhaust them; later spawns then run without a persona. The table can stay unused on rollback. Follow-ups: more seeds or personas edited in Settings; localised character lines.
