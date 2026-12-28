# A guest is sent the page itself, and a picture only of what cannot be copied

Status: accepted
Date: 2026-12-28
Card: MOE-1392

## Context

In a view that is shared, together or in turns, a guest was sent JPEGs of the page (ADR 0197). Words were soft on a sharp screen, each change was a new picture, and a slow line saw few of them. The person asked for the page itself, by a script in it that tells what happens. The engine already runs Moe's scripts in a world of their own in the page (ADR 0190), which sees the document and which the page does not see.

## Decision

1. A script of Moe in the page records what it is made of and each change, with rrweb 2.4.2 (MIT), kept whole in the repository with its licence: the recorder in the daemon, the player in the page of a guest. 2. It goes out by long questions of the daemon to the script (`ToEngine::Run`), so the engine and its protocol do not change. 3. The files a page shows are read by the page itself and sent as bytes, so a guest reaches no address of the computer. 4. Only what is drawn changes: a hand, the turn, the pointers and the end of a share are the ones there were, and a press also says what it is on, because letters are not as wide on every computer. 5. A canvas, a video or a frame of another site brings the pictures back by itself, for the whole page. 6. The guest's browser draws in a frame that runs no script, with rules (CSP) that let looks, letters and pictures in and no code. 7. The person's own window and /app keep the pictures and the engine's frames.

## Options considered

A recorder of our own: small at first, and then shadow trees, frames, fields, sheets and dialogs one by one. The script in the page's own world: it would see rules put in by code at once, and the page could see and break it. A canvas sent as a picture inside of the copy: possible later, for charts. More or better pictures: more to send, and still soft.

## Consequences

The page of a guest loads 281 KB more, once, and only when there is a page to draw. Rules that a script puts in an empty sheet, and values a page sets by itself, are looked for five times a second. What a page has and does not show goes to the guest too: never code, hidden fields, passwords or its address. The two files of rrweb are of one version and change together.
