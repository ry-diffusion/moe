# The Rune app looks like the current one: its frame and sidebar take the measures of moe-ui, compared by a test

Status: accepted
Date: 2026-12-24
Card: MOE-1159

## Context

ADR 0145 gave the Rune app a sidebar and a frame of its own: a rail when hidden, tabs with words, low rows. The user decided that the new app keeps the look of the current one: it is an improvement, not a redesign. The current interface (`crates/moe-ui`) stays in use and must not change for this. ADR 0111 (neutral greys) is the accepted palette; the Kanagawa theme (MOE-835) is parked and not accepted.

## Decision

1. `crates/moe-kit/src/values.rs` holds a copy of the current measures and colours, each group with the file it came from. `moe-ui` keeps reading its own.
2. Two tests keep them equal. In `moe-kit`, `the_measures_are_the_ones_of_the_current_interface` and `the_colours_are_the_ones_of_the_current_interface` read the numbers in the source of `moe-ui`. In `moe-rune`, `the_frame_and_the_sidebar_have_the_places_of_the_current_interface` measures the drawn window.
3. The colours are those of ADR 0111, in one place (`colours`), so that a later theme changes them there.
4. What only the new app has goes where the current one has something like it: the search (Cmd/Ctrl+K) in the place of the search field; the filter in the name of the list; "precisa de você" in amber at the end of the row and a dot on the switch; the menu of other actions in the account button; the help in the place of the laptop; undo on the title line of the notice.
5. The font stays, with its slashed zero. The zero is drawn that way in the four font files, which have no feature to change it, and the current app has the same one. The orchestrator agreed to drop that item of the card. "proj-00" in the images is made-up data, not a text of the app.

What replaces ADR 0145's look: the rail is gone (its buttons go to the bar, as in the current app); the tabs "Conversas | Código" are the icons Chat | Code; the board's agents come right under their project, five at most, the ones at work first, and then "Mais · n agentes"; the code of a project is only in what a screen reader says.

## Current × new

Points are units × 1.2. Read from the source by the test (`--no-capture` prints it). On Linux and Windows the bar starts at 12 units; on a Mac at 76.

| Measure | File in `moe-ui/src` | Current (units) | Current (pt) | New (pt) |
|---|---|---|---|---|
| space 1 | `scale.rs` | 4 | 4.8 | 4.8 |
| space 2 | `scale.rs` | 8 | 9.6 | 9.6 |
| space 3 | `scale.rs` | 12 | 14.4 | 14.4 |
| space 4 | `scale.rs` | 16 | 19.2 | 19.2 |
| space 5 | `scale.rs` | 24 | 28.8 | 28.8 |
| space 6 | `scale.rs` | 32 | 38.4 | 38.4 |
| radius small | `scale.rs` | 6 | 7.2 | 7.2 |
| radius medium | `scale.rs` | 10 | 12.0 | 12.0 |
| radius large | `scale.rs` | 14 | 16.8 | 16.8 |
| row | `scale.rs` | 32 | 38.4 | 38.4 |
| search row | `scale.rs` | 36 | 43.2 | 43.2 |
| text small | `scale.rs` | 12 | 14.4 | 14.4 |
| text medium | `scale.rs` | 13 | 15.6 | 15.6 |
| text base | `scale.rs` | 14 | 16.8 | 16.8 |
| text title | `scale.rs` | 16 | 19.2 | 19.2 |
| text head | `scale.rs` | 20 | 24.0 | 24.0 |
| line small | `scale.rs` | 18 | 21.6 | 21.6 |
| line medium | `scale.rs` | 20 | 24.0 | 24.0 |
| line base | `scale.rs` | 21 | 25.2 | 25.2 |
| line title | `scale.rs` | 24 | 28.8 | 28.8 |
| icon slot | `scale.rs` | 20 | 24.0 | 24.0 |
| icon button | `scale.rs` | 28 | 33.6 | 33.6 |
| icon extra small | `kit.rs` | 11.5 | 13.8 | 13.8 |
| icon small | `kit.rs` | 14 | 16.8 | 16.8 |
| icon medium | `kit.rs` | 17 | 20.4 | 20.4 |
| switch height | `kit.rs` | 28 | 33.6 | 33.6 |
| switch segment | `kit.rs` | 36 | 43.2 | 43.2 |
| switch radius | `kit.rs` | 8 | 9.6 | 9.6 |
| bar height | `chrome.rs` | 45 | 54.0 | 54.0 |
| sidebar width | `chrome.rs` | 248 | 297.6 | 297.6 |
| bar start | `chrome.rs` | 12 | 14.4 | 14.4 |
| bar gap | `chrome.rs` | 2 | 2.4 | 2.4 |
| bar project | `chrome.rs` | 140 | 168.0 | 168.0 |
| title field | `chrome.rs` | 320 | 384.0 | 384.0 |
| row gap | `sidebar_measures.rs` | 2.2 | 2.6 | 2.6 |
| row radius | `sidebar_measures.rs` | 7 | 8.4 | 8.4 |
| project icon | `sidebar_measures.rs` | 13.4 | 16.1 | 16.1 |
| section | `sidebar_measures.rs` | 24 | 28.8 | 28.8 |
| agent row | `sidebar.rs` | 54 | 64.8 | 64.8 |
| agent start | `sidebar.rs` | 26 | 31.2 | 31.2 |
| session start | `sidebar.rs` | 12 | 14.4 | 14.4 |
| more start | `sidebar.rs` | 49 | 58.8 | 58.8 |
| caret | `sidebar.rs` | 10 | 12.0 | 12.0 |
| chat icon | `sidebar.rs` | 15 | 18.0 | 18.0 |
| mark start | `sidebar.rs` | 1 | 1.2 | 1.2 |
| selected check | `sidebar.rs` | 10.5 | 12.6 | 12.6 |
| mark width | `sidebar.rs` | 2 | 2.4 | 2.4 |
| footer row | `sidebar_footer.rs` | 36 | 43.2 | 43.2 |
| avatar | `sidebar_footer.rs` | 18 | 21.6 | 21.6 |
| avatar radius | `sidebar_footer.rs` | 4.5 | 5.4 | 5.4 |
| avatar letters | `sidebar_footer.rs` | 8.5 | 10.2 | 10.2 |
| reset icon (MOE-1179) | `sidebar.rs` | 11 | 13.2 | 13.2 |
| project dialog | `dialogs.rs` | 460 | 552.0 | 552.0 |
| session menu | `chrome.rs` | 260 | 312.0 | 312.0 |
| new menu | `sidebar_top.rs` | 230 | 276.0 | 276.0 |
| notice width | `toast.rs` | 320 | 384.0 | 384.0 |
| notice bottom | `toast.rs` | 110 | 132.0 | 132.0 |
| notice detail | `toast.rs` | 13 | 15.6 | 15.6 |

