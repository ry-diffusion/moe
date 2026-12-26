# 0197. The daemon runs the views, and a window only shows them

Status: accepted (2026-12-26). Card MOE-1319. Builds on 0049, 0078 (streams), 0194 (the engine) and 0192 (through another Moe).

## Context

The main use of Moe is from far: a Moe that is always on, and a phone, a tablet and a laptop that open it. A browser cannot run inside the page of a phone, and what a page under test needs (`localhost`, the folder, the agent) is where the Moe is. The engine of 0194 was started by the window of the Mac, so only that window saw the page, and it ended with it.

## Decision

- **The engine belongs to the daemon** (on a Mac with a window, to the Host in that app). It starts pages, drives them for agents and tests, and ends them. Pages go on when every window is closed.
- **Each tab of the browser is a view of its own.** There is no browser with tabs inside a view: Moe's own list of views does that, for a page, a
  design, an app under test and a recording alike. A page that opens another (`window.open`, a link to a new tab) opens a view beside it, named
  for the one it came from. Each has its own hand, its own viewers and its own end. One that nobody looks at and nothing drives is frozen, and
  after a while closed with its address kept, to be opened again at a press.
- **A window is a viewer.** It asks for a view, gets its pictures, and sends touches, the wheel and keys. Several may look at once. One has the hand at a time: the last person who touched, and the agent stops while a person has it.
- **On the same computer the picture is the surface itself**, with no copy. From far it is a stream of the kind `view` on the connection there already is, with the credit, the cap, the scope, the log and the end on a revoke that 0078 gives. To look needs `read`; to touch needs `control`.
- **A late picture is worth nothing.** The stream never queues them: when the credit comes back it sends the newest. Nothing is sent while the page is still, nor when nobody looks. The one who looks says its size and scale, and the page is drawn for the one who has the hand.
- **First pictures, then video if the numbers ask for it.** WebP or JPEG of what changed, at most 15 a second. If a scroll takes more than 150 ms from the finger to the picture on a good connection, or more than 4 Mbit/s, H.264 of the system's encoder (VideoToolbox; the browsers decode it with WebCodecs).
- **The engine runs on Linux too**, with frames in memory (they are compressed anyway) and no surface of the graphics card.
- **What can run on the device does.** The Design view is FigCraft's own page (0196): only its changes travel. A saved View is its pictures, by hash.

## What stays

An agent's page reaches only the computer of its daemon (0190). A device of another Moe that came through a hub (0192) looks through the same stream, with the scope the hub says. No port opens.

## Options

- **Each window runs its own engine.** Nothing to send, and no phone, no page that outlives the window, and a `localhost` that is another one.
- **WebRTC.** Made for this, with less delay on a bad network. It needs a way between the two devices outside the connection there is, which the private networks and the tunnel do not give, and much more code.
- **The page itself through a tunnel to the phone's browser.** Good for a person who tests a site by hand (the forwarded port of 0078); the phone then sees another browser than the agent and the test.
