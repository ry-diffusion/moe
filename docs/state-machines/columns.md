# Tabs: any place of Moe, side by side

Cards MOE-1572 and MOE-1573. What is of a tab and what is of the window is in the ADR "A tab holds any place of Moe". In the code: `moe_ui::columns` (`Columns`, `Model::enter_column`, `open_at`, `open_page`, `close_column`, `lift`, `bring_columns`), `moe_ui::tabs` (what of the window goes with each tab), drawn by `view/columns.rs`. In the code a tab is a `Column`, which is how it is drawn.

A window has one tab, which is all of it and has no head of its own, or from two to eight. One of them is the active one: every action, key, question and menu is about it, and the list at the left is of its project. A tab holds a conversation (its key is the key of the session), or another place: the issues of a project, one issue, changes, tasks, code, symbols, terminal, docs or Views (its key is `page-` and its number). A page may also be over the conversation of a tab, as it always could over the one of the window.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| alone | a place is opened in a new tab | active | there is something in this one | the one that was alone is beside, and the new one is at its right |
| alone | a place is opened in a new tab | alone | there is nothing in this one | it is opened in this one |
| alone, active | a new tab is asked for (Cmd+T, +) | asks | there is something in this one, and there are fewer than eight | a tab at the right asks what to open: the search, the pages of the project, where the person was and the other projects |
| asks | something is picked in it | active | it is in no other tab | it opens there, and has the keyboard |
| asks | something is picked that is in another tab | gone | | that tab is the active one |
| asks | Escape, with nothing written | gone | | as when it is closed |
| alone, active | the project of the conversation is looked at | the same | three tabs have room, the Overview was never open in this project, none is open, nothing covers the tabs and the person did not turn it off (MOE-1584) | the Overview of the project opens in a tab beside, and the conversation is still the active one |
| active | the line of what goes on is pressed, or Cmd+G | beside | the Overview of this project is in no tab | it opens in a new tab at the right, which is the active one |
| active | the line of what goes on is pressed, or Cmd+G | beside | the Overview of this project is in a tab | that tab is the active one |
| active | a line of the Overview is pressed | beside | there is another tab | what it is about opens in the tab at the left of it, or is gone to where it is already; the Overview stays |
| gone | the last one closed is asked for (Cmd+Shift+T) | active | what was in it is still there, and there are fewer than eight | it is opened again at the place it had; its scroll and its filters are not kept |
| active | a place is opened in a new tab | beside | there are fewer than eight | the new one is at its right and is the active one; every tab gets the same width when there was only one, and its part of it otherwise. One that does not fit waits |
| active | a conversation that is in another tab is opened | beside | | that tab is the active one, and a page that was over the conversation goes |
| active | another place is opened with a plain press | the same | it is in no other tab, or it is no conversation | it takes the place of what was in this tab; what was there is where "back" goes |
| active | a page opens over its conversation | the same | | it is the tab of a page, and the conversation may get a tab of its own |
| active | the page of a pane is opened with a plain press | the same | the conversation it is about is in another tab | that conversation stays where it is, and two tabs are about it |
| active | a page of it is left | the same | the conversation under it is in no other tab | the conversation is there again |
| active | a page of it is left | the same | none is under it, or it is in another tab, and a conversation from before is in no tab | the one from before is there |
| active | a page of it is left | gone | neither is there | the tab of the conversation it was about is the active one, or the one beside it |
| beside | the pointer goes down in it, and not on its X | active | no menu or dialog is open | its box has the keyboard, and then the press does what it was for |
| beside | the keyboard enters it, or the keys go to the one at the side | active | the person moved the keyboard, and it did not fall there because a part went away | nothing moves. The keys to the side work with the caret in a field too |
| active, beside | it is moved to a side | the same | there is one at that side | the two change places, each with its width |
| active, beside | the line between two is moved | the same | neither gets narrower than can be read | a double press makes all of them equal |
| active | it is closed | gone | | the one at its right is the active one, or at its left when it was the last. The conversation and its agent go on, and what was written stays in its draft |
| beside | its X is pressed | gone | the pointer is still on the X when it goes up | the active one stays, and has the keyboard |
| active, beside | its conversation is deleted or archived | gone | it shows the conversation, and not a page | as when it is closed; a page over the whole window stays |
| active | only this one is asked for | alone | | the others close |
| active, beside | one is left | alone | | it has the window again |
| beside | the window gets too narrow for all | waiting | it is not the active one | it is not drawn and a conversation goes on in the background; the bar of the active one says how many wait |
| waiting | there is room again | beside | | it is where it was, with its width |
| waiting | it is asked for, by the button or the keys | active | | it shows, and one that is beside waits |
| active, beside, waiting | the settings, the start, what waits for the person, the Hub or a new app is opened | covered | | it takes the whole window and changes no tab |
| covered | the person goes back, or opens something | active, beside, waiting | | they are where they were; what was opened goes in the active one |
| active, beside, waiting | something of another machine is opened | the same | the window is on more than one (ADR 0233) | the window shows the tabs of that machine; these are not drawn, and are where they were when this machine is in use again |
| active, beside, waiting | Moe opens again | the same | its conversation or its project is still there | places, widths and what each one showed are as they were; with one left it is alone |

## What does not fit

- With eight tabs a ninth is asked about: the oldest one where nobody waits for the person closes for it, if they say so. With somebody waiting in all of them a notice says that one has to be closed. Nothing closes by itself.
- On a phone one tab shows at a time, and a button of its bar says how many there are and has their list (MOE-1621). Nothing opens beside another by itself there.
- The Overview that was open once in a project, by itself or not, does not open by itself there again, also after Moe opens again. The line and its place in the list are the way back.
- On a phone the line is a pill under the bar, and the Overview is a page over the conversation with the way back.
- A place of another machine does not open beside one of this: it is opened as a press does.
- The last tab is not closed: the key does nothing.
- While a menu or a dialog is open, a press in another tab closes it and does not change the active one.
- A dropped row in the middle of a tab changes nothing: only its edges open beside.
- What was kept and cannot be read is thrown away, and nothing else of the window goes with it. What was kept by a Moe that had only conversations side by side is read as tabs of conversations.
- A plan that comes in a tab that is not active opens beside its own conversation when that tab has room for both, and neither makes it the active one nor takes the keyboard.
- In a tab that is not the active one the panes beside its conversation are live (MOE-1580): what is written in them is of that tab, and a press in one is for its own conversation. Of a tab that waits for room nothing is read but what its shell says.
- What was written in a file and not saved is of the file: another tab with the same file shows it, and saving or dropping it in one does so in both.
- After Moe opens again, a tab that was on one live View or on one saved result shows the list it was in.
- The Host sends the picture of one View at a time. It is the one of the active tab, or of the first tab in sight that has one; any other shows its last picture and says why.
