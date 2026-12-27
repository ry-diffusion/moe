# FigCraft as a View named "Design"

A plan, with a proof outside Moe. FigCraft's **published web build 0.21.0** ran in headless Chrome as a sandboxed page, on one loopback port that stood in for Moe's daemon, with `figcraft-server` behind it. Nothing of Moe was changed or run.

## What the proof showed

| Claim | Seen |
|---|---|
| The page opens as a sandboxed page (origin `null`), with WebGPU | yes |
| It opens a file of the server, through the one port | yes, in an iframe and as a top page |
| An edit in one page shows in a second page | yes |
| The edit is there after the server is restarted | yes |
| An agent (`figcraft-cli mcp --headless`) edits the same live file, and the pages show it | yes |
| A view link refuses the agent's edit | yes, "View only" |
| The page cannot read cookies or storage, nor open `/v1` | yes: both throw `SecurityError`; the upgrade arrives with `Origin: null` and no cookie |
| The server writes the `.figcraft` file of the project | **no**. Only a client's `save_file` does |

Server used: built from a commit 0.20.0 plus later changes, not from tag v0.21.0. Same protocol (2) and wire version (1) as the page. 0.21.0 adds two capability words (`node-guid`, `repeat`); with the older server a page keeps repeat edits to itself. The product builds or downloads 0.21.0.

## Numbers

| What | Value | Where from |
|---|---|---|
| `figcraft-web-0.21.0.zip` | 14,905,529 bytes | the release |
| Wasm as shipped (gzip inside, `.wasm.bin`) | 14,771,078 bytes | `wc` on the unpacked zip |
| Wasm unpacked | 30,011,912 bytes (11,727,708 with Brotli 11) | `gunzip`, `brotli -q 11` |
| Script | 209,455 bytes (23,202 with Brotli) | the same |
| **Sent on each open, sandboxed** | 14.8 MB, every time, also on reload | CDP, default profile, 3 loads |
| Same page without the sandbox | 14.8 MB once, then from disk cache | the control run |
| At 10 Mbit/s | about 12 s | arithmetic, not measured |
| First frame, cold | 229, 238, 305 ms | loading text gone plus 2 frames; 3 new contexts; loopback, this Mac, 1280x800 |
| First frame, reload | 135 to 176 ms | the same |
| Memory, page process / GPU process | 135 MB / 81 MB | `footprint`, one file open |
| CPU with a file open and nobody touching it | 0.76 and 1.05 s in 30 s (2.5 to 3.5 % of a core) in the page; 0.3 s in the GPU process | CDP `SystemInfo`, two windows |

## Touch

Chrome's emulation, not a real iPad or iPhone. Safari was not tried.

| Where | Works | Does not |
|---|---|---|
| 1280x800, mouse and keys | open, join, draw, see others | |
| iPad size, 1024x1366 | draw a shape with one finger, pinch zoom, two-finger pan, long press for the menu | buttons are about 32 px; a pinch that starts on a layer selects it; typing with the on-screen keyboard was not tried |
| iPhone size, 390x844, editor | has a compact layout: canvas, three tools, buttons for the panels | **the "join" window is wider than the screen and its button could not be tapped**; most tools and the properties are out of sight |
| iPhone size, view link on `embed` | joins by itself; canvas only; pinch zoom | read only |

So: an iPad is usable for light work. A phone is for looking. A join link always asks for one tap ("Enter") except on `embed`. To ask upstream: join without asking, and a join window that fits a phone.

## Shared by the View and the agents

Yes, if both join the file on the server.

