# A view that is shared by a link

Cards MOE-1379, MOE-1390, MOE-1392, MOE-1406, MOE-1407, MOE-1408, MOE-1412, MOE-1413 and MOE-1414, spec [A central server](../specs/2026-12-27-a-central-server.md). The code is `Views::share`, `Views::enter`, `Share::lets` and `shares::follow` in `crates/moe-daemon/src/views/shares.rs`; the central server carries it in `Server.view` (`central/mesh.go`), and the page of a guest is `central/page/v/`.

It is kept in the memory of the Moe that has the view, and nowhere else.

## The share

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| none | `ShareView { on: true }` | shared | the device controls, and the computer is in an account | a new key of 192 bits, good for 24 hours, for the site the page is in |
| none | `ShareView { on: true }` | none | in no account | refused with `Reason::NoAccount`; the window offers the way into one |
| shared | `ShareView { on: true }` | shared | | the same link |
| shared | `ShareView { on: false }` | none | | every guest hears "ended" |
| shared | its 24 hours are over | none | | the same |
| shared | the view closes, or Moe does | none | | the same |
| shared | the computer leaves the account | none | also when the account takes it off | the same |
| shared | the person or their agent takes the page to another site | none | | the same: that is not what was shared |
| shared | the page leaves its site after a guest touched it | shared | | no picture of it goes out, and the page goes back to where it was |
| shared | the page opens another one beside it, after a guest touched it | shared | | in the same view when it is of the site, else nowhere |
| shared | the line to the central server falls | shared | | the guests lose the connection, and come back by themselves with the same link |

## How the guests are in it

`ViewMode`, which the person picks (`Share::becomes`). Everybody stays when it changes, and the link is the same.

| Mode | What a guest sees | Who touches it |
|---|---|---|
| together | the page the person is in, live: itself, or a picture of it (below) | everybody |
| turns, a presentation | the same | who has the turn; the others only point. The person's own hand is never kept out: it is their computer |
| each | the app itself, in their own browser, from the page the view was on | each in their own; the person's screen is not sent |

| Turn | Event | Next | Effect |
|---|---|---|---|
| the person's, at the start | a guest asks (`Said::Turn(true)`) | the same | they are at the end of the line, once |
| anybody's | the person passes it (`PassTurn { to: None }`) | the first in line's; the person's when nobody waits | out of the line |
| anybody's | the person gives it to one, or takes it (`to: Some(n)`, 0 is themselves) | theirs | a number that is nobody's changes nothing |
| a guest's | they hand it on, or leave (`Said::Turn(false)`, `Share::leaves`) | as when it is passed | |
| any | a guest in line gives up, or leaves | the same | out of the line |
| any | another mode | none | the line is empty |

**Each with the app itself.** A guest has a pass of 192 bits, told on their own line and good while they are in the view and the mode is this one (`Views::app_of`). Their browser opens an address that is only for that (`MOE_APPS`, `central/site.go`), which keeps the pass in a cookie and asks the Moe for one connection after another; `serve_site` joins each to the one program that is shared, `localhost` and its port, and to nothing else. The pass is asked for again twice a second, so the end of the share, another mode and a guest who left end what is open.

It reaches everything that program answers, also what no page of it links to: a development server gives its sources to who asks. The window says so before.

## The page itself, or a picture of it

Together and in turns, the guest's browser draws the page from what it is made of ([ADR 0207](../adr/0207-a-guest-is-sent-the-page-itself-and-a-picture-only-of-what-c.md)): `views/mirror.rs`, its script in the page `views/mirror/page.js`, and `central/page/v/mirror.js`. A design and an app that draws itself are always pictures.

| State | Event | Next | Effect |
|---|---|---|---|
| picture, at the start | the page said what it is made of | itself | the files it shows go first, then the page, then each change; the engine makes no more pictures when nobody else needs them |
| itself | somebody else comes | itself | they get the files, the page as it last was whole, and what changed since; over 1 MB of changes it is made whole again |
| itself | a video, a frame of another site, or a canvas that cannot be read (`copied`, below) is on the page (`look`) | picture | the pictures come as before |
| picture | it is gone | itself | the page comes whole |
| itself | the page goes to another of its site | itself | what was there stays until the new one is drawn behind it |
| itself | the page is of another site | itself | nothing of it goes out: the script says where it is, and so does the engine |
| itself | more than 8 MB of changes since it was whole, or a line that is no message | picture, then itself | it is asked for whole |
| itself | more than 48 MB of files | picture | until another page |
| itself | the guest chooses a video (`Said::Draws(false)`; the light one asks for half the size) | picture | only for them, from the newest; what was there stays until it comes. The browser remembers it |
| picture | the guest chooses the page (`Said::Draws(true)`) | itself | when the page can be copied: `can` says so each time it changes, and the choice says why when it cannot |
| any | the mode is each, or nobody is left | none | 15 seconds later the script leaves the page |

What is open over the page (`popover`) is no part of its document, so it is said apart (`hand`, page.js), and the copy opens and closes the same ones, in the same order; a window (`<dialog>`) comes with the page. The list of a field (`<select>`) is drawn by the engine and is not in the page at all: the guest's own browser shows one, and says what was chosen (`Said::Pick`), which who may press a key may do. A picture does not show that list yet.

What is drawn in a canvas is no part of the document either: it goes as a picture of it alone (`draw`, page.js; [ADR 0211](../adr/0211-what-is-drawn-in-a-canvas-goes-to-a-guest-as-a-picture-of-th.md)), and the copy, where no script runs, shows that in the place of the canvas.