The places, measured in the drawn window by `the_frame_and_the_sidebar_have_the_places_of_the_current_interface` (points; the current ones are worked out from the values above):

| Place | Current | New |
|---|---|---|
| sidebar | 297.6 | 297.6 |
| bar starts after the sidebar | 297.6 | 297.6 |
| bar | 54.0 | 54.0 |
| first button | 14.4 | 14.4 |
| button, wide | 33.6 | 33.6 |
| button, high | 33.6 | 33.6 |
| button, middle | 27.0 | 27.0 |
| switch, wide | 86.4 | 86.4 |
| switch, high | 33.6 | 33.6 |
| switch ends | 288.0 | 288.0 |
| search, high | 43.2 | 43.2 |
| search, top | 63.6 | 63.6 |
| search, left | 9.6 | 9.6 |
| row, left | 9.6 | 9.6 |
| row, wide | 278.4 | 278.4 |
| row, high | 38.4 | 38.4 |
| rows, apart | 41.0 | 41.0 |
| project, high | 38.4 | 38.4 |
| agent, high | 64.8 | 64.8 |
| agent under its project | 41.0 | 41.0 |
| section, high | 28.8 | 28.8 |
| engine, left | 26.4 | 26.4 |
| account, high | 43.2 | 43.2 |
| account, middle | 773.0 | 773.0 |
| avatar, left | 24.0 | 24.0 |
| notice, wide | 384.0 | 384.0 |
| notice, right | 19.2 | 19.2 |
| notice, bottom | 132.0 | 132.0 |

| Colour | Dark, current and new | Light, current and new |
|---|---|---|
| Sidebar | 262626 | EBEBEB |
| Conversation | 191919 | FAFAFA |
| Card, notice | 303030 | FFFFFF |
| Text, muted, subtle | F0F0F0, 9C9C9C, 999999 | 1A1A1A, 5C5C5C, 666666 |
| Accent | 6AABF1 | 2A62BC |
| Red, amber, green | F0827A, F0A94A, 6CC47A | B3362D, 8A5A00, 2A753E |
| Rules of the frame | white at 10% | black at 10% |
| Selected row | text at 16% | text at 9% |

## Differences that stay

- An agent's second line has the card's code where the current one has the state's badge. As in the current one it writes no word for an ordinary state (the dot says it, and the name read out keeps it); only what asks for an action is written ("precisa de você", a failure). Nothing on that line is cut: the model leaves whole when those words or the usage limit are there (it stays in the name read out), and the limit leaves when the words are. The current one shows model and limit together and cuts the model; a line here is built without measuring text. An archived agent keeps its two lines.
- A project added while a Host with no desktop app is running shows its initial until a client lists the projects again: the icon is looked for after the listing that asked, and the protocol has no event for projects.
- A session that finished and was not opened has a small check instead of the dot (from ADR 0145).
- The reason in a notice wraps instead of being cut.
- The sidebar is solid; the current one is slightly see-through on a Mac.
- The differences of the menus are in ADR 0153 (sessions) and ADR 0156 (projects and groups). A card's worker and reviewer are two rows with no header over them.

Since MOE-1179 the Host sends the time, the usage limit, the project's logo, the model, the failure and the person's name, and the rows show them where the current interface does. The dot of what is at work breathes as the current one does (`pulse_animation`: a second, eight steps; `moe-kit` compares the values with that file), and holds still with Reduce Motion. A still window still asks for no frame: the times are said again every thirty seconds.

## Options considered

Moving the values out of moe-ui to a crate both read: it would change the current app, which the card forbids. Checking the table by hand: it would drift. Changing the font or drawing another zero: it would make the new app differ from the current one.

## Consequences

A change to one of these measures in moe-ui fails the test in moe-kit until the copy follows. The tests go away with moe-ui. The cards of the menus, projects, conversation and composer (MOE-1151, MOE-1152, MOE-1102, MOE-1103) use these values and add theirs to the same table.