- The server keeps its **own store** (`data/files/<id>/snapshot.bin`, `log.bin`). `files add` copies the project file in. Nothing watches or writes the project file.
- An agent: `figcraft-cli mcp --headless --automation-read-root <project> --automation-write-root <project> --automation-allow-server ws://127.0.0.1:<port>/`, then `run_command collab.join {link}`, edit, and `save_file {path}` back into the project. Proven. The release has this program for macOS (`figcraft-cli-0.21.0-macos-universal.zip`), so nothing is built for agents.
- The agent's edit link comes from Moe to the process, never as text in the conversation.
- Write-back is Moe's job. It keeps, per project file, the server file id and the hash it last read or wrote. "Save to project" joins and saves. If the file on disk has another hash (a `git pull`, another tool), ask; never overwrite alone.
- A save is not byte for byte: the proof's file went from 58,167 to about 50,000 bytes (newer, compact encoding, 349 nodes plus the 2 added), and the document name became the server's file name. Publish with `--name <document name>`. Expect one noisy diff.
- A file changed in the project is imported again as a new server file.

### A file from the installed desktop app of another version

The page never reads the project file; the server does.

| Case | What happens |
|---|---|
| Same version (today: installed app 0.21.0, page 0.21.0) | nothing special |
| Newer file format number than the server knows (now 1) | refused with "newer" (from the source, not tried) |
| Same format number, new properties from a newer app | probably **dropped without a word** by an older server or CLI, and lost on save (inferred from the readers ignoring unknown fields; test it) |
| Older app | opens |
| Newer app joins our older server live | the protocol negotiates; what the server does not know stays on that app |

Rule: before write-back, compare the installed app's version with the pinned one. If the app is newer, Design opens the file but does not save over it until the pin is raised.

## How it goes through Moe

### Its origin

| Choice | Page can act as Moe | Cost | Verdict |
|---|---|---|---|
| Same origin, plain path | **yes**: it can open `/v1` with the cookie | none | no |
| Sandboxed iframe **and** CSP `sandbox` on every answer of the path | no (proved) | no cache, no `localStorage`: 14.8 MB each open; name, shortcuts and crash recovery copies are not kept | **take this** |
| Second loopback port with its own tunnel host | no | a second port and a second name to set up; goes against "one port" | later only if the download hurts |
| Path with a cookie of its own | yes: still the same origin | none | no |

The CSP `sandbox` header matters: it keeps the page sandboxed also when somebody opens its address directly. Never add `allow-same-origin`.

The download can be fixed later without a second origin: the Moe page (which the browser caches) fetches the wasm and hands the bytes to the frame with `postMessage`, and a short loader of ours in the frame replaces upstream's inline script. Not tried.

### Routes and auth

| Path | Who | What |
|---|---|---|
| `GET /view/design/…` | anyone who reaches the listener | the pinned public files, from a map built at start, like the web bundle |
| WebSocket `/view/s/<ticket>/` | holder of a ticket | bytes piped to `figcraft-server` on loopback |
| `OpenView {kind: design, file}` on `/v1` | a paired device | returns ticket and figcraft link |

- The page sends no cookie (proved), so the socket cannot use the device cookie. The ticket is the auth: made over `/v1`, random, short lived for the first use, tied to device and file, ended when the device is revoked (checked like any connection), never logged.
- It goes in the path, not the query: a figcraft link allows no other query.
- `Origin: null` is accepted on this one route only. `/v1` keeps refusing it.
- A new `Access` row in `net.rs`, so the test that lists the routes must learn it.
- `figcraft-server` listens on `127.0.0.1` only, `team_files` and publishing without the key stay off, the server key stays in the daemon. It is a loopback port that other programs of the same machine can reach; they still need a link token.
- Each open View takes one of the daemon's 32 connections.

### CSP of the path (as used in the proof)

```
sandbox allow-scripts allow-downloads; default-src 'none';
script-src 'self' 'wasm-unsafe-eval' 'sha256-<inline script of the pinned index.html>';
style-src 'unsafe-inline'; connect-src 'self' data: blob:; img-src 'self' data: blob:;
font-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'self'; object-src 'none'
```

Also `Access-Control-Allow-Origin: *` and `Cross-Origin-Resource-Policy: cross-origin` (the page's own files are cross origin to it), and `Cross-Origin-Embedder-Policy: require-corp` (Moe's page asks it of its frames). Moe's own CSP gains `frame-src 'self'`. `web.rs` sets one CSP and `same-origin` for everything today, so it needs a per-path set.

