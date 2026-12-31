# The log book fills itself from what Moe already keeps, and nobody writes lines for it

Status: accepted
Date: 2026-12-31
Card: MOE-1548

## Context

The person asked for the page of the log book to be a timeline, as in another harness, where each agent appends a line per event to a file of the day. Moe already has the moves and the decisions of every card with their hour (card_events), and the files of docs/adr and docs/logbook have a day.

## Decision

GetDiary joins them when it is asked: cards that started, were done, wait for the person or were put aside, what was decided on them, and each file of the two folders on its day. Lines that only Moe has a use for (a card back from its checks, acknowledged consequences, diffs that were read, links to designs) stay out. A decision that a card took to a file is one thing, with the words of the file and the hour of the card. The page groups by day on the clock of who reads, and narrows by kind, by person and by words.

## Options considered

Lines written by the agents: costs tokens in every turn, depends on each one remembering, and says again what the card says. A table of its own: the same events twice, and nothing for what happened before it.

## Consequences

docs/logbook stays for what has to be told whole: incidents, investigations, what surprised. It has the last 1,000 things; what is older is in the cards. Who did it is known only for the worker of a card: nobody wrote down who decided or who put a card aside, and the page does not guess.
