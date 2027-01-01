# The person picks an engine and a profile by role, and an issue says the effort of its executor

Status: accepted
Date: 2027-01-01
Card: MOE-1587

## Context

Amends ADR 0226 and ADR 0106. The same choice had four names and three places, and a grade an agent asked for went before the engine the person picked for workers, so what the person chose often did not run (MOE-1587).

## Decision

A grade has one model on each engine, in one table; who comes first and who is the spare one are apart from it. An engine picked for a role is for all that role does; automatic is who comes first for the profile, with the spare one past 80%. The orchestrator and the reviewers (and the council seats) have an engine and a profile; the reviewers begin as normal, and an orchestrator nobody chose keeps the engine's own model. The executors have only an engine: the profile is the effort written on the issue (the card's model when it is a grade), what spawn_worker asks for is written there, and with none it is normal, except a design card, which is hard (ADR 0106 keeps that) and is shown as hard on the issue from the moment it is created, not only when its agent starts; the person may change it. A model by its own name asked by spawn_worker or written on a card still runs, and is refused for another engine. The project's saved worker model is not used any more and the screen says so once. What an older Moe saved is read, never deleted by reading. The screens show what runs from the same function that starts it.

## Options considered

A model picked by name in each place, as before: a new model means changing every place. A fixed profile for the executors: every issue costs the same. An engine and a profile by role, with the executors' profile read from the issue: chosen.

## Consequences

The next agents may start on another model than before, because the choice now holds: a plain issue starts as normal and not on the engine's own default. An older screen still works: it sends a model by name, which goes over the profile. The council has no Antigravity, so Claude does a seat whose profile would go there. A new setting of the profile table is one key for each grade and engine.
