# A view that is shared by a link

Card MOE-1379, spec [A central server](../specs/2026-12-27-a-central-server.md). The code is `Views::share`, `Views::enter`, `Share::lets` and `shares::follow` in `crates/moe-daemon/src/views/shares.rs`; the central server carries it in `Server.view` (`central/mesh.go`), and the page of a guest is `central/page/v/`.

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

## A guest

| State | Event | Next | Condition | Effect |
|---|---|---|---|---|
| outside | the first message, with the key and a name | in | the key is of a share, and there are fewer than 8 | the lowest number that is free, which is their colour; written in the log |
| outside | the same | outside | another key, or it ended | closed with "ended" |
| outside | the same | outside | 8 are in | closed with "full" |
| in | moves the pointer | in | | the others see it; the page does only for who touched it last |
| in | presses | in | nobody else holds the page | they hold it until they let go, or for 5 seconds; the page counts as taken by a person, so the agent waits |
| in | presses | in | somebody else holds it | only their pointer moves |
| in | scrolls, types | in | inside of the page, a key of the list, 2000 letters at most | goes to the page |
| in | anything that is not `Said` | outside | | closed with "what": no command of Moe is one of theirs |
| in | silent for 90 seconds, or gone | outside | | their pointer goes; written in the log |

The person is never kept waiting by a guest, and the page is always drawn for the person's room, whatever a guest's screen is.

## What does not fit

The engine asks for the other address before Moe sees that a link leads out of the site, so that server may be asked for one page; nobody is shown it. The engine needs a word for the site a page stays in to close that.
