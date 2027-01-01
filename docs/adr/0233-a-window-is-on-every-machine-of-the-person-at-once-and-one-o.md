# A window is on every machine of the person at once, and one of them is in use

Status: accepted
Date: 2027-01-01
Card: MOE-1608

## Context

Amends ADR 0192. A window had one connection at a time: to see another computer the person changed the whole window, which threw away what was read of the first and connected again. Nobody was told that something waited on a computer that was not the chosen one (MOE-1607, MOE-1608).

All that the interface does (what is open, the board, the panes, the writes on their way) is about one Host, and is written so in some eighty files.

## Decision

- **Each machine has its own `Model` and its own client, and all are connected for as long as the window is open.** One is in use and lives in `State`, as before, so what only knows one machine is right as it is. The others are in `State::held` (`held.rs`). To go to another one changes places between them: nothing is read again and nothing is connected again.
- **One that is held asks only for lists**: projects, conversations, cards, logos, the preferences, and what the search of the window looks for. What only the screen needs (a conversation, its queue, its runs, its files) is noted and asked for when it is in use again. Writes that were on their way are still answered and retried.
- **The sidebar, Home, what waits for the person, the projects and the search read all of them.** Opening something puts its machine in use. Back and forward cross machines. With one machine nothing shows that there could be more.
- **A conversation is known by its key, which no two machines share. A path is not:** a list that has projects of several machines keys them by machine and path (`m2-project-/folder`).
- **A machine that is not reached keeps what was read of it in the lists, and its name says so.** Nothing of the others changes.
- **A machine keeps its number while the window is open, and a number is given once.** Between runs it is known by the id it has in the account, and never by its name.

### What is whose

| Whose | What |
|---|---|
| The window's, one for all | Size, theme, language, text size and the other looks: the preferences of the window's own computer (machine 0), which the others get as `Model::of_window`. The columns of the window hidden or not, Home and the inbox, the search, the menu that is open, the account, the disk, the pictures that are decoded, notices of the program, the list of the machines |
| The window's, and it goes along to the machine that is put in use | The filter, the size of a page, how steps are shown, the browser view's own layout, how a board is drawn. The page of the settings that is open stays open, and is of the machine in use |
| Each machine's, held with it | The client and its link; the lists, and the writes that were not answered; what is folded; the project the list is of; the open conversation, the columns, and where back and forward go inside it; what is written in each box and not sent; files changed and not saved, and the page each project was left on; panes, terminals, tasks, changes; the board and its forms; the views and designs of its daemon; the folder's last application |
| Only of the one in use, and let go when it changes | The selected rows, the row the keyboard was on, a title being changed, the words looked for in the conversation, the summary under the pointer, a menu or a question about a row, a card, a project or the settings, and what was typed in the settings |

What is asked of the screen by a held machine (to scroll to a place, to open a dialog of a plugin) waits until it is in use.

## Options considered

- **One model with the machine in every key.** The lists would be one, but every event, write and reading of the interface would have to say whose it is, and one that forgot would send a command to the wrong Host.
- **A second, smaller model only for the lists.** Lighter, and two copies of the rules of a list; going to a machine would still read all of it again.
- **Joining the lists in a Host.** Two owners of the same data, refused in ADR 0139, and the protocol would change.

## Consequences

- The choice of one machine for the whole window is gone, and its action with it. The settings say whose they are, at the top, when there is more than one.
- A conversation of another machine does not open in a column beside one of this machine: columns are of one machine. With Cmd it opens as a press does.
- A row of a machine that is not in use has no buttons under the pointer and is not dragged. Its menu puts the machine in use first.
- Measured in a debug build with 400 conversations on each machine: one machine costs what it did (10.3 MB before and after). The second one that is connected costs from 1.1 to 1.9 MB. Scrolling the list of both takes 1.3 to 2.6 ms more per frame in the median (5.5 ms, 12 ms in the slowest hundredth).
- No message of the protocol changed: an older Moe on another machine shows as any.
- ADR 0192's "shows each one as another connection" is now: each one is in the same lists.
