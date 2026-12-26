# 0193. A pairing code is six letters

Status: accepted (2026-12-26). Card MOE-1309. Changes item 4 of 0049, which asked for at least 128 bits.

## Context

A pairing code is read on one screen and typed on another, most of the time a phone. It had 26 characters, and typing them was the hardest part of using Moe from a phone. The person asked for six letters.

## Decision

- A code is six letters out of 23: no I, L or O, which are taken for each other and for digits. Case, spaces and dashes do not matter.
- It lives 2 minutes and works once, as before.
- **Five wrong codes end it, wherever they come from.** The limit for each address stays (5 in a minute, then a wait that grows), but behind a tunnel every device has the same address, and an attacker may have many. This limit belongs to the code.
- The code is still made on the host, and its page exists only while a pairing is open (0049, 0101).

## What this gives up

There are 23^6, about 148 million codes. Someone who reaches the page while a pairing is open guesses it with a chance of 5 in 148 million for each code. Before, there was none worth the name. Someone who reaches the page can also end the code by guessing wrong on purpose; the person then makes another.

## Options

- **Keep 26 characters and rely on the QR.** The app on the home screen of an iPhone has no camera of ours, and the QR is on the screen of another computer.
- **Six digits.** A million codes: five guesses are 1 in 200,000.
- **A key exchange that a short code confirms (PAKE).** Protects also from who listens on the way, which the tunnel already does. More to write and to review than the gain.
