# Card #626: animated bot avatars

## What shipped

The chibis are drawn in code (vector paths, MIT with the repo, no art files): `crates/moe-ui/src/avatar_art.rs`
(Moe: accent-coloured hoodie, ahoge, star clip; Fujoshi: lilac, glasses, twin tails, bow, hearts when happy),
`crates/moe-ui/src/avatar.rs` (state machine: idle, thinking, speaking, happy, sad, sleeping; every channel is a spring
on SMOOTH/SNAPPY through `motion::SpringValue`, so transitions are interruptible) and `crates/moe/src/view/avatars.rs`
(which character and mood, from what the session is doing). Seen in: the working line, the newest answer (still frames
on older ones), the sidebar footer (in place of the letter) and the empty screen. Moe and Fujoshi bots are drawn; other bots
keep their letter or emoji.

Cost: a timer only while the view is visible: 30 fps while she acts, 15 idle, 10 asleep, none when the window is hidden
or covered, none under Reduce motion (the expression changes, nothing moves).
Measured on a debug build in a sandbox HOME, empty screen (big chibi plus footer chibi), window shown: 7-8% of a core;
window hidden: 0.3%. Release will be well below the debug figure (paths are tessellated every frame).

Art preview: `AVATAR_SVG=/tmp/sheet.svg cargo test -p moe-ui dump_sheet -- --ignored`, then open the SVG.

## Research that led here (Inochi2D / Live2D / Rive)

The first plan was to pick a runtime. The decision changed to art drawn in code; Inochi2D stays for #627 when there is art.
The spike crate was removed from the branch. What it found:

Only the Inochi2D path was run live. Code: `spikes/avatar-lab` (standalone crate, own lockfile, no
workspace or moe-proto/moe-daemon change) and `crates/moe/src/avatar_lab.rs` (debug window, off unless
`MOE_AVATAR_LAB=<local .inp>` is set). The sample model is Arch-chan (CC0, Speykious/arch-chan, ships both
`.inp` and `.moc3`), kept outside the repo under `~/Library/Application Support/Moe/avatar-lab/models`.

Run: `cd spikes/avatar-lab && cargo build`, then

Measure: `python3 -I spikes/avatar-lab/measure.py <helper> <model.inp>`.

## Comparison

| | Inochi2D (inox2d) | Live2D Cubism | Rive (rive-rs) |
|---|---|---|---|
| Ran in Moe | yes, 5 states | no | no |
| Licence | BSD-2 (inox2d), model CC0 here | Cubism Core proprietary, not redistributable; Release License for businesses >10M JPY/yr, signed >=1 month before release; Components under Live2D Open Software License | MIT, but **Rive no longer maintains this runtime** (README warning, 2026) |
| In the public repo | yes | Core no: user downloads it | yes, but dead upstream |
| Rendering | OpenGL (git main); wgpu renderer is stuck at 0.1.0 | Web SDK in a wry webview | Vello + C++ runtime (cc build) |
| Models | Inochi Creator (free), Arch-chan/Midori/Aka | most ready-made models (moc3) | Rive editor (account), .riv marketplace |
| Effort | medium: git dep, hidden GL window, own rig-to-state table | high: licence flow + download + webview bridge | not worth it: unmaintained |

## Findings (Inochi2D)

- crates.io `inox2d 0.2.0` panics (`attempt to subtract with overflow`, params.rs:85) on 1-D params of a
  real rig, and its `inox2d-wgpu 0.1.0` only exists for it. The maintained path is git main + `inox2d-opengl`
  (pinned to rev d4dd9dd); the OpenGL context is a hidden winit window, frames are read back and sent as PNG.
- Visual: Arch-chan renders correctly; blink, breathe, head look-up (thinking), jaw (speaking), smile + tilt
  (happy), brows down + head down (sad). Param names are per rig, so each character needs a state table.
- Debug build, 256 px, 30 fps (so absolute CPU is inflated; PNG encode and CPU mesh deform are unoptimised):
  animating about 45-48% of one core, 77 MB RSS (215 MB at load), **paused 0.0% CPU, 0 fps**.
  GPU: system-wide "Device Utilization" was noisy (15-20%, same as baseline with nothing running), so no
  per-process GPU number was obtained; the paused helper does no GL work (event loop in `Wait`).
- Binary: helper debug binary 7.7 MB. Not measured in release (debug builds only tonight).
- Pause rule: the panel pauses the helper when its window loses focus or reduce-motion is on.

