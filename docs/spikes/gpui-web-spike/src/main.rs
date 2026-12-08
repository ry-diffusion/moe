fn main() {
    #[cfg(not(target_family = "wasm"))]
    gpui_web_spike::run();
}