### Inside the interface

| Where | How |
|---|---|
| Phone and browser | Rune can put a DOM element where a `NativeView` is, on the web too (`NativeView::attach_element`, `rune-shell/src/native_view/web`, Rune 7d60e88; `moe-rune` uses the default `desktop-shell` feature). Moe creates the `iframe` with its `sandbox` and attaches it. Read, not built |
| If that fails | a full page at `/view/design/#join=…` with a "back to Moe" button. It needs a link on top of the page, so: a wrapper page of ours with the frame and the button |
| Mac today | the same pane in the `NativeView` slot, a `WKWebView` on the daemon's loopback address. Needs the listener bound on loopback even when remote access is off. WebGPU or WebGL2 in `WKWebView` was not tried |
| Mac later | the CEF engine (ADR 0194): same address; `agent_address` already allows loopback. A person's pane needs input first |

Join: today the page asks for one tap. On a phone start with the view link on `embed`.

### Read only devices

A device paired `--read` gets only the **view** link and, on a phone, `embed`. The server enforces it (proved). Never hand it the edit token; `OpenView` decides by scope, and a scope change ends the open sockets.

### Through another Moe (`/v1/to/<id>`)

`/v1/to` carries one WebSocket, not files.

- Files: the hub serves its own pinned copy (public bytes).
- Ticket and link: `OpenView` goes over the carried `/v1`, so the peer makes them.
- Socket: the hub needs a second kind of call back (`LinkAsk` with "view"), and the peer connects it to its own `figcraft-server`. The hub only carries bytes, as today.
- Hub and peer may pin different versions. The protocol negotiates; say the two versions in the pane if they differ.

## How it is shipped: download, never compile

Downloaded on first use, address and SHA-256 written in Moe's source, the same mechanism as CEF (ADR 0194, `crates/moe-engine/src/install.rs`): download to a temporary folder, check, unpack with our own reader that refuses paths and links leaving the folder, rename. Run nothing from the archive except the server binary.

| File of release v0.21.0 | SHA-256 (from `SHA256SUMS.txt`) | For |
|---|---|---|
| `figcraft-web-0.21.0.zip` | `d67f3efca648206a0c986edb2a23f1fecb8cab4ec7539682abadf1acdad20be9` | the page, every system |
| `figcraft-server-0.21.0-linux-x86_64.tar.gz` | `d230a13172be97f50bbc8f9324f81b5a0162c6ad52b9f18d35be052a0eb61469` | Moe on Linux |
| `figcraft-server-0.21.0-linux-aarch64.tar.gz` | `92f32026f94d6c948eb83111d92d155d9d32d796568e4d35f532b482485002bb` | Moe on Linux |
| `figcraft-cli-0.21.0-macos-universal.zip` | `e07575ec28a6d822f2233983c6024c3457c151a453e27b486255443e1289a21f` | agents on a Mac (Linux: the CLI inside the Linux archives, not checked) |

The release also has `.asc` signatures; check them by hand when raising the pin. The licences and notices of the zip go with it.

**There is no `figcraft-server` for macOS in the release.**

| Way | For | Against |
|---|---|---|
| Ask upstream to publish it (they already publish the Mac app and CLI) | nothing to maintain | not ours to decide, no date |
| Build from the tag in our CI and publish with a SHA-256 | works now; 18.7 MB binary | we ship a build of theirs and must rebuild on each pin |
| Serve from a Linux Moe through `/v1/to` | no Mac binary | the file leaves the Mac; needs that machine on; agents on the Mac need their own way there |

Recommended: ask upstream, and meanwhile publish our own build from the tag. Not considered further: the desktop app hosting the session (it must be open).

## What happens to today's Design pane

It stays. It is native, reads the desktop app's control socket (ADRs 0025, 0026), and card links, briefs and the design check (ADR 0028) depend on it. The new View is the editor. Later, when the View is good on the Mac, the pane's frames and comments could read from the server file through the CLI; not now. Note: the headless fallback cannot give design context or comments today, so this is real work.

