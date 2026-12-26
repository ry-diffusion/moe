//! What a browser does not have as a computer does: a thread.

/// Does it on a thread of its own; in a browser, which has none for us, at once.
pub(crate) fn spawn(name: &str, job: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    #[cfg(target_family = "wasm")]
    {
        let _ = name;
        job();
        Ok(())
    }
    #[cfg(not(target_family = "wasm"))]
    std::thread::Builder::new()
        .name(name.into())
        .spawn(job)
        .map(drop)
}
