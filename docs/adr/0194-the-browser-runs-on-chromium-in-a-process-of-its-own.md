# 0194. The browser runs on Chromium, in a process of its own

Status: accepted (2026-12-26). Card MOE-1305. Changes 0190, which ruled out a Chromium of our own, and item 7 of 0166.

## Context

The browser of Moe is the web view of the system. It has no public way to drive a page with real clicks, to read its accessibility tree or to see all its requests, which is what agents and tests need, and it is another one on each system. The person asked for CEF (the Chromium Embedded Framework), and for the views of Moe (a browser, a design, an app under test) to be made of the same thing.

A proof was built outside the repository and measured (`docs/research/cef-proof-2026-12-26.md`). On an arm64 Mac: 141 MB to download and 359 MB on the disk; 239 MB of memory with one page and about 350 MB with three; 0.2 to 0.5 s to the first frame when warm and up to 2.4 s the first time; a key reaches the frame in 9 ms (median). None of the limits of the plan was broken.

## Decision

- **CEF in a separate program**, the engine, that draws off screen. Moe itself links nothing of it. If the engine falls, the pane says so and Moe goes on.
- **Frames cross as an `IOSurface`**, through a Mach port, with no copy by the processor. CEF uses a surface again after it told of it, so the engine copies each frame on the graphics card into a ring of its own before it hands it over.
- **It is downloaded the first time a page is asked for**, from the official builds of CEF, with the address and the SHA-256 written in Moe's source, into Moe's folder. The hash is checked before anything is unpacked, and a path or a link that leaves the folder is refused. The app stays small, and says how much it will download before it does.
- **The sandbox is on**, and no switch turns it off. There is no debugging port: agents speak to the page inside the process.
- **A page of an agent reaches only this computer.** Refusing requests is not enough: in the proof the engine itself, and WebRTC, went out. Three things together closed it: rules of the resolver that know no other host, a proxy that does not exist, and no WebRTC outside it. Each has a test of its own, and a test looks at the open connections of the whole engine.
- **The pages of the agents change first.** The person's pane stays on the web view of the system until typing with accents, menus, the cursor and the size of the window are right there. Then `wry` leaves the Mac.
- **Moe follows the stable versions of CEF.** A version with a security fix is taken within a week. A version older than eight weeks is told to the person.

## What this costs

Moe has to follow Chromium's fixes, forever. The first page waits for a download. The official builds play no H.264 nor AAC, so some videos do not play.

## Options

- **Stay on the web view of the system.** Nothing to download or to follow; no real input, accessibility tree or requests for agents, and another engine on Linux.
- **CEF inside Moe.** Less code; a fault of the browser takes Moe down, and CEF and Rune both want to own the application's loop.
- **A Chromium of the person, driven from outside.** No download; it is not in Moe's window, and its version is unknown.
- **In the app.** Works with no network the first time; every update of Moe would be some 310 MB larger.
