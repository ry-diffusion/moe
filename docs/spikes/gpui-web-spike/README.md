# SPIKE: GPUI in a browser (card #341, ADR 0049 section 5)

Throwaway. Not part of the Moe workspace (own `[workspace]`).

```sh
cargo build --release --target wasm32-unknown-unknown --lib
wasm-bindgen --target web --out-dir pkg target/wasm32-unknown-unknown/release/gpui_web_spike.wasm
python3 -I serve.py 8099          # serves with COOP/COEP
node drive.mjs http://127.0.0.1:8099/index.html /tmp/spike   # headless Chrome over CDP, screenshots
```

Results are recorded in the ADR. Delete `target/` and `pkg/` when done (about 1.4 GB).
