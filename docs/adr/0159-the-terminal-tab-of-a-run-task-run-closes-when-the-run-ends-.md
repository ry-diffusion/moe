# The terminal tab of a run_task run closes when the run ends, and a hub client that stops reading gets a Resync

Status: accepted
Date: 2026-12-25
Card: MOE-1198

## Context

ADR 0116 turns a run whose agent stopped into a terminal tab. Nothing closed that tab: each kept a login shell, up to 10,000 lines of scrollback (110 columns of 24 bytes, a 3 KB block per line, about 26 MB in all) and the 2 MB buffer of its VT parser until Moe quit. Agents end their turn while a run goes on, so nearly every run left one; a running app held 84 such 2 MB buffers and 228,666 lines after an hour. Separately, the queue of a hub client had no cap: the board's client reads only while the board draws.

## Decision

1. Completes ADR 0116, item 4: a tab that follows a run closes when the run ends. It waits while it is the tab on screen, and a tab somebody typed in (the user or an agent's run_in_terminal) is an ordinary shell and stays. The log is on disk; "Open in terminal" attaches to it again.
2. A hub client keeps at most 1024 waiting session and board changes (or as many as the resume ring, if that is larger). Past that they are all dropped for one Resync, which the mirrors already answer by refetching. Answers, stream frames, settings and notices are never dropped, because a Resync does not bring them back.

## Options considered

A smaller scrollback: still grows with every run, and cuts the user's own shells. Not opening the tab at all: loses the live view and Ctrl-C of ADR 0116. Closing at once even on screen: the text being read would vanish. Disconnecting a slow hub client: the in-process ones have no reconnect, and a Resync gives the same result.

## Consequences

Terminal memory follows the live runs and the tabs people use, not the number of runs since launch. A tab of an ended run is gone once the user leaves it. Tabs an agent opens itself (run_in_terminal, open_terminal_tab) still live until it closes them. A new Event kind must be placed in hub::resync_covers if a refetch recovers it.
