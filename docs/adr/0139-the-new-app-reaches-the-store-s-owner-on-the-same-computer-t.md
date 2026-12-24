# The new app reaches the store's owner on the same computer through a user-only Unix socket, with no pairing

Status: accepted
Date: 2026-12-24
Card: #1133

## Context

ADR 0138 item 8 asks for a local channel before stage 2: the new app must open already connected and must be able to act, while stage 1 made the person turn the loopback listener on (ADR 0077) and pair a read-only device at every start. The store has one owner, the current app or moe-daemon, which holds moe.owner (ADR 0062). The protocol, its server loop (moe-daemon net.rs) and its client (WsClient, ADR 0087) exist and only know TCP. This ADR also settles how the channel stands beside the prompt of ADR 0077.

## Decision

1. The owner of the store listens on a Unix socket, <data dir>/local/app.sock, and serves protocol v1 on it, WebSocket framing included. The function that opens it takes the Ownership of the store as an argument, so a process that does not hold moe.owner cannot serve. The current app keeps trying to take the ownership in the background when the previous Moe is still quitting. Nothing changes on its screen.

2. Who may enter. The folder is 0700 and must be a real folder of this user (a symlink or another user's folder is refused; a loose mode of our own folder is tightened, since nothing secret is kept in it). The socket is 0600. On every accept the kernel is asked for the uid of the peer (getpeereid on macOS, SO_PEERCRED on Linux) and any uid but ours is refused before a byte is read, root included; a uid that cannot be read is refused too. The client makes the same check on the server.

3. Who enters is the host's own user, not a device. No token, no pairing, no row in the devices table. It may do all the desktop may through the protocol: the settings writes refused to every device (ADR 0064 item 2), a free working directory, and no command rate limit. The rules for devices do not change: the TCP path still goes through admit, and no stored scope or grant can produce a local session. A request with an Origin header or a path other than /v1 is refused.

4. Old socket. With the ownership held, the owner first connects to the path. If something answers, it leaves the file alone and does not serve. It removes the file only when the connection is refused, and only when the file is a socket. On a clean stop it removes the file only if it is still the one it made.

5. Nothing listens on the network because of this. A process test fails if the daemon has any TCP or UDP socket with the channel in use.

6. The new app opens on this connection with no arguments. When no owner answers, the link says so (Link::Absent), the screen offers to open Moe, and the client goes on trying at most one second apart. A local link that broke means the owner ended, so the client asks for a full Resync and never resumes by sequence number against another run. Commands are still never replayed.

7. Connections, refusals and every command that is not a read are written to the audit log as the host, "local app". Reads are not: a window that is open all day would fill a table that only grows.

8. ADR 0077 stands for the network listener: its prompt guards a way in for other machines. The channel has no prompt because it gives nothing to anyone but the user who is already logged in.

9. Windows waits for stage 8. There the channel would be a named pipe whose DACL names only the user, with PIPE_REJECT_REMOTE_CLIENTS. Until then the new app on Windows says that this computer cannot be reached and takes remote connections by its arguments, as in stage 1.

Threat model. Protected against: other machines (no network socket); other users of the computer (folder, file and peer uid, any one of which is enough); a web page (a browser cannot open a Unix socket, and an Origin is refused); a planted or left-over socket (items 2 and 4); two owners (item 1). Not protected against: a process of the same user. It can use the channel with full rights, including turning Autopilot on or deciding a card as the person. This includes the agents Moe runs without a sandbox, whose role guard on the sessions MCP socket does not apply here. The channel does not create that power: such a process can already read and write moe.db, the settings and the app itself. It does make it easier, which is why writes are audited. root can do everything anyway. An agent whose sandbox hides the data directory stays out.

## Options considered

Loopback TCP with a token in a 0600 file: opens a port that every user and every browser page can reach, and needs a secret on disk; rejected. The sessions MCP socket (moe.sock): another protocol, made for agents with a role guard; joining them would give agents the person's rights by design; rejected. Pair once and keep the token in the Keychain: still needs the listener on and its prompt; rejected. A secret in the folder on top of the uid check: whoever reads the folder is already the user, so it adds nothing; rejected. Checking the peer's code signature: would keep other programs of the same user out, but debug builds and Linux have none; possible later on the Mac. A second lock file for the socket: moe.owner already is that lock.

## Consequences

Easier: the new app opens connected and stage 2 can write; one server loop and one client serve TCP and the local socket. Harder: the owner always records the events kept for resume_from, a small cost the current app paid only with the listener on. The path must fit the system's limit for socket paths (about 104 bytes on macOS); with a very long home directory the channel does not open and the log says why. moe-rune keeps knowing nothing of sockets; it gains one optional action per connection, to open the Host. Stage 8 adds the Windows pipe. Rollback: remove the call that opens the channel in each owner; the TCP path does not depend on it.
