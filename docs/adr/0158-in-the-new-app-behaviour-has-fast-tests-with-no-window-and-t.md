# In the new app, behaviour has fast tests with no window and the screen has assertions

Status: accepted
Date: 2026-12-24
Card: MOE-1193

## Context

Most tests of the new app (moe-kit, moe-rune, moe-rune-app) opened a headless window, clicked and looked for words: 143 tests took 42 s of wall clock and 267 s of processor time, and each new action added seconds to several loops. They still let a real defect through: archiving passed every test and the real Host always refused it (empty session_id), because the made-up Host of the tests said yes (MOE-1151). The user decided: behaviour has fast tests, the screen has assertions.

## Decision

1. What the app decides (state, transitions, commands, refusals, undo, connection, loading) is tested with nothing drawn, through `moe_rune::bare::Bare`: the same state, turn, shortcuts and actions as the window, with an empty view.
2. What every screen must respect is one set of rules in `moe_kit::check`, looked at on what is really drawn: no text cut, nothing to press out of sight, too small, without a name or of no known action, one focus, one menu or dialog open, no skeleton beside what was loaded, no key twice. A button has no test of its own; one that is not in the registry of actions is listed in `moe_rune::parts`.
3. In a test and in the window of made-up data a broken rule stops everything and says the scene and the item (`hold`). In the person's window it is only logged, once per place, and never stops the app (`watch`). The logged line is made only of `&'static str` from the source, so it cannot carry a folder, a title or a name; a test holds that.
4. What runs the rules is `every_state_is_drawn` (every scene; light at the normal size, dark at the smallest) and one short walk that opens and closes the main menus and dialogs in both themes. A new screen is a new scene, not a new test.
5. Every action of the registry is done once over the real Host, in memory (`moe-rune-app/tests/actions.rs`). The made-up Host stays for what the real one does not do on request: delay, failure, a lost connection. An action nobody added there fails the test by its name.
6. A test of the screen stays where the focus, the pointer, the motion or a measure is what is tested. One is deleted only after a deliberate defect was caught by what takes its place.

How to write each kind of test is in [docs/testing.md](../testing.md).

## Options considered

A test per button and per screen: what there was; slow, and it grows with every action. Images compared with a reference: they break with every change of look and do not say what is wrong. `debug_assert!` inside each component: a component does not know the window it is in, nor what else is open, and in the person's window it would say nothing. Only the made-up Host: it accepts what we believe, which is how MOE-1151 passed.

## Consequences

A new action costs an entry in the registry and a step in the test over the real Host; a new button outside the registry costs a line in `parts.rs`; a new screen costs a scene. The rules see only what a scene or the walk shows, so a state that is in neither is not looked at. `NewSession` is the exception of item 5: the Host with no window refuses it (`not_available`) and the app with the window serves it, so the test proves which command and folder are sent and that the refusal is said, not that a conversation starts. This is only for the new app; the current one (moe-ui, moe) and the tests of data loss, integration, permissions and the GitHub filter do not change.
