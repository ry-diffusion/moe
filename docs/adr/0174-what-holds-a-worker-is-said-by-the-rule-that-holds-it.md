# What holds a worker is said by the rule that holds it

Status: accepted
Date: 2026-12-25
Card: MOE-1233

## Context

The machines page of the new app showed limits and names, and nobody could tell from it why a worker did not start: a computer no project uses had a limit that changes nothing, another one was over its limit, and a card waiting for a place said nothing at all. Two limits hold a worker (the project's and the machine's, ADR 0151), a third one holds builds and tests, and they count different things. A window sees the Host only by moe-proto (ADR 0149).

## Decision

`moe_core::machines` holds the comparison (`is_full`) and the sentences made of it: the state of a machine, the limit that holds a project, the effect of a new limit and the reason a task waits. The scheduler, the refusal to start a worker, the page and the card on the board all use it. When a worker may start does not change.

`ListMachineWorkers` gains optional fields: the projects of each machine (running, taken, limit, waiting), the use of the computer, and the reason and the project of each task. A field that is absent means a Host older than this one, never "no project".

`waiting` counts only the cards Autopilot would start now if there was room, by the same list it starts from. A card held for another reason is not promised a place.

The Host measures only the computer it runs on, with the threshold the task queue already uses. The page says so in words for the other machines, and "processor at its most" is said only of Moe's own computer.

A project that changes machine stops no worker: they count on the new machine at once, as in ADR 0151, and the question asked before says it.

## Options considered

Compute the sentences in the window from the raw limits: a second copy of the rule, which drifts from the scheduler. Send the sentences ready from the Host: the window could not say the effect of a number still being typed without a round trip for each key, and the language is the window's. Measure the other machines by a periodic SSH: network and wake-ups for a number that holds nobody, since the threshold is only applied to Moe's own computer.

## Consequences

A new reason to hold a worker is added in one place, with its sentence and a test. The page reads the machines again when the board opens and when a card changes lane or worker. The numbers of the other machines' processor, memory and disk stay unknown until something measures them for a reason of its own.
