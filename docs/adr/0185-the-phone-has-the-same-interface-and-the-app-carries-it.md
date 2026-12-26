# 0185. The phone has the same interface, and the app carries it

Status: accepted (2026-12-26). Replaces 0099 (the client in a browser is the old interface). Keeps 0100 (the pages are verified, public files) and 0101 (the device is a cookie, never a token in the page).

## Context

The daemon could serve the old interface to a browser, read-only and made for a wide window. The new one fits a phone (0184) and touches neither the disk nor the system, so it can run in a page.

## Decision

- `moe-rune-web` is `moe-rune` in a page, with a socket of its own: the greeting, the ids, resuming after the last event, and another try after a wait that doubles up to 15 seconds. What was asked while the link was down goes when it is back.
- A daemon of another protocol is refused for good, and the screen says so: trying again would not help.
- The Mac's app carries the pages in `Contents/Resources/web`, and serves them with the listener the person turns on in the settings, which is of this computer only (127.0.0.1): how it reaches the phone is still theirs to set up.
- The pages take minutes to build and are not built with each app: a bundle takes the ones built last, or the ones the app had.
- The back of the phone is the back of the app: each step that can be undone (a dialog, a page, a place) is an entry of the browser's history, with its number in the address, so it leaves the app only from the start. A finger from the left side of the screen does the same, and the page follows it.
- Pairing keeps a listener of its own (0064, 0101), now at the port after the server's, so a tunnel is told once where it is. While another program has that port it takes any free one. The settings say the steps, and take one address for the origin and the host.
- The pairing page sends its form with `Referrer-Policy: same-origin`. With `no-referrer`, as every other answer has, a browser says `Origin: null` and is refused: no browser could pair.
- What a browser lacks is in two places: `away.rs` (a thread) and `moe_core::transcript::now` (a clock).

## Options

- An app for each phone system: a store, a signature and an update for each.
- Pages from a server of ours: the person's work would depend on it.

## Consequences

`moe-web-app` stays only because the pictures of `moe-snapshot` are drawn with it, and goes with the old interface (MOE-1109). There is no terminal and no page of the project in a browser yet.
