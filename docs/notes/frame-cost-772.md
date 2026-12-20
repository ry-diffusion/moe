# Frame cost and why the window re-renders (card #772)

The report: "the app does not run at a smooth 60 fps". What was measured, what was found, and where the fix goes (card #776).

## How to measure

- `MOE_FRAME_STATS=1` on the live app logs once a second (tracing target `moe::perf`): renders, mean, p95, max and renders over 16.7 ms of
  `Moe::render` (the element build only, not layout or paint).
- `cargo nextest run -p moe --run-ignored only -E 'test(perf_772)' --no-capture` draws the card's scenes in the headless harness and prints
  mean / p95 / frames over 16.7 ms and renders per second. It is CPU only (render, layout, prepaint, paint on the test platform): the GPU, the
  glass blur and the compositor are not in it (waived on the card). Run it on a quiet machine: a cargo build running beside it pushed frames
  over 16.7 ms.
- Regression tests (in the gate): an idle window renders at most 5 times in 2 s (today 4, the caret blink); a running session at most 40 a second (today ~17).

## Numbers (1400x900, 400 turns; mean / p95 ms / frames over 16.7 ms)

| Scene | Release | Debug, quiet |
|---|---|---|
| scroll, glass off | 3.03 / 5.92 / 0 | 2.47 / 4.98 / 0 |
| scroll, glass on | 2.76 / 5.58 / 0 | 1.55 / 2.60 / 0 |
| sidebar close + open | 2.01 / 4.66 / 0 | 1.04 / 2.39 / 0 |
| Chat/Code tab switch | 2.69 / 3.88 / 1 | 0.69 / 1.36 / 0 |
| running (spinner) | 1.16 / 5.17 / 0 | 0.27 / 0.95 / 0 |

Debug versus release is not the cause here. With another `cargo` compiling, debug rose to 8.2 / 16.1 / 5 on the scroll scene. `moe-ui` at
`opt-level = 2` in the dev profile gave no gain (within the noise), so no profile change is proposed.

## The cause

The whole window is one view, `Moe`. gpui re-renders a view when an entity it read while rendering notifies, and `with_animation` re-renders
the current view, which is the window.

- Idle: the composer's `InputState` notifies every 500 ms (caret blink), `Moe` read it, so the whole window is rebuilt twice a second
  (the composer entity notified 4 times in 2 s and the window rendered 4 times).
- Animations: spinner (12 steps/s), shimmer, pulses each step on their own clock; the window renders at the union: ~17 a second with a running
  session, 40-75 a second while scrolling or in a panel animation.

Each render is 1-3 ms, so the headless harness shows no frame over the budget on a quiet machine, but the work is wasted and it is what is left
to look at on a real display.

## Where the fix goes

Card #776: put the composer and the animated bits (spinner, shimmer, pulses) in views of their own (`cx.new` + a cached `AnyView`), and stop
`Moe::render` from reading the composer's `InputState`; the render counter above is its test (idle toward 0, running only the animated view).
It touches the composer, `frame.rs` and the animation files, and sits beside the chat and sidebar that #740, #756 and #755 edit.

## What card #776 found about the fix (gpui's invalidation)

A view that notifies marks itself and all its ancestors dirty (`Window::mark_view_dirty` walks the dispatch tree upward); a dirty
ancestor is rendered again even when its child is behind `.cached`. `moe-ui::perf::ancestor_probe` pins it: a parent with a cached child
renders once when the child notifies. So moving the caret or the spinner into entities of their own does **not** take `Moe::render` to 0:
every notify under `Moe` still runs `Moe::render` once. The only way to make that render cheap is to make `Moe::render` build almost
nothing (chat, sidebar, composer, title bar each a cached view with its own entity and state), which is a restructuring of
`Ui::frame` (generic over `ShellReads`/`ShellActions`, with `cx.listener` bound to `Moe` everywhere), not a local change.

### What #776 did instead (and the numbers)

Cut the frequency at the source (follow-up for the restructuring: card #803):

- The composer's caret keeps its 500 ms phases but stops blinking, visible, 5 s after the last focus/edit/movement
  (`moe_ui::theme::set_caret_policy`, gpui-base's `CursorBlink::with_idle_timeout`): an idle window renders 0 times.
- Spinner (8 steps/s), shimmer (125 ms steps), sidebar pulse (1000 ms/8), glyph (1250 ms/10), permission pulse (1500 ms/12) and the
  thinking verb (2500 ms/verb) are all `repeat_synced` on one 125 ms grid, so a running session renders 8 times a second, not at the union
  of 8, 10 and 12 steps.

Debug, quiet, 400 turns (renders/s; mean / p95 ms):

| Scene | Before | After |
|---|---|---|
| running (spinner) | 17.0 (0.65 / 2.89) | 9.5 (0.27 / 1.71) |
| idle, caret blinking in its first 5 s | 2.0 | 2.0 (0 after the timeout, tested) |
| scroll / sidebar / tab switch | 72 / 44 / 58 | unchanged (they render per frame by design) |

Tests: `an_idle_unfocused_window_does_not_render`, `a_focused_idle_composer_stops_blinking`, `a_running_session_renders_cheaply_and_on_one_grid`
(≤ 12 a second, p95 < 8 ms, no frame over 16.7 ms), and the ancestor probe.