| Canvas | Event | Next | Effect |
|---|---|---|---|
| empty, and it was not there when the copy began | it is read, up to ten times a second | the same, for one second | the page stays itself |
| empty | that second went by, or it was there at the start | cannot be read, until something is drawn | the whole page is a picture; not when one before it, in the same box, is drawn: it is the glass over it |
| empty | something is drawn in it with the 2D tools | drawn | its picture goes, after the page it is in |
| empty | something is drawn with others (WebGL), or it has a piece of another site in it | cannot be read | the whole page is a picture |
| drawn | it is another than before | drawn | its picture goes. A guest who is behind gets the newest only |
| drawn | it is far from what is on the screen | drawn | it is not read until it comes near |
| drawn | the page is made whole again | drawn | its picture goes again, right after |

An empty canvas is never asked what draws in it: the question would decide it for the page too. Reading takes at most a tenth of the time of the page.

What is under the pointer, pressed or has the keyboard on the page is said apart too, and its rules (`:hover` and the like) are of classes in the copy, where nothing is under a pointer. The page is made whole again for a sheet that a script fills, at most every 2 seconds, so that the copy of before is on the screen first.

A press says which thing of the page it is on, and how far into it (`Said::On`): the letters of the guest's computer may be wider, so the thing may be elsewhere in the page of the person. No code of the page goes out, nor the value of a hidden field, nor its address; a password goes as its number of letters. What the page has and does not show (a closed menu, a tab) does go.

### What a guest selects

Card MOE-1443. Only where the page itself is drawn: a picture has no words. It is of that guest alone, and nothing of it goes to the page, so who has no turn may too.

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| nothing | the mouse is pressed on words that are to be read (`reads`, mirror.js) | either | not a link, a button, a field, something that is dragged, or words the page does not let be selected | nothing goes to the page yet |
| nothing | it is pressed anywhere else | nothing | | the press goes to the page at once |
| either | it is lifted where it was | nothing | | the press goes to the page, down and up |
| either | it is pulled 4 points or more | selecting | | from the letter where it was pressed |
| nothing | a finger stays half a second on words that are to be read | selecting | it did not move, which is a scroll | the word that is there |
| nothing | two clicks on a word | selected | | both went to the page too |
| selecting | it is lifted | selected | there are words | a button beside them copies them |
| selected | the button, or Cmd/Ctrl+C | selected, or nothing after the button | | the words go to the clipboard of the guest |
| selected | another press, a new page, or a picture in its place | nothing | | |

## The way to a guest

"Direct Access" for the people. By the line of the central server, which every guest comes in by, or by a channel straight to this computer ([ADR 0208](../adr/0208-a-guest-of-a-shared-view-reaches-the-computer-over-webrtc-wh.md)): `direct::Line`, and `straight` in `central/page/v/direct.js`. The line stays open under the channel. Who may be in and what they may do does not change with it.

It is on from the start (the person's word of 2026-12-28, card MOE-1414), and each of the two may turn it off, for each sees the address of the other: the person under "more options" of the share, whose next links are like the last one, and the guest under "advanced" of the stream quality. Both places say so. A no stays in the window or the browser it was said in.

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| line | the guest's browser offers a channel (`Said::Direct`) | tries | the person did not turn it off (`Share.direct`), nor did the guest, and the mode is not each | the answer goes by the line; everything else still does too |
| line | the same | line | the person does not | nothing: no answer, and no address goes out |
| tries | the channel opens | channel | | `{"direct": true}` is the last thing this side says by the line; the guest answers `Over` by the line, the last of theirs |
| tries | 15 seconds, or the two networks do not meet | line | | the page says "through the server"; it tries again after 10 seconds, then after 60, and no more |
| channel | it closes, or is silent for 10 seconds | line | the guest says they are there every 2 seconds, and is answered | `{"direct": false}` by the line, and the page goes whole: what was on its way is lost |
| channel | the person or the guest turns it off, or the mode is each | line | | the same |
| channel | the line falls, or the share ends | outside | | the channel closes with it |
| channel | another offer | tries | | as when it closes, then as at the start |

What comes by the channel before `{"direct": true}` came by the line waits for it, so nothing is seen out of order. A guest who takes less than they are sent is sent no more until 512 KB of what waits is gone.

## A guest

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| outside | the first message, with the key and a name | in | the key is of a share, and there are fewer than 8 | the lowest number that is free, which is their colour; written in the log |
| outside | the same | outside | another key, or it ended | closed with "ended" |
| outside | the same | outside | 8 are in | closed with "full" |
| in | moves the pointer | in | | the others see it; the page does for who touched it or moved in it last, and for another once that one stands still for a second (`STANDS`) |
| in | presses | in | nobody else holds the page | they hold it until they let go, or for 5 seconds; the page counts as taken by a person, so the agent waits |
| in | presses | in | somebody else holds it | only their pointer moves |
| in | scrolls, types | in | inside of the page, a key of the list, 2000 letters at most | goes to the page |
| in | anything that is not `Said` | outside | | closed with "what": no command of Moe is one of theirs |
| in | silent for 90 seconds, or gone | outside | | their pointer goes; written in the log |

The person is never kept waiting by a guest, and the page is always drawn for the person's room, whatever a guest's screen is, or for the size the person gave it (`ViewAct::Size`): a ratio and a resolution, which the next pages they look at are given too.

When the page changes its size (`View::resized`), each pointer stays at the same part of it. The new size reaches a guest twice, with the pointers and with what is drawn, some frames apart: the pointers go by the first and the page by the second, or it goes back and forth while the person's window moves (MOE-1412).

While the stream quality is open, the guest's browser says a number each second (`Said::Ping`) and is told the same one: that is the latency. The speed is what came in that second, by either way.

## What does not fit

The engine asks for the other address before Moe sees that a link leads out of the site, so that server may be asked for one page; nobody is shown it. The engine needs a word for the site a page stays in to close that.
