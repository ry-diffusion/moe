# The window takes the package of a move in pieces and leads it with nothing of its own

Status: accepted
Date: 2027-01-02
Card: MOE-1610

## Context

ADR 0238 says how two Hosts agree that a conversation moved, and that a window leads. It does not say how the package goes through the window, who may read it, nor what two windows do with the same move. Uploads (UploadFile, UploadChunk, UploadFinish) take files of at most 8 MiB, hold all of it in the memory of the daemon and forget it after 60 seconds without a piece; a package is as big as the conversation and its code, and has to survive a Host that opens again.

## Decision

1. Each step of a move is a command of its own, additive in the protocol, and all need control. A device that only reads gets none of them, not even the list.

2. The package goes in pieces of at most 512 KiB, by position. ReadMove gives a piece only while the package is ready at the origin, and only to the device that began the move. PutMove writes it straight to the disk of the destination, only where the last one ended, and answers how much is there: an empty piece only asks. So the window has one piece at a time in memory, and after a fall goes on from what the destination has. A package that is refused as bad is deleted there, and is carried again.

3. One window leads. Each Host keeps in memory, by move, which window does and its connection; a step from another is refused. The lead ends when the window says so, when its connection ends, or after 60 seconds without a request, but never while a step is at work. It only keeps work from being done twice: what keeps two computers from answering is ADR 0238.

4. The window writes nothing of a move to its disk. When it opens, or a line comes back, it asks both Hosts where they are and decides the next step from that alone. A Host answers that question only after every conversation that was asked to leave before it is written down or was refused; while one takes longer than 10 seconds to be looked at, it says that it is busy, and is asked again. So no window concludes that nothing changed while something may be changing. What it began goes on by itself when the line comes back; what another run left waits for the person, who finishes it or gives it up.

5. Package, receipt, proofs and accounts are of a type that shows nothing when it is printed, and the window drops each when the request that takes it leaves. The log has the move, the step and the code of a refusal.

6. Off, none begins, and what there is still holds: the list is answered with the moves the Host has, ended or not, and says that it is off. A conversation that moved goes on saying where, and one in the middle can be ended (ADR 0238). A Host that is off and has none refuses the list, and a window shows nothing.

## Options considered

Uploads as they are: too small, in memory, and gone when the Host opens again. Raising their limits: every other upload would have them too. A stream: it has no place to go on from after a fall. The lead on the disk: a window that never comes back would hold the move. The window keeping its own step: a third copy of the truth, which may disagree with the two Hosts.

## Consequences

A move needs a window open from its beginning to its end; with none it waits, locked, where it was. Only the device that began it can read the package, so another device may finish it only once it arrived, and may always give it up before the origin closed. No Host tells that a leading window went away: the others notice within 20 seconds. The states are in docs/state-machines/move.md.
