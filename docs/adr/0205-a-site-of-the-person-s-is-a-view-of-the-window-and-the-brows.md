# A site of the person's is a View of the window, and the Browser pane is gone

Status: accepted
Date: 2026-12-27
Card: MOE-1357

## Context

Moe had two places for a page: the Browser pane beside the conversation, the person's own, with their sign-ins (ADR 0166 item 7, ADR 0203), and the Views, which the Host draws and every client sees (ADR 0197). On 2026-12-27 the person asked for the pane to go and only the Views to stay, and for their sites to come to the Views too.

## Decision

Each site is a tab that the window keeps, and the lists show it as one more View, in the project it was opened in. Its number is from `browser::OWN` on, which no Host gives: what looks at a View of the Host skips it, so it is never asked of the Host, streamed, or driven by an agent. It is offered only in a window of the computer where Moe runs. The page itself is what it was: the person's engine and profile of ADR 0203, or the web view of the system without it. The page of an agent on a Host with no engine is a View of the window in the same way. The pane, its action, its line in the project and the notice of a server that was found are gone; `+` in the Views takes an address, a search, a server that runs here or a design.

## Options considered

Views of the Host with the person's profile: the sign-ins would reach whoever sees the Views, the phone and the agents' tools among them. Keeping the pane hidden: two places for the same thing, and code nobody reaches.

## Consequences

A site is not seen from the phone. Tabs do not come back after a restart; the sign-ins do. A link that asks for a new window opens in the same tab, as before.
