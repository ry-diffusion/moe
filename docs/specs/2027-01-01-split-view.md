# The window in columns

Asked by the person on 2027-01-01: they have an ultrawide screen, where a conversation is a strip in the middle and the rest is empty, and want about three things in sight at once.

## The problem

One conversation is open at a time, and what opens beside it (`moe_core::tiles`) belongs to that conversation. Changes, Tasks and the Terminal take the place of the conversation (`panel::is_page`), so not even a conversation and its terminal are in sight together. Who follows an orchestrator and two workers goes back and forth.

## What it does

1. The page is made of columns, from one to four. Each has one place: a conversation of any project, or a pane of the conversation beside it (Terminal, Changes, Tasks and the ones that exist today).
2. One column is the active one. It is what `model.open` is today, so the keys, the actions, the box to write, the questions and the menus go on being about one conversation. A press or the keyboard in another column makes it the active one first, and then does what it was for: one press is enough.
3. The columns that are not active are alive: what comes shows as it comes, they follow their end, they scroll by themselves, and what waits for the person is seen there. Each has its own box to write, with its own draft.
4. How a column opens: "Open beside" in the menu of a row of the list, of a card with a worker and of a step that started an agent; a press with ⌘ on a row; a row dragged to the edge of a column. Terminal, Changes and Tasks have it too.
5. How it goes: the line between two is dragged and its double press makes them equal; ⌘⌥ and an arrow go to the one beside; ⌘⇧ and an arrow move the column; ⌘W closes the active one and never the last; "Only this one" closes the others.
6. What has no room does not show: a column is never narrower than it can be read. When the window gets narrow the active one stays and the others wait, and they come back with the room. On a phone there are no columns.
7. The columns, their places and their widths are kept with the rest of the state of the window, and come back when Moe opens. A conversation that is gone leaves its column.

## What it does not do

The board, the code, the Views, the diary and the settings are still pages of their own over the columns, and a second card puts them in a column (they read one place of the state each). No column over another, no tabs in a column, no second window.

## How anybody checks it

Drawn at 2560x1080 and 3440x1440 with three conversations of two projects, one running, one that asks and one that ended; at 1280x800 with two; and at 390x844 with what was there before. A test for each rule above, with the real keys and presses. What a frame costs with three long conversations that move is measured beside one.

## Still open

Whether four is too many on 2560. Whether the list should show which conversations are in a column.
