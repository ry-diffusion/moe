# A guest of a shared View reaches the computer over WebRTC when the two networks let them, and by the central server when not

Status: accepted
Date: 2026-12-28
Card: MOE-1406

## Context

Everything a guest of a shared View sees and does goes through the central server (ADR 0207 is about what goes, not about the way). It adds the time of two trips over the internet to each press, and the traffic of a video is paid for twice. The person asked for the two computers to speak with nothing between. A browser has one way to reach another computer that did not open a port: WebRTC. Each side then sees the IP address of the other, which the central server hid until now.

## Decision

The guest's browser opens a data channel to the Moe that has the View (`views/direct.rs`, `central/page/v/direct.js`). The line of the central server stays open under it: by it the two exchange one offer and one answer, each side says there from which message on it speaks over the channel, and everything goes back to it when the channel does not open within 15 seconds, falls, or is silent for 10. What was on its way when it fell is lost, so the guest is then sent the page whole again.
What goes over the channel is word for word what goes over the line, and who may be in and what they may do is still decided in one place (`shares.rs`).
The person says whether guests may do it, before there is a link and at any time after, and the window says that they then can see the computer's IP address. A client that does not know of it leaves it off. The guest is told the same about theirs, and can say no.
`stun.cloudflare.com` tells each side its own address; it is told nothing else, and is asked only when a guest that may comes in.

## Options considered

Open a port of the router (UPnP, or by hand) and serve HTTPS from the computer: it needs a certificate for an address that changes, opens the computer to everybody and not only to who has the link, and many routers refuse it.
WebTransport or QUIC to the computer: the browser wants a certificate of its own for each address, and there is no way through a NAT.
A TURN server for the networks that do not meet: the central server is that already, and it stays.
libwebrtc, or webrtc-rs: the first is C++ and larger than all of Moe; the second brings an async runtime that Moe does not have. str0m has no thread and no socket of its own, so it fits in one thread for each guest.
Only the Rust cryptography of str0m: what makes its certificate (rcgen, in dimpl) turns on aws-lc whatever is chosen, so that would be two libraries for one thing.

## Consequences

Two computers in one network speak within it, and two in most home networks speak directly: tried between a home and a machine in a data centre on 2026-12-28, 30 ms there and back. A network that blocks UDP, or two that both give each destination another port (many offices, some phone operators), stays on the central server; the page says which of the two it is.
aws-lc (C) is part of the build now, beside ring. The channel is encrypted from one end to the other, which the line is not: the central server could read what it passes on. It still can swap the offer, so this is no protection from it.
Each guest on the channel is one more thread. The mode in which each has their own app does not use it: those are plain HTTP connections. Neither does `/app`, the interface for the person's own devices.
