# A tab holds any place of Moe, and what is of a tab and what is of the window

Status: accepted
Date: 2027-01-01
Card: MOE-1573

## Context

Amends ADR 0233 (what is whose) and goes on from MOE-1614. Conversations could be side by side, and a page (issues, changes, tasks, code, symbols, terminal, docs, Views) covered the window and hid all of them. The person asked for any place to open in a tab of its own, beside what is there (MOE-1620, MOE-1573).

All that a page does reads and writes one place of State and of Model: one board, one open file, one View. It is written so in some eighty files.

## Decision

- **A tab and a column are the same thing.** It holds a conversation or any other place of a project. With one tab the window is as it was, and a page takes the whole of it: a second tab is always something the person asked for.
- **What is of a tab changes places with the one in use, as a machine does in ADR 0233.** The active tab lives in State and in Model, so what only knows one page is right as it is. What the model keeps of the others is in an Aside and what the window keeps of them in a Desk, by the number of the tab, which is given once.
- **One that is beside and is a page is drawn before each frame, with its own state in its place**, and is the same picture a press finds: the press makes it the active one and then does what it was for.
- **An answer goes to the tab that asked**, by the number of the question, and not by who is active when it comes.
- **There are up to eight.** As many as have room show; the others wait, and the bar says how many.
- **A narrow tab uses the design of the phone for its page.** There is no third one.

| Whose | What |
|---|---|
| Each tab's | The place it is at and where back and forward go; the open conversation; the project; the board with its filter, its selection, its form and the card that is open; the files, the open file and where it is read; the View that is looked at; what was written and not sent in any of them; where each part is scrolled; what was read for it |
| The window's | Settings, Home, what waits for the person, the Hub, a new app, the welcome, the lists and the search; menus and dialogs, which are of the active tab and close when another is; files written and not saved, which are of the folder and the same in every tab; how steps and boards are drawn in a new tab, which starts as the one it came from |
| Each machine's | Its tabs (ADR 0233) |

## Options considered

A whole model for each tab: each would read the lists and the conversations again, and every event of the Host would be applied as many times as there are tabs. The tab in every key and every function of the pages: one that forgot would write in the board of another tab. Tabs that are only pictures until they are pressed: the person could not follow the work in one while writing in another.

## Consequences

Two tabs may show the same project, each with its own filter, and one folder, with what was written and not saved common to both. A conversation is in one tab only: opening it goes there. Its terminal may be in a tab of its own, and then two tabs are about the same session. One more picture of a page is made for each page in sight that is not active, in each frame that changes something. Tabs of two machines side by side do not come with this: a tab is of the model of its machine, and one window draws one machine at a time. One stream of Views at a time stays a limit of the Host.
