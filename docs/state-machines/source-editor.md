# A file the person writes in

The file that is open in the page of the source (MOE-1509, [ADR 0222](../adr/0222-a-file-the-person-writes-is-saved-against-what-they-opened-a.md)). The code is `crates/moe-ui/src/code.rs`, and what is written on the disk is `moe_host::project_files::save`.

| State | Event | Goes to | What else happens |
|---|---|---|---|
| read | the person writes | written | the tab has a dot, and the page follows nobody |
| read | somebody else changes the file | read | the new text is shown |
| written | the person writes the old text back | read | the dot goes |
| written | somebody else changes other lines | written | theirs come in, and the caret stays by its words |
| written | somebody else changes the same lines | decide | both versions are shown |
| written | ⌘S | saving | the text the person began from goes with it |
| written | the tab is closed | ask | |
| ask | cancel | written | |
| ask | close without saving | read | what was written is gone |
| saving | the Host wrote it | read | who works in that file is told |
| saving | the Host wrote it, and the person wrote more meanwhile | written | what is left is only what came after |
| saving | the file is not what they began from, and the same lines changed | decide | nothing was written |
| saving | the file is not what they began from, and other lines changed | saving | the two are put together and sent again |
| saving | anything else went wrong | written | a notice says why |
| decide | mine, the file's or both | written | the other lines are put together by themselves |

## What does not fit

- ⌘S in `read` and in `decide` does nothing.
- A file over 1 MB, one that is not text and one that git ignores are not opened, so they are not written either.
- Another file or another page leaves the state as it is: what is written waits in its tab, and in the settings of the Mac for the next run.
- A save that ends after the person went to another file changes the dot of its own tab, and not what is on the screen.