## Not verified

- The Moe debug window was compiled but not launched (a second Moe instance would share the user's DB).
- Live2D and Rive were not run: Cubism Core needs a licence click-through download, and rive-rs is unmaintained.

## Recommendation

Inochi2D. It is the only one that fits an open repo end to end. Next: render at a face crop, release-build
the CPU numbers, replace PNG-over-stdout by raw RGBA or shared memory, and an ADR before any of it enters moe.
Live2D stays a later optional plugin if the user wants ready-made models and accepts the licence.

## Card #636: the chibi rests when nothing happens

The 15 fps breathing and the endless 10 fps sleep loop cost 7-8% of a core in a debug build. Now `AvatarState` has a
*rest frame*: idle, 5 s after the last event (mood change, text, un-parking) she stops breathing and holds one frame,
and `AvatarView` stops stepping frames. What wakes the timer for a moment: a two-frame blink every 4-8 s (never two
double blinks in a row), a head tilt every 40-80 s, and the "z z z" of sleep (a 1.4 s burst, then ~3 s at rest). The
view sleeps on a one-shot timer until the next burst is due; an event bumps an epoch so a task asleep on a long timer is
replaced at once. Thinking, speaking, happy and sad are untouched (30 fps, never at rest).

Only one chibi animates: the biggest on screen (the hero beats the footer; a conversation's chibi beats the footer on a
tie). The others are *parked*: idle they hold the rest frame, no blinks, no breathing; they still react to events.
The tessellated paths of the rest frame are cached in the view (`RestPaths`), keyed by pose, character, accent and
position, so a re-render at rest paints the same paths instead of tessellating again.

Measured (debug build, sandbox HOME, empty screen, window visible, machine under load ~4): 60 s average 3.4-3.75% of a
core. The same build with the chibi forced to never animate measures 3.2-3.45%, so the chibi now costs about 0.3 points
(it was 5+); the rest is the app's other redraws (the composer's caret blink, a full-window draw each time).

## Card #643: the blob mascot

The humanoid chibis were dropped (too unsettling): the avatar is now a flat blob in the style of the team avatars the
user pointed at: one solid colour (no outline, no shine, no shadow), a soft lopsided ball, and two short white pill eyes
close together, up and to the right of the centre. Moe is the fixed orange #d47554 of the logo (not the theme accent);
Fujoshi is the same blob in pink with a thin white ring around one eye. Mood, in that same minimal vocabulary: idle
breathes (squash and stretch) and blinks in the #636 bursts; thinking slides the pills up and to the side with a slow
sway (and the bubble); speaking bounces once per syllable; happy has ^ ^ eyes and a hop; sad flattens a little, the
pills sink and lean, and a tear runs; sleeping has two lying-down dashes and z z z.

Two drawings, picked by size (`Detail::for_size`): `Small` (32 px and under: footer, sidebar items, working line) is the blob and two
bigger pills (no ring) with bolder decorations; `Full` is for the empty screen and bigger. The footer
mascot hops once (320 ms) when the pointer enters it; nothing under Reduce motion.

Contact sheet, committed as `avatars-643-sheet.png` (6 moods x 2 characters x 24, 48, 128 px): `AVATAR_SVG=/path/sheet.svg cargo test -p moe-ui dump_sheet --
--ignored`, then `rsvg-convert sheet.svg -o sheet.png`.

Idle CPU, measured like #636 (debug build, sandbox HOME, empty screen, window visible, 60 s after 25 s), final blob,
three alternating pairs in one session: the build as it is, and the same build with the mascot's frame timer forced off
(it never animates). CPU over 60 s, in % of one core (machine load average at the start of each run in brackets):

| run | animated | never animates |
|---|---|---|
| 1 | 1.18 (45) | 4.08 (39) |
| 2 | 3.70 (58) | 3.20 (18) |
| 3 | 3.97 (20) | 3.32 (47) |
| mean | 2.95 | 3.53 |

The machine never got calm (load 18-58, other builds running), so the absolute numbers are noisy: the spread between
runs is larger than any difference between the two columns. What the table does show is that the animated mascot is
not above the one that never animates, and both sit in the #636 range (3.4-3.75%, taken at load ~4). The wake-up
schedule is the #636 one (same bursts, same frame rates) and a frame now builds 3 to about 10 paths instead of about 60.
