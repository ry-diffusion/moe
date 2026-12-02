# FigCraft in-process renderer spike

Date: 2026-12-02 · FigCraft revision: `6975590011b3d8695441e4e4d224046267a41b95` · Host: macOS arm64 · Rust 1.99.0 · Cargo 1.99.0 · debug/dev builds

## Result

**No-go for replacing the Design tab's control-socket renderer today.** Opening, hit-testing, and drawing a `.figcraft` in Moe's process works without linking `figcraft-engine` or `ui-egui`, and `figcraft-render` exposes a viewport API (`render_view`) that could support tiled rendering. However, the measured costs outweigh the benefit:

1. **Memory in Moe's own process is too high.** Once `figcraft_text::scan_system_fonts()` is enabled (required so text actually draws), `phys_footprint` reaches **196–197 MB** right after opening (+157 MB from system font indexing alone) and **842–1,000 MB** after rendering the five largest frames at 1×, 2× and 4×. That exceeds standalone desktop FigCraft (~692 MB) and lands in the same ~1 GB range that rejected the WKWebView spike (card #112) — permanently inside Moe's process.
2. **Pixel parity requires FigCraft's build-time font bundle.** Shipped FigCraft builds embed `craft-fonts` (Inter, Roboto, Noto script fallbacks) via `CRAFT_FONTS_DIR` in `figcraft-text/build.rs`. Built from git without `CRAFT_FONTS_DIR`, `CRAFT_FONTS` is empty: without `scan_system_fonts()`, text is omitted altogether; with `scan_system_fonts()`, missing bundled faces fall back to local system fonts, leaving **3.86–8.94%** of pixels differing by > 8/255 (**2.64–5.78** mean abs channel diff) at 1× against FigCraft 0.19.0 reference renders.
3. **Compile-time and dependency tax is heavy.** The opt-in feature adds **189** package identities to `moe-figcraft` (**90** net new across the workspace), **8** new duplicate-version crate splits, and stretches a cold debug build of `moe-figcraft` from **27.72 s** to **6 min 18 s**.

ADR 0026 remains unchanged. This spike links only `figcraft-doc`, `figcraft-format`, `figcraft-geom`, `figcraft-render`, and `figcraft-text` behind an opt-in, default-off `native` feature in `crates/moe-figcraft`.

## What was measured

The benchmark opened a disposable copy of a representative multi-frame `.figcraft` document (132 top-level frames). `phys_footprint` is the macOS process memory metric (the benchmark process starts at 2 MB). Ranges below come from two one-pass runs each.

| Measurement | With `scan_system_fonts()` (text rendered) | Without font scan (text omitted) |
|---|---:|---:|
| Load time | 484–655 ms | 182–320 ms |
| Memory after load (`phys_footprint`) | 196–197 MB (+194 MB) | 39–40 MB (+37–38 MB) |
| Memory after rendering 5 largest frames at 1×, 2×, 4× | 842–1,000 MB (+645–803 MB) | 537–670 MB (+498–631 MB) |

Full-frame `render_node` timings (milliseconds) with `scan_system_fonts()` enabled, across two runs:

| Frame rank by area (page units) | 1× | 2× | 4× |
|---|---:|---:|---:|
| 1 (1440×2036) | 542–686 | 289–454 | 1,186–1,286 |
| 2 (1440×1260) | 212–240 | 316–378 | 1,074–1,542 |
| 3 (1440×1080) | 65–94 | 188–291 | 638–1,073 |
| 4 (1440×1080) | 74–87 | 219–260 | 720–860 |
| 5 (1440×960) | 65–67 | 200–223 | 652–671 |

Frame 1's 1× render pays cold text-shaping and layout cache warmup, so 2× is faster than 1× on that first frame. These are full-frame `render_node` calls; FigCraft's renderer also exposes `render_view` and retained/partial redraws, which a tiled canvas could use to bound pixel allocations and render work. That path was not benchmarked here.

### Hit-testing

Deep hit-testing via `figcraft_doc::geometry::hit_in_opts` (`deep: true`) at the center of each of the five largest frames succeeded on all five:

- First call (cold): **1,971 µs** (~2.0 ms)
- Subsequent frames (warm): **11–24 µs**

### Pixel fidelity

`native_bench` checks `moe_figcraft` discovery and compares against live `ui.render` when a FigCraft `--control` instance has the same document open in its front tab. During the final benchmark runs, no `--control` instance was running, so the live socket step was skipped.

Comparing the 1× native PNGs (with `scan_system_fonts()`) against the FigCraft 0.19.0 (`929ccc1e`) `ui.render` reference PNGs captured earlier from the same document (confirmed byte-for-byte identical to `figcraft-cli 0.19.0` on frame 5 at 4×):

| Frame rank (1× px) | Native PNG (no font scan) | Native PNG (with font scan) | Reference PNG | Mean abs diff (RGBA 0..255) | % pixels differing > 8 | Exact pixels |
|---|---:|---:|---:|---:|---:|---:|
| 1 (1440×2036) | 28 KB | 360 KB | 369 KB | 5.78 | 8.94% | 91.02% |
| 2 (1440×1260) | 44 KB | 159 KB | 166 KB | 2.64 | 3.86% | 96.11% |
| 3 (1440×1080) | 45 KB | 152 KB | 156 KB | 2.92 | 4.60% | 95.37% |
| 4 (1440×1080) | 34 KB | 159 KB | 163 KB | 3.31 | 4.70% | 95.27% |
| 5 (1440×960) | 50 KB | 175 KB | 181 KB | 2.92 | 4.79% | 95.17% |

Two causes explain the gap:

1. **Missing `craft-fonts` bundle:** `figcraft-text/build.rs` embeds Inter, Roboto, and fallback script faces only when `CRAFT_FONTS_DIR` is supplied at build time. Without it, `scan_system_fonts()` falls back to locally installed system faces, shifting glyph metrics and anti-aliasing on text layers.
2. **Revision delta:** the installed FigCraft 0.19.0 binary was built from commit `929ccc1e`, whereas this spike pins `69755900`.

## Build and dependency cost

Times below are wall-clock, `cargo build --locked`, starting from an empty temporary `CARGO_TARGET_DIR`. The baseline ran first, then the native build reused baseline artifacts and compiled its feature-only dependencies from scratch.

| Build | Cold build | Incremental rebuild after touching `src/lib.rs` |
|---|---:|---:|
| `moe-figcraft`, feature off | 27.72 s | 1.06 s |
| `moe-figcraft --features native` | 6 min 18 s | 1.31 s |

Debug binary sizes:

| Binary | Bytes | MiB |
|---|---:|---:|
| `target/debug/moe` (feature off) | 121,141,880 | 115.49 |
| `target/debug/moe` (`--features moe-figcraft/native`) | 120,984,648 | 115.34 |
| `target/debug/examples/native_bench` (feature on, renderer linked) | 20,743,104 | 19.78 |

`target/debug/moe` stays effectively unchanged because the app never calls `moe_figcraft::native`, so the linker strips the unreferenced renderer code. `native_bench` (~19.8 MiB standalone debug binary) gives a lower bound on the debug code size once the renderer and codecs are actually linked in.

Dependency graph impact (`cargo tree`):

- `cargo tree -p moe-figcraft`: **33** unique package identities with the feature off vs **222** with it on (**+189 added**; adding direct `figcraft-text` adds 0 net crates since `figcraft-render` already depends on it).
- `cargo tree --workspace`: **551 → 641** (**+90** net new package identities workspace-wide).
- `cargo tree -d --workspace`: **29 → 37** crate names with multiple semver versions (**+8 new version splits**):
  - `alloc-no-stdlib` 2/3, `alloc-stdlib` 0.2/0.3, `brotli-decompressor` 5/6
  - `core-graphics` 0.24/0.25, `core-text` 21/22
  - `read-fonts` 0.41/0.43/0.44
  - `tiny-skia` and `tiny-skia-path` 0.11/0.12

Heavy dependencies pulled in: `figcraft-format`'s full import and image-codec stack (HEIF, camera RAW, JPEG XL, TIFF, EXR, GIF, WebP), text shaping (`harfrust`, `skrifa`, `icu_segmenter`, `core-text`), and `rayon`. It does **not** pull in `figcraft-engine`, `figcraft-plugin`, or a new JS/Wasm runtime (Moe already includes Wasmtime for its own plugins).

## Recommendation and effort

Keep ADR 0026's control-socket + `figcraft-cli` path as the Design tab backend. Revisit an in-process renderer only if all three blockers are addressed:

1. **Tiled viewport rendering (`render_view`)** with a strictly bounded tile cache proves memory stays well below desktop FigCraft's footprint (currently ~196 MB just to load + scan fonts, rising to 842–1,000 MB across full-frame renders).
2. **Font parity** is solved cleanly (bundling `craft-fonts` via `CRAFT_FONTS_DIR` or reading FigCraft's font store without breaking Moe's build reproducibility or bloating the app bundle).
3. **The 6-minute cold build tax and 8 duplicate-version splits** (including `tiny-skia` and `core-graphics`/`core-text`) are accepted for the workspace.

**Effort estimate (if revisited):** **4–7 engineer-days** for a read-only native canvas in the Design tab (tiled `render_view` worker + bounded LRU tile cache, GPUI texture upload and zoom/pan, geometry-based hover/selection overlays, Alt-key distance measurements, and pixel/memory regression tests), plus **1–2 days** if build-time `craft-fonts` packaging is added.

**What remains impossible without `figcraft-engine` and `ui-egui`:**

- Editing the document (mutations, auto-layout reflow, component overrides, vector editing, undo/redo history).
- Observing unsaved live edits in an open FigCraft window (reading from disk only reflects saved state, whereas the control socket reflects the live in-memory document).
- Reproducing FigCraft's editor tools, property inspectors, layers/variables/assets panels, prototype player, and native export/plugin/collab commands. Moe would own and maintain any read-only selection chrome and Alt-distance overlays itself.

## Re-run

Copy a representative `.figcraft` file to a temporary path and point `FIGCRAFT_BENCH_DOC` at the copy. The benchmark writes PNGs only under the OS temp directory, never modifies the document, and issues only read-only `document.inspect` and `ui.render` requests to discovered `--control` apps.

```sh
FIGCRAFT_BENCH_DOC=/path/to/copy.figcraft \
  cargo run -p moe-figcraft --features native --example native_bench
```

To include live `ui.render` fidelity numbers, open the matching document in the front tab of FigCraft launched with `--control` before running. Set `FIGCRAFT_BENCH_NOREF=1` to skip reference renders and measure native timings alone.

To run the unit test for `native::render_frame` and `native::hit_test`:

```sh
cargo test -p moe-figcraft --features native
```

To compare cold and incremental package build times against an empty `CARGO_TARGET_DIR`:

```sh
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft --features native

touch crates/moe-figcraft/src/lib.rs
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft
touch crates/moe-figcraft/src/lib.rs
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft --features native
```

To compare debug binary sizes and dependency graphs:

```sh
cargo build --locked -p moe && stat -f '%z' target/debug/moe
cargo build --locked -p moe --features moe-figcraft/native && stat -f '%z' target/debug/moe
cargo tree -p moe-figcraft
cargo tree -p moe-figcraft --features native
cargo tree -d --workspace
cargo tree -d --workspace --features moe-figcraft/native
```