## The other Views from far

| View | Way |
|---|---|
| Recordings (the `View` item of the [views plan](2026-12-26-views.md)) | already plain data: items on `/v1`, pictures with `GetBlob`. Nothing new, and `read` devices see them like the conversation |
| Browser page | not an iframe of the remote site. The engine paints off screen ([CEF plan](2026-12-26-browser-on-cef.md)): send frames as a stream on `/v1` (`OpenStream` with a kind), send touches back; `control` only. Rune draws the frames, so no new origin |
| A dev server's page (`localhost`) | port forwarding exists on `/v1`; showing it in the phone's browser needs a path like this one, always sandboxed. Later |
| `custom` panels | the same rule as Design: sandboxed path, a ticket, no `/v1` |

Built since: the View itself (step 3), without an iframe. The engine of the Host opens the page and every client gets it as any other View, so a phone needs no WebGPU and the 14.8 MB stay on the Host.

## Steps

1. **Look at a design from the phone** (most useful first): pinned download of the zip and the server (Linux, or our Mac build), `/view/design/` with its CSP, ticket and socket route, `OpenView` for one `.figcraft` of a project, opened as a full page with the **view** link on `embed`. Tests: route table, `Origin: null` only on that route, a revoked device loses the socket, a read device never gets an edit link.
   **Stop if** Safari on the phone does not draw it in a sandbox, or the tab is killed for memory.
2. Edit link for `control` devices, "Save to project" with the hash check, agents joined to the same file.
   **Stop if** a save loses content of a real project file (compare before and after).
3. The iframe inside the interface (`NativeView`), then the Mac pane.
   **Stop if** Rune's overlay cannot keep the frame in place or give it input; keep the full page.
4. The mesh.
5. Cache the wasm through the parent page, if the download hurts.

## What the page takes from its address (read in the source of v0.21.0, 2026-12-27)

| Where | What | What it is for |
|---|---|---|
| `?control` | installs `window.figcraft`: `execute(command, params)`, `request`, `commands()`, `screenshot()`, `openFile(name, bytes)`, `captureDownloads(true)`, `readFile(name)` | every command of the editor, from the page. Off without it |
| `?webgl` | WebGL2 in the place of WebGPU | a computer where the adapter of WebGPU says nothing |
| `?host=parent`, `data-host="page"` | the page around it gives the file and gets what is saved (`&save=managed` waits for its answer, `&author=` is a name) | no server at all, for one person. Needs the same origin, which a sandboxed page has not |
| `#join=<link>` | opens the Join dialog with the link in it | asks on purpose: anybody may send a link |
| path ending in `/embed`, `#join=<view link>` | joins at once | looking only |
| `#present=<file>&start=<frame>` | only presents | the page's own site |

So the page of a View is `?control`, with a script of ours that Moe serves in it (`IN` in `moe-daemon/src/design/mod.rs`): it runs `collab.join`, which does not ask, and closes the empty "Untitled". It took a file to the screen in 1.5 s on a Mac.

Saving does not need `figcraft-cli` (122 of the 144 MB that were downloaded): `file.saveAs {data: true}` gives the file in base64. Moe asks the page of the View for it (`Views::saved`), and opens the page when it sleeps. The program is not downloaded any more. Card MOE-1355.

## Decisions that are the person's

- Is 14.8 MB on each open from far fine for now, or set up a second host name?
- Mac server: publish our own build of FigCraft, or wait for upstream, or serve from Linux?
- Save to the project by a button (proposed), or by itself when the last person leaves?
- Is a phone for looking only enough at first?
- May the Mac listen on loopback when remote access is off?
- Ask upstream (an outward message) for: a Mac server, join without a tap, a join window that fits a phone.

## Not checked

Safari, iOS, a real touch device, `WKWebView`; a tunnel in front (`wss`, `Origin: null` through it); clipboard, download and font menu inside the sandbox; typing by touch; Linux; big files; two people editing the same layer; the iframe inside Rune; anything through `/v1/to`.
