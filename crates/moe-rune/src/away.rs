//! What a browser does not have as a computer does: a thread.

use std::future::Future;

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

/// Does work that reads picked files: a browser gives their bytes later, so there it is a task of the page.
#[cfg(target_family = "wasm")]
pub(crate) fn later(_: &str, work: impl Future<Output = ()> + 'static) -> std::io::Result<()> {
    wasm_bindgen_futures::spawn_local(work);
    Ok(())
}

/// Elsewhere it runs on a thread of its own and must never wait: it is polled once.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn later(
    name: &str,
    work: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    spawn(name, move || {
        let done = std::pin::pin!(work)
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()));
        debug_assert!(done.is_ready());
    })
}
