# The Rune app can own the store, only when asked by an option, with the same owner code as the daemon

Status: accepted
Date: 2026-12-25
Card: MOE-1107

## Context

ADR 0138 made moe-rune only ever a client while two apps coexist, and its item 7 left the step to owner for stage 8, with an ADR of its own. To replace the current app on the Mac the new binary has to hold moe.owner, run the Host, Autopilot, the sessions socket and the plugins, and answer the subcommands Moe calls on its own binary (hold, acp, mcp, task-run, task-attach, task-guard, the shims). That code was in crates/moe, mixed with GPUI, and a second copy in moe-daemon. What must not happen: two owners of one database, a lost conversation, an agent killed by a restart, a destructive migration.

## Decision

1. moe-rune stays a client by default. It owns the store only with the explicit option --owner. Changing what the bundle opens by default is another decision, taken with the user's ok.
2. The owner's work is in one place, moe_daemon::owner: the daemon and the Rune app start the same Host, pump, sockets and plugins. What only a person's app does (the restart, the terminal tools, sleep effects, the minute work of a desktop) goes through a trait, App, that the daemon does not give.
3. What the binary does before any window (subcommands, tracing, login path, the claim of the store, the relaunch) moves to a new crate, moe-app, used by the current app and by the Rune app. It is moved, not copied.
4. The window of the owner is a moe-proto Client in the same process, over Hub::connect, with nothing serialized. moe-rune does not know that it is in the owner. Streams are not served there: the interface uses none.
5. An owner refuses to start when any process holds moe.owner, desktop or daemon. A second Moe brings the first to the front and leaves; when the first is only finishing its end, the second waits for it (MOE-1241). A store that cannot be locked is a refusal, never a start without the lock. A build with the store in memory refuses too.
6. A restart saves first, then starts the process that waits for this one to end, then quits. If that process cannot start, Moe stays open. Agents live in their holders and are attached again by the next owner. The next owner is started with the same options.
7. The database, its schema and its migrations are the same code for both apps, so going back to the current app needs no conversion.
8. The window tells its owner two things: that something is written and not sent, in any conversation, or that something is open over it, and what is on the screen. Autopilot waits for the first two and for a pause in the keys, as with the current app. The place is kept in the setting the current app uses (last_view), so either app comes back to it.
9. A conversation asked for in a folder that is gone is refused, with the reason. The current app takes the default folder without a word, and an agent would work where nobody asked.
10. What the system is asked for (the menu bar item, notifications, the number on the icon, the push to the phone) and the notices Moe raises itself are decided in moe-app by the same code for both apps: the current one asks AppKit itself, the new one asks Rune. The owner keeps the list of open notices, which before was the window's, and tells it to its window and to the clients of the Host.
11. On macOS and Windows closing the window does not end Moe; the menu bar item brings it back. There is one main window, as in the current app.
12. A restart asked for by an agent waits for the same moment as Autopilot's, for at most 10 minutes; then it is given up and the agent is told. What a person wrote and did not send is only in the window, in both apps, and is not lost for a restart. Keeping the drafts in the store was left out: it is a new table for something that waiting solves.
13. The bundle can be made with the new interface (the argument rune): Moe is then the new interface as the owner, without an option, and the current app is beside it as Moe-classic, with the same identifier and signature, opened by --classic. Each one restarts as itself, and Autopilot builds the same kind of bundle again. The default of the script is the current app alone.

## Options considered

Copy the start code of crates/moe into moe-rune-app: two owners' code that drift apart, in the place where a mistake costs the database; rejected. Run moe-daemon as a separate process and keep the app a client: clean, but the tray, notifications, sleep and restart belong to a person's session, there would be two processes to update and sign, and quitting the app would leave an owner behind; not for this step. Become owner by itself when nobody holds the store: then opening the preview before the current app would shut the current app out; rejected while both exist.

## Consequences

Easier: one owner path, tested without a window; the current app can be removed without losing the subcommands. Harder: moe-daemon is now a library that a desktop app links, and a change in its pump reaches both. Calls of App run on the owner's threads, so a restart must never stop the owner on the calling thread. Rollback: open the current app; it reads the same store. This replaces only item 1 of ADR 0138, and only under --owner.
