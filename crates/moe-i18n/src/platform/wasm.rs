/// The browser has no OS language setting Moe can read synchronously without `web-sys`;
/// `lib.rs` falls back to `LANG` (absent on wasm) and then to the default locale. A client
/// that wants `navigator.language` passes it in explicitly instead.
pub fn preferred_locale() -> Option<String> {
    None
}
