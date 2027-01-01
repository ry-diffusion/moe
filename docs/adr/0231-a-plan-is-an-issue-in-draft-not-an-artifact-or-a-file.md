# A plan is an issue in draft, not an artifact or a file

Status: accepted
Date: 2027-01-01

## Context

ADR 0229 made a plan an artifact that waits for the person, and the same day plans became files in docs/plans. The same work was then told in three places (the file, the artifact and the issue), and one of them was always old. The person asked for one: 'planos serem issues em draft, para unificar todo o sistema'.

## Decision

A plan is an issue with the mark `draft` (cards.draft, with cards.answer and cards.part_of), a mark on a card of the inbox and not a lane. Nothing starts a draft: spawn, queue, autopilot, bundle, integrate and every move refuse it in moe-db, under all callers, and only the person's yes takes the mark off. Work of several parts is an issue with parts: the yes to the whole is a yes to each part that was there, it is the parts that start, and the whole is done with the last. Writing an approved issue again makes it a draft again, unless somebody works on it. The plan beside the conversation stays as the way to see and answer it: artifact with plan and card shows the issue's own text, and its answer goes to the card. docs/plans and docs/specs are no longer pages of Moe; what was in them becomes issues. The states are in docs/state-machines/issue-draft.md. This amends ADR 0229: who may say yes and what weighs stay as there.

## Options considered

A lane of its own for drafts: a Moe from before it would not know the lane and hide the card. Keep the files and link them to an issue: two texts to keep equal, which is what failed. Refuse drafts only in the tools of agents: the line, Autopilot and the board start cards too, so the rule is in the database.

## Consequences

One place to read and answer. The text of a plan is no longer in the repository: it is in Moe and, where the person publishes issues, on GitHub; only decisions (docs/adr), the log book and the state machines stay as files. An older phone shows a draft as a common card of the inbox, and its start is refused by the Host. A part added after the yes waits for a yes of its own. Answering from the page of the issue itself is not there yet (MOE-1589).
