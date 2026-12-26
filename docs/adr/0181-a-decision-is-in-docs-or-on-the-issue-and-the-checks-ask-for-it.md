# 0181. A decision is in docs or on the issue, and the checks ask for it

Status: accepted (2026-12-25)

## Context

Decisions were kept in five places: the ADRs, the log of the issue, the record of the council, the answers in a conversation and the settings of the project. A person who asked "why is it like this?" had to know where to look, and what a worker decided alone was often written nowhere.

## Decision

- A decision about one piece of work is on its issue (`board_decide`). One that holds for the project is a file in `docs/adr` (`adr`). There is no third place.
- A worker's move to the checks is refused while neither exists. The note of the move may name the file in `docs/`, or say "no decision" (or "sem decisão"): that nothing was decided is said, not guessed. What Moe writes in the log by itself (a report acknowledged, a diff read) does not count.
- The orchestrator and the person are not asked: they are the ones who decide.
- The documents of a project are read in the app under "Docs", from `docs/{adr,specs,plans,logbook,state-machines}`. A folder is born with its first document. The part is folded until it is opened, because the conversations are under it.
- The app reads only what git lists for the project (tracked, or new and not ignored), never through a link that leaves it, up to 1 MB and only text.

## Options

- Read the branch for a new file in `docs/adr`: certain, but one more git call in every move, and it cannot tell "nothing was decided" from "nobody wrote it".
- A field "decision" in the move: one more thing for each engine to learn, when the note is already asked for.

## Consequences

A worker that forgets gets one refusal that says what to do, and moves again. The words are matched, so a careless "no decision" passes: the reviewer reads the diff and can send it back.
