# The remote terminal is the `term` stream kind: raw PTY bytes, resize by TermResize on `stream:<id>`, shell killed with the stream (amends ADR 0078)

Status: accepted
Date: 2026-12-14
Card: #608

## Context

ADR 0078 made the multiplexer and said terminals would be a stream kind needing control. Card #608 builds it. moe_term::Term parses output into a grid, which a remote client cannot use (it draws the bytes itself). OpenStream carries no cwd, and a remote client may not pick a free-form directory (ADR 0049 section 7.12). TermResize has a `tab` string, built for the Host's local tabs. The MCP terminal stays window-only (ADR 0076); this is the client path, not the MCP.

## Decision

1. Kind "term" is registered in the daemon's built-in kinds with need = control, checked at open and on every frame (ADR 0078 item 4); a read device is refused with forbidden and the refusal is audited. 2. The stream carries raw PTY bytes both ways (moe_term::RawPty, no emulator), within the stream's credit and the 16 KiB chunk; input waits in a queue of at most 256 KiB and counts as consumed only when the PTY takes it. 3. The shell starts in the first project root of the Host that exists; the client never names a directory. 4. Resize is TermResize { tab: "stream:<id>", cols, rows }, answered by the connection (the Host never sees it); a tab without the prefix goes to the Host as before. Columns and rows must be 1..=1000, else bad_request and the terminal goes on. 5. Dropping the backend kills the shell: SIGKILL to the foreground job group, SIGHUP to the shell's group, up to 300 ms, then SIGKILL. Every end drops it: client close, downgrade, revoke, connection loss, daemon stop, shell exit. 6. Audit: open_stream and close_stream (commands), stream_close for ends by the daemon (revoke denied; disconnect and shell exit ok). 7. The client half is in moe_proto::mux: term_open(), term_tab(), ClientMux::resize_term(); write, read and close are the existing calls.

## Options considered

Reusing moe_term::Term with a grid snapshot stream (rejected: lossy and needs a second protocol). A new TermResize-like command with a stream id (rejected: changes the golden contract for one kind). A cwd in OpenStream (rejected: widens the protocol and the free-form cwd rule). SIGHUP only on drop (rejected: a shell may ignore it and the PTY's own drop waits forever).

## Consequences

Easier: #604's tab is a ClientMux plus an emulator. The kill-on-end rule holds for every path because it lives in Drop. Harder: background jobs of a shell that ignores SIGHUP and detaches into its own group can outlive it (a job-control shell passes the hangup on). Unix only; off Unix the kind refuses to start. #607 shares streams.rs: this change added open_in, resize and roots to Kinds/Mux additively.
