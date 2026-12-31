# An agent is asked for by grade, and the person says which engine and model it is

Status: accepted
Date: 2026-12-31
Card: MOE-1553

## Context

An agent that starts another one named a model, or nothing and got its own: searching and reading ran on Opus. A model's name ties the caller to one engine, so using another engine meant that every caller, every card and every prompt had to say another name. Plans also run out at different times: work stopped on one engine while another had most of its plan left.

## Decision

There are four grades: lite, normal, hard and extreme (moe_core::grade). Whoever asks (agent, start_session, spawn_worker, the model of a card) says one of them where a model's id also goes. In the settings the person chooses the engine and the model of each, and of its spare. It is read when one starts, never in the middle of its work. Past 80% of the plan of the first (five hours, week, or the week of that model), or while it sleeps, the spare one takes what starts, when less of its plan is used and it is on the computer. With nothing chosen a grade is of the engine of who asks, with Haiku, Sonnet, Opus and Fable on Claude; a grade of another engine has Claude as its spare. An agent that may change no file begins as lite. A grade goes before the engine the person picked for workers, because it is also their choice and a more exact one.

## Options considered

Names of models with a table that translates between engines: the names age and the table is ours to keep. One engine for all the workers, as before: no mix, and a small job costs as a big one. Moving running agents to the spare engine at 80%: it costs a handover of the whole conversation, and ADR 0200 already does that at the real limit. An automatic choice of any other engine with no setting: it would spend an account the person did not say to use.

## Consequences

Another engine for everything is one change in one page. An agent may start on an engine whose tools and habits are not the ones of who asked, so its brief has to stand alone, as it already had to. The share is as fresh as the last reading of the limits; a plan nothing is known of counts as free. The orchestrator itself is not a grade: it stays a choice of its own. What ran on the spare one is in the log of the card.
