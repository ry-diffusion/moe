# A mesh of Moes

Card MOE-1293. The decision and what it trusts: [ADR 0192](../adr/0192-a-moe-opens-itself-through-another.md).

What the person gets: on the phone, one address and one app; in it, the list of their computers, and a tap to go from one to the other.

1. [x] The hub: the line, who is on it, the way to each (`moe-daemon/src/links.rs`, the three routes in `net.rs`).
2. [x] The Moe that offers itself: the call through `ssh`, the call back, what it serves, calling again after the line falls.
3. [x] `ListPeers` and `OfferThrough` in the protocol, with who may send each.
4. [x] Tests with three Moes: both are opened at once, the scope stays, a revoke and the switch end everything, the line comes back.
5. [x] The list on the phone (each peer is a connection) and the switch in Settings, Remote access.
6. [x] The other way: the window of the Moe that offers itself has the hub in its list.
7. [x] Rehearsed with a real machine and the real `ssh` (`a_real_machine_opens_this_computer_to_its_devices`, run by hand): on the line in 1.3 s with the pairing, and each answer that crossed the machine twice took about 65 ms.
8. [ ] Used for real between the person's two machines: the switch needs them at the computer.
9. [ ] What waits for the person on every machine in one list. Today the notices are of the Moe that is open.
10. [ ] A conversation that starts on one machine and goes on on another.
