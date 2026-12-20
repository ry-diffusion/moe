# Image viewer (card #738)

Clicking a picture in the chat opens a lightbox over the whole window (`crates/moe-ui/src/lightbox.rs`). `MOE_LIGHTBOX=0` brings back the old dialog.

![before](card-738-before.png) ![after](card-738-after.png)

Before: the old dialog, in an 860 px box, with the sidebar left uncovered. After: the viewer, with the picture fitted, the neighbours peeking, the name, "2 de 3" and a round ×.

## Open latency (headless, `lightbox_tests::open_latency_*`)

| | frames until the picture is on screen | time |
|---|---|---|
| before (dialog + morph) | 28–37 | 283–290 ms |
| after (lightbox) | 1 | 0.4–0.7 ms to the first frame; the motion from the thumbnail then runs for 220 ms |

The first frame of a 4000×3000 picture takes 0.7 ms. The full-size decode runs in gpui's asset loader, and the thumbnail stands in until it lands.

## Colour

The scrim is drawn under the picture, and the picture is drawn at full opacity. In a real window (Display P3 capture converted to sRGB), every accent pill of a test export matches the file within 1/255.
