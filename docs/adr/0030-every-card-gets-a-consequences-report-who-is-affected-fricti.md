# Every card gets a consequences report (who is affected, friction 0–5 per axis) before work and before integrate

Status: accepted
Date: 2026-12-02
Card: #153

## Context

Blast radius (moe-core blast_radius, opt-in in Changes) scans code after a change for references and risky edits. It doesn't say who is affected (users, other projects, parallel cards, people who must act) or how disruptive a change will be, and it runs too late to change the plan. FSD (ADR 0029) needs a risk input for the council and a reason to stop for the user.

## Decision

Add a consequences report per card:
- Who is affected: users, features and screens, dependent projects, overlapping running cards, existing user data/settings/transcripts, people who must act.
- Friction scored 0–5 on five axes, each with a reason: breaking/migration, UX disruption, coordination, review/test effort, rollback difficulty.
- Suggested mitigations.
It is computed by a cheap model off the UI thread when a card is created or its spec changes, and again on the diff before integrate (reusing blast_radius for the code facts). It is cached per card revision, shown as a section and a low/medium/high badge, and included in the worker brief. A max axis ≥ 4 or an irreversible impact sends the card to needs_you before it starts, unless FSD's council decides it.

## Options considered

Extend blast radius only: code-only and post-hoc. Ask the worker to self-assess: biased, and too late. A single overall score: hides which kind of friction matters.

## Consequences

One extra cheap model call per card revision and one before integrate. Overlap detection with running cards needs the files each card touches (from briefs and diffs). The thresholds will need tuning; they start conservative.
