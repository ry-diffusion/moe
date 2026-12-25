# What floats over the conversation in the Rune app blurs what passes under it

Status: accepted
Date: 2026-12-25
Card: MOE-1242

## Context

The conversation ended in a straight line above the message box, with a strip always kept free for the button that goes to the end; the box and that button were solid. The glass of `moe-kit/src/floating.rs` was off until the user decided. On 2026-12-25 the user asked for these surfaces to have no fill and to blur what is behind them.

## Decision

1. The blur (`Glass::Frosted`) is on, on every system. One value turns it off: `State::glass` in `moe-rune/src/app.rs`; `Glass::Solid` there brings the solid surface back everywhere. "Reduce transparency" always gives the solid one. The lens stays only to be measured (`MOE_RUNE_GLASS=lens` in the program of made-up data).
2. The conversation takes the whole height. The box, the notices over it (now one surface), the button to the end, and the menus and lists that open from the box use the surface of `floating.rs`. The box floats in one part (`over-talk`) whose height the layout gives in the same commit, and the end of the conversation has that much room after it. The button takes no room.
3. The row under the box has no surface: a piece of the conversation's own colour behind it, which starts behind the lower corners of the box, hides the cut.
4. The words on the surface are held to 4.5:1 with the worst that can be under it (white in the dark theme, black in the light one, also under a lit part), by calculation: `on_glass` moves only the inks that fall short. A test in `floating.rs` checks it in each style of the chat. A style that gives the box its own colour keeps it: the box blurs under that colour instead of the conversation's.
5. "Plugins" is in the first row under the box and goes to a second line only when it does not fit.

## Options considered

The lens on the Mac: it needs a graphics card for every image and is harder to read over. A more see-through surface: every quiet ink would have to become as strong as the main one. The box inside the scrolled content, held at its end: it would be mounted again when the conversation loads and lose the caret. A strip that fades the conversation out: it hides what the user asked to see pass under.

## Consequences

What is added to the box takes its kit from `on_glass`.

### Cost of the frame

A relative comparison, not the Mac's number: debug build, no window and no graphics card (the processor paints the blur), scale 1, 60 frames of scrolling a long conversation, dark theme, 5 alternated rounds on a busy machine. Mean processor time per frame:

| | Solid | Blur |
| --- | --- | --- |
| Median of the rounds | 13.2 ms | 32.0 ms |
| Best round | 12.7 ms | 23.5 ms |
| View and layout only, median | 4.7 ms | 4.0 ms |

The view and the layout cost the same within the noise; what is added is the painting of the blur, about twice the frame when the processor does it. The blurred area is only the box, the notices, the button and the open menus. The cost on a graphics card was not measured: `measure_the_frame_with_and_without_blur` in `tests/it/glass.rs` does it on a Mac.

### Contrast

The lowest ratio over black, middle grey and white under the surface, by calculation:

| | Main text | Every other ink |
| --- | --- | --- |
| Default style, light | 9.85 | 4.55 |
| Default style, dark | 6.91 | 4.55 |
| Antigravity style, light | 9.98 | 4.55 |
| Antigravity style, dark | 6.61 | 4.55 |
