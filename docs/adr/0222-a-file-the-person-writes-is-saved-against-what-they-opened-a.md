# A file the person writes is saved against what they opened, and the disk is what is true

Status: accepted
Date: 2026-12-31
Card: MOE-1509

## Context

The person writes in the source while agents write in the same files with their own tools. There is no shared document between them: agents write files, and a CRDT would only hold for who takes part in it (spec 2026-12-31-one-place-for-the-code).

## Decision

SaveSourceFile sends the text the person began from (opened) with the new one. The Host writes only when the file still has exactly that, through a new file that takes the place of the old one, and else answers FileChanged. The window then reads the file again and puts the three texts together line by line (moe_core::merge). With no line changed by both it saves that by itself; else it shows both versions and saves nothing until the person says whose lines stay. A session that is at work in that file is told. What is not saved is kept in the settings of the Mac for the next run.

## Options considered

Last one wins: loses the work of somebody without a word. A lock on the file: agents write with the shell and with tools that know no lock. A CRDT: the agents write no shared text. Saving by itself after a pause: a build that watches the files would run at half of a sentence.

## Consequences

Any new way to write a file for the person goes through the same command. Between the read and the rename of the Host there is a moment in which another program may write and be lost; it is as short as two calls to the disk. The ends of lines of Windows stay as the file has them. What was done before somebody else's lines came in is not undone past that. On the web what is not saved is lost when the page is loaded again.
