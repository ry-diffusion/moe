# Stage 6 commands of the Rune app: the side panels run on the Host, the page of the browser stays with the client

Status: accepted
Date: 2026-12-25
Card: MOE-1105

## Context

The Rune app talks only moe-proto (ADR 0135). The terminal commands existed and nobody answered them, and the changes, the task manager, the project's tasks, Design, the side chat and the plugins' screens had no command: their rules lived in the current window. ADR 0144 set the path for the board; ADR 0049, 0064 and 0143 say who may ask for what, and ADR 0104 limits a frame of the connection to 1 MiB.

## Decision

1. The panel commands are served in moe-host (client_panels, client_design, client_plugins), for the window and the daemon. Rules that lived in the window moved to the Host or moe-core and the current app uses the same ones: git arguments and the commit gate, the diff and blast radius, which process may be ended, the side chat's assignment, the read of a design.

2. The Host owns the terminal tabs, one list for the window, the agents' tools and the clients. `read_term` answers the screen after a revision and waits a little for a new one, so an idle tab, or a task still in the queue, sends nothing and its history (which has a ceiling) does not grow. The `term` stream of ADR 0081 stays for the current app's remote terminal until that app goes.

3. Control, reads included: terminal, changes, tasks, manager, Design and side chat, because they show files and screens (ADR 0143). LocalOnly: `set_project_tasks` (the commands a project runs are its settings), `set_blast_radius`, `preview_design` (it opens on the host's own screen), and everything about what plugins draw (ADR 0049 leaves plugin panels out of the remote app in the first phase). Managing plugins is still not in the protocol.

4. What a client names is checked, never trusted: a folder is inside the session's, a file is one git lists as changed, a design document is one FigCraft has open, a process is one of Moe's below its owner and still has the same name, a plugin's action is on the screen now.

5. Dangerous writes keep the current app's locks and say why they refuse: a commit on a base branch needs a confirmation that names the branch; nothing is written in the project's checkout during an integrate; a checkout goes only when its card is done and has nothing uncommitted, and is never forced; a task the user asks for does not inherit the session's bypass mode, and a deploy needs `approved`.

6. A pull request is opened from its page: `get_pull_request_page` answers the address, without any credential from the remote, and whoever asked opens it.

7. The browser has no command. The page, going back and forth and picking an element happen in the client's own web view; the protocol carries only the port of a server on the host (`forward_port`, `unforward_port`, `open_stream`). In the web client the port opens in a tab.

8. A press on a plugin's button is answered when the plugin ends its work, with what it asks of the window (copy, open, show a screen), or with the reason it did not run.

## Options considered

Stream every terminal as in ADR 0081: raw bytes make each client keep a terminal emulator, and moe-rune has none. Rejected for the new app.
Render the browser on the Host and send pictures: heavy, and the page would run with the host's network and cookies for a remote user. Rejected.
Run `gh pr create --web` on the Host: it opens a browser on the wrong computer. Rejected for clients; the current app keeps it.
Force the removal of a checkout after a confirmation: unsaved work of an agent would be lost for good. Rejected; commit or discard it first.
Offer plugin screens to paired devices now: contradicts ADR 0049, and nothing in stage 6 needs it. Rejected.

## Consequences

The new app can build every panel without touching the Host. PROTOCOL stays 1: all is additive. Large answers are cut and say so (`truncated`), and a design picture that does not fit comes smaller, with its real scale. A daemon started without the port option still refuses `forward_port`. Two ways to read a terminal exist until the current app is removed. Showing plugins on paired devices needs a new ADR.
