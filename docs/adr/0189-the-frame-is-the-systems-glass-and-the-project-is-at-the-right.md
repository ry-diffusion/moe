# 0189. The frame is the system's glass, and what the project has is at the right

Status: accepted (2026-12-26). Card MOE-1287. Replaces, of 0187, the blur under the whole bar.

## Context

The person asked for four things while using it: the bar over a conversation without a ground, only its pieces floating; the column of the team made again, because its names were cut and its dots said nothing; the part "Project" of the list at the right; and the frame of the window translucent, showing what is behind the window.

## Decision

- Over a conversation only toolbars float: the name, the plugins and the tools. Text passes between them.
- The column at the right has what the agents have at hand (skills, MCP servers), who works, and the machines. A machine is a card with a slot for each agent it takes, and under it what runs there: the title of its card, how long it has run and how far it is. What waits is one line. `MachineTask` tells `secs` and `percent` for that.
- One button at the end of the bar turns the column away and back. Where there is no room for the column, the same button opens it over the window, so nothing moves in the list at the left.
- The box of a conversation is also the progress of what runs for it: its ground fills as the run goes on.
- On macOS the frame around the sheet (the rail, the list and the column) is the system's sidebar material under a film of the theme's colour. The sheet with the conversation stays opaque.

## The glass and who has to read over it

The film is 55% in the dark theme and 70% in the light one. With it the quietest words of the frame keep 4.5:1 over the brightest or the darkest thing we expect the material to show, which a test holds. "Reduce transparency" makes the frame solid, and so does a theme that is not the system's, whose glass would have the wrong tone. The material goes flat by itself when the window is not the active one.

## Consequences

The window is transparent for the system, which then blends it with what is behind; only the frame is. Other systems keep the plain colour. The tone the material really shows over a white and a black desktop was estimated, not measured.
