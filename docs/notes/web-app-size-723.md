# wasm-opt against brotli, measured again for serving (card #723, ADR 0100)

Re-measured on 2026-12-18 with `scripts/build-web-app.sh` (same profile and tools as the #722 note: wasm-bindgen 0.2.130, binaryen `wasm-opt -Oz`, `brotli -q 11`).

| artifact | bytes |
|---|---|
| wasm, wasm-bindgen output | 19,660,745 |
| wasm, brotli -q 11 | 4,812,545 |
| wasm, `wasm-opt -Oz` | 17,162,609 |
| wasm, `wasm-opt -Oz` + brotli -q 11 | 5,017,088 |

Result: `wasm-opt` makes the file that goes on the wire 204,543 bytes (4.2%) larger. The served bundle is the wasm-bindgen output plus its brotli sibling;
`WEB_WASM_OPT=1` ships the optimised file only if a later measurement of instantiate time on phones shows a reason (the raw size is 12.7% smaller).
The bundle packed by the script is 61 files (62 URL paths with `/`), content-hashed under `assets/`, with a `manifest.json` of SHA-256s that the daemon checks at start.
