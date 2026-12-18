# moe-web-app bundle size (card #722, ADR 0099)

Measured on 2026-12-18 with `scripts/build-web-app.sh` (profile `web-release`: `opt-level = "s"`, fat LTO, one codegen unit, `panic = "abort"`;
`wasm-bindgen 0.2.130 --target web --remove-name-section --remove-producers-section`; binaryen 134 `wasm-opt -Oz`; `brotli -q 11`). Single-threaded
build on stable, the frame of `moe-ui` plus the read-only shell, fonts embedded, nothing served yet.

| artifact | bytes | MB |
|---|---|---|
| wasm, wasm-bindgen output (name section kept) | 33,510,079 | 33.5 |
| wasm, wasm-bindgen output (names removed, what the script ships) | 19,660,745 | 19.7 |
| js glue | 173,843 | 0.17 |
| wasm, brotli -q 11 | 4,813,522 | 4.8 |
| wasm, `wasm-opt -Oz` | 17,162,609 | 17.2 |
| wasm, `wasm-opt -Oz` + brotli -q 11 | 5,017,245 | 5.0 |
| fonts inside the wasm (4 x Atkinson ttf) | 265,620 | 0.27 |
| icons directory (next to the wasm) | 229,376 | 0.23 |

## Reading

- **What goes on the wire is about 4.8 to 5.0 MB** (brotli). That is the number to budget against.
- **`wasm-opt -Oz` helps the raw file (19.7 to 17.2 MB, 13%) but not the compressed one**: raw plus brotli is 4.81 MB, optimised plus brotli is
  5.02 MB (4% larger). Brotli already removes what `wasm-opt` removes, and the optimiser's output compresses a little worse. For serving, skip
  `wasm-opt`; run it only if parse and instantiate time (which follows the raw size) turns out to matter on phones. The script still reports both.
- **The name section is 13.8 MB of the first row**; `--remove-name-section` is on in the script. Debug builds keep names.
- Fonts are 1.4% of the raw wasm. The weight is code: the whole of `moe-ui` (every screen of ADR 0097), gpui and its text and layout stack, and
  `syntect` with its syntax set (the `syntect` feature is on through the workspace `gpui` dependency).

## What this says for the budget (ADR 0049 phase 4)

- First paint needs the full 4.8 MB over the link; on a tailnet or a tunnel that is a few seconds, cached afterwards by content hash (ADR 0049
  section 4: `ETag` by hash, `Cache-Control` for the bundle).
- Levers not tried yet, in the order I would try them: feature-gate `syntect` out of the web build (its dumps are the likely largest single
  piece), drop the screens a remote reader never opens from the web build (Settings, Task Manager, design) behind a feature, then
  `twiggy`/`cargo bloat` to see the rest. A decision on a budget (say 3 MB brotli) is left for part 2, when the daemon serves the bundle.
- Not measured: instantiate time and memory in a browser (no browser run in this card; the dev transport cannot reach a daemon until #543).
