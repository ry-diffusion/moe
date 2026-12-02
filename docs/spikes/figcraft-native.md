# FigCraft in-process renderer spike

Date: 2026-12-02 · FigCraft revision: `6975590011b3d8695441e4e4d224046267a41b95` · Host: macOS arm64 · Rust 1.99.0 · Cargo 1.99.0 · debug/dev builds

## Result

**No-go for replacing the Design tab's control-socket renderer today.** Opening and drawing a `.figcraft` in Moe's process works, and FigCraft's renderer has a viewport API that could support tiles. The spike did not establish pixel parity with the app, while the opt-in graph adds 189 package identities to `moe-figcraft`, several codec and font stacks, and eight new duplicate-version crate names across the workspace. Reconsider after measuring the viewport path against `ui.render` and deciding whether the additional dependency and version splits are acceptable.

ADR 0026 remains unchanged. This spike does not link `figcraft-engine` or `ui-egui`; it only exercises document loading, geometry hit-testing, and the CPU renderer.

## What was measured

The benchmark opened a temporary copy of the test document. `phys_footprint` is the macOS process memory metric; the benchmark process started at 2 MB. The table gives ranges from two one-pass runs; load time, render time and retained allocator memory varied between runs.

| Measurement | Result |
|---|---:|
| Load time | 182–320 ms |
| Memory after load | 39–40 MB (+37–38 MB) |
| Memory after rendering the five largest frames at 1×, 2× and 4× | 537–670 MB (+498–631 MB after load) |

Full-frame render time, milliseconds, across the same two runs:

| Frame rank by area | 1× | 2× | 4× |
|---|---:|---:|---:|
| 1 | 58–94 | 235–335 | 1,084–1,173 |
| 2 | 112–358 | 287–456 | 1,029–1,611 |
| 3 | 54–91 | 186–299 | 797–1,289 |
| 4 | 83–84 | 239–282 | 760–1,083 |
| 5 | 51–81 | 156–277 | 603–995 |

These are full-frame `render_node` timings. FigCraft's locked renderer revision also exposes `render_view` for drawing a page viewport, plus retained/partial redraw support; a tile implementation could render less work and hold less pixel memory. That path was not benchmarked here, so the table does not predict tile performance.

**Pixel fidelity was not measured.** `moe-figcraft` discovery found no running `--control` app. The benchmark therefore skipped `ui.render`; it saved no reference PNGs and reports no pixel difference. When available, the comparison uses mean absolute RGBA channel difference and percentage of pixels with any channel differing by more than 8.

## Build and dependency cost

Times below are wall-clock, `cargo build --locked`. The temporary target started empty; the baseline ran first, then the native build reused the baseline artifacts and compiled its feature-only dependencies from scratch.

| Build | Cold build | Incremental rebuild after touching `src/lib.rs` |
|---|---:|---:|
| `moe-figcraft`, feature off | 27.72 s | 1.06 s |
| `moe-figcraft --features native` | 6 min 18 s | 1.31 s |

For the Moe debug executable, the measured file sizes were:

| Build | Bytes | MiB |
|---|---:|---:|
| `cargo build -p moe` | 121,141,880 | 115.49 |
| `cargo build -p moe --features moe-figcraft/native` | 120,984,648 | 115.34 |

The executable stays essentially the same size because the app does not call the new API; the linker omits the unreferenced renderer code. This is not the size of an integrated canvas.

`cargo tree -p moe-figcraft` had 33 unique package identities with the feature off and 222 with it on: **189 added**. Across the whole workspace, the feature activated 90 package identities not present in the feature-off graph (551 → 641), because some dependencies were already used elsewhere.

`cargo tree -d --workspace` showed 29 crate names with multiple versions before activation and 37 after it. The eight additional version splits are:

- `alloc-no-stdlib` 2/3, `alloc-stdlib` 0.2/0.3, `brotli-decompressor` 5/6
- `core-graphics` 0.24/0.25, `core-text` 21/22
- `read-fonts` 0.41/0.43/0.44
- `tiny-skia` and `tiny-skia-path` 0.11/0.12

The added graph includes `figcraft-format`'s import and image-codec stack (including HEIF, RAW, JPEG XL, TIFF and EXR support), font shaping, and Rayon. It does not include `figcraft-engine`, `figcraft-plugin`, or a new JavaScript/Wasm runtime. Moe already has Wasmtime through its existing plugin dependencies; it is not introduced by this feature.

## Recommendation and effort

Keep the socket-rendered Design tab as the default. A read-only native canvas is technically plausible, especially if it uses `render_view` for visible page regions and bounds its tile cache. The measured full-frame memory and scale-4 timings make rendering complete frames on every pan or zoom a poor fit, and the missing app comparison leaves fidelity unproven.

If revisited, estimate **4–7 engineer-days** for a focused read-only canvas: viewport/tile rendering and cache invalidation, GPUI presentation, geometry-based hover/selection overlays, Alt-distance measurements, then parity and performance checks. This excludes editing, undo, and FigCraft's own editor panels and tools.

Without `figcraft-engine` and `ui-egui`, this spike can render a document and return a deepest hit layer id, but it cannot perform FigCraft edits or undo, or reproduce the editor's tools, panels, and interaction behavior. Moe would own its selection visuals and distance labels.

## Re-run

Use a disposable copy of a representative `.figcraft`; point `FIGCRAFT_BENCH_DOC` at that copy. The benchmark writes native PNGs only under the operating system's temporary directory. It never writes the document and sends only `document.inspect` and `ui.render` read-only requests to discovered control apps.

```sh
FIGCRAFT_BENCH_DOC=/path/to/copy.figcraft \
  cargo run -p moe-figcraft --features native --example native_bench
```

For a fidelity comparison, open the matching document in the front tab of FigCraft with `--control` enabled before running. The benchmark skips comparison when it cannot match the front document.

To compare cold package build time, use a new empty `CARGO_TARGET_DIR` (the example path must not already exist) and run the feature-off build followed by the native build:

```sh
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft --features native
```

With both builds warm, touch the library source and repeat each build to time a package rebuild:

```sh
touch crates/moe-figcraft/src/lib.rs
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft
touch crates/moe-figcraft/src/lib.rs
CARGO_TARGET_DIR=/tmp/figcraft-spike-target cargo build --locked -p moe-figcraft --features native
```

To compare debug executable sizes, build with the feature off and on and read `target/debug/moe` after each build:

```sh
cargo build --locked -p moe
stat -f '%z' target/debug/moe
cargo build --locked -p moe --features moe-figcraft/native
stat -f '%z' target/debug/moe
```

For dependency comparisons, compare `cargo tree -p moe-figcraft` with `cargo tree -p moe-figcraft --features native`, and compare `cargo tree -d --workspace` with `cargo tree -d --workspace --features moe-figcraft/native`.
