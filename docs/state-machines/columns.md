# The conversations side by side

Card MOE-1572, and the spec is MOE-1614. In the code: `moe_ui::columns` (`Columns`, `Model::enter_column`, `open_beside`, `close_column`, `bring_columns`), drawn by `view/columns.rs`.

There is one conversation, or there are from two to four columns. One of the columns is the active one: it is the open conversation (`Model::open`), which every action, key, question and menu is about. The others are beside it, alive, and what the window keeps of each (where it is read, its panes, what it asked for) waits in an `Aside`.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| alone | a conversation is opened beside | active | wider than a phone, and another conversation is open | the one that was alone is beside, and the new one is at its right |
| alone | a conversation is opened beside | alone | nothing else is open | it is opened |
| active | another is opened beside | beside | there are fewer than four | the new one is at its right and is the active one; every column gets the same width when there was only one, and its part of it otherwise |
| active | a conversation is opened from the list | gone | it has no column | it takes the place and the width of this column |
| active | a conversation that has a column is opened | beside | | the one that was opened is the active one, where it is |
| beside | the pointer goes down in it, and not on its X | active | no menu or dialog is open | its box has the keyboard, and then the press does what it was for |
| beside | the keyboard enters it, or the keys go to the one at the side | active | | nothing moves |
| active, beside | it is moved to a side | the same | there is one at that side | the two change places, each with its width |
| active, beside | the line between two is moved | the same | neither gets narrower than can be read | a double press makes all of them equal |
| active | it is closed | gone | | the one at its right is the active one, or at its left when it was the last; what was written in it stays in its draft |
| beside | its X is pressed | gone | the pointer is still on the X when it goes up | the active one stays, and has the keyboard |
| active, beside | its conversation is deleted or archived | gone | | as when it is closed; a page that is over them stays, and with a board there nobody is open until the person goes back or opens one |
| active | only this one is asked for | alone | | the others close |
| active, beside | one is left | alone | | the conversation has the window again |
| beside | the window gets too narrow for all | waiting | it is not the active one | it is not drawn and goes on in the background; the bar of the active one says how many wait |
| waiting | there is room again | beside | | it is where it was, with its width |
| waiting | it is asked for, by the button or the keys | active | | it shows, and one that is beside waits |
| active, beside, waiting | a conversation of another machine is opened | the same | the window is on more than one (ADR 0233) | the window shows the conversations of that machine; these are not drawn, and are where they were when this machine is in use again |
| active, beside, waiting | Moe opens again | the same | its conversation is still there | places and widths are as they were; with one left there are no columns |

## What does not fit

- A fifth column is refused and a notice says so; nothing closes by itself to make room.
- On a phone nothing opens beside: Cmd and a press opens the conversation as a press does, and columns that came from a wider window are not shown and not announced.
- A conversation of another machine does not open beside one of this: with Cmd it is opened as a press does.
- The last column is not closed: with one conversation there are no columns, and the key does nothing.
- A page over the window (issues, files, settings) hides the columns and changes none. Opening beside from there gives the conversations their place back.
- While a menu or a dialog is open, a press in another column closes it and does not change the active one.
- A dropped row in the middle of a column changes nothing: only its edges open beside.
- What was kept and cannot be read is thrown away, and nothing else of the window goes with it.
- A plan that comes in a column that is not active opens beside its own conversation when that column has room for both, and neither makes it the active one nor takes the keyboard.
- In a column that is not active the Terminal and the artifact are live. Its other panes (MOE-1580) keep their place and come back when the column is the active one.
