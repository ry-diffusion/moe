# 0192. A Moe opens itself through another one

Status: accepted (2026-12-26). Card MOE-1293. Builds on 0049 (remote access), 0064 (devices and scopes) and 0191 (the page on a private network).

## Context

A phone reaches one Moe: the one on a machine that is always on. The person's laptop has a Moe too, and nothing outside reaches it: it listens on the loopback address only, it is behind the network of the house, and the private network lets only the laptop call the other machine, not the other way round. The person wants to enter one address and use both.

## Decision

- **The Moe that offers itself calls the other one, the hub.** It opens an `ssh` tunnel to a machine of the person's own list and keeps a line at `/v1/link` there. No port opens on it, and no rule of the network changes.
- **A device asks the hub for it at `/v1/to/<id>`**, with the cookie or the token it has at the hub. The hub says so on the line, the other Moe calls back at `/v1/link/<number>` and serves the protocol on that connection, exactly as on its own listener. The hub answers the device's upgrade only after that, and then carries bytes: it does not read them.
- **One connection for each device**, not many on one line. The network already keeps them apart: a slow device holds nobody else, and there is no flow control of ours to get wrong.
- **Each Moe keeps ruling itself.** The hub decides who enters with its own devices. The Moe that was opened takes the hub's word for who asks and with which scope, applies to it the limits of a device (never those of the local user) and writes it in its own log as "phone (machine)". A device that only reads at the hub only reads there.
- **The person turns it on at the computer that is opened**, and the system confirms it (Touch ID or the password), like the listener. It stays on until they turn it off, also when Moe starts again (MOE-1311, asked for on 2026-12-26; at first it was off at each start). A start asks nothing, and so it does no more than was confirmed: it goes only to the machine that was left on, only with a token this Moe already has there, and never pairs. A refusal of the hub turns it off for the next starts too. Turning it off, a revoke at the hub, another scope or the line falling ends what came through at once.
- **The line goes both ways.** While it is up, the window of the Moe that offers itself opens the hub too, as the device it is there. It does not tell the devices that came from the hub of it.
- `ListPeers` says who is on the line, `OfferThrough` turns it on and off. The interface asks for the list while it is on the first connection and shows each one as another connection.

## What this trusts

Whoever controls the hub controls the Moe that offers itself, while that is on. The screen says so beside the switch. The token the laptop has at the hub is kept in the keychain; the hub gets no token of the laptop.

As with the rest of the client half of the remote access, `OfferThrough` answers only in development builds until that path has its security review (ADR 0049, phase D).

## Options

- **The hub calls the laptop.** Needs a port on the laptop and another rule in the private network.
- **The phone calls each machine.** An address, a pairing and an app for each, and the laptop still has to be reachable.
- **Many channels on one line.** One socket less, and numbers, credit and fairness written again by hand.
- **A mesh library (libp2p and the like).** A large dependency to find machines that the person has already named.
- **One store for all of them.** Two owners of the same data: refused before (ADR 0139), and nothing here needs it.

## Consequences

- Any number of machines can offer themselves to one hub. A machine that is both a hub and on the line of another is not reached in two hops: `/v1/to` opens only who called this hub.
- The connection of the interface to a Moe through a hub looks like any other, so nothing else in it changed.
- The most connections a daemon takes went from 16 to 32.
