# 0180. What waits for the person is one page, and the Host publishes shared lists

Status: accepted
Date: 2026-12-26
Card: MOE-1265, MOE-1266, MOE-1267, MOE-1268

## Context

A person had to look at the list of sessions, at a lane of the board and at the red dots to know what waited for them. In the conversation a run was
told three times: its card, that it started and that it ended. And with the window open the Host's thread spent a quarter of a core copying the
2,100 sessions of the store twenty times a second, most of it the lists of models and commands that hardly change.

## Decision

1. The inbox of a project has what its agents asked, the cards that need an answer, what failed and what ended unread. A line goes to where the
   answer is given, with what it is about around it: nothing is approved from the list.
2. A notice that a run started or ended has no row while the call that started it is in the conversation (`Conversation::repeats`); a run that
   ended well is one line.
3. The list of issues is worked from the keyboard, and a filter shows what is active, waits or is urgent.
4. What is typed on the page of the issues goes to the orchestrator as it is. Its instructions say that a loose wish is a request: it becomes
   cards with evidence of what is wrong and what done looks like.
5. `Session::models` and `Transcript::commands` are shared (`Arc`), as the items already were (ADR 0060).

## Consequences

Whoever changes one of those lists writes a new one. A client that draws the notices of runs on its own is not affected: they are still items.
