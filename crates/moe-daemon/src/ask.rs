//! The daemon's waits for its Host (card #545). The daemon has no UI thread: its pump, its MCP listener and its startup are plain threads that
//! may wait for the actor. The handle has no blocking `call`/`read` any more (the shell must never wait); these are the same two waits, built
//! on the awaited message, living here where the wait is legitimate.

use moe_host::actor::HostHandle;
use moe_host::host::Host;

pub trait Ask {
    /// Runs `f` on the Host's thread and waits for its answer. `None` when the actor is gone.
    fn call<R: Send + 'static>(&self, name: &'static str, f: impl FnOnce(&mut Host) -> R + Send + 'static) -> Option<R>;
    /// [`Ask::call`] for a message that only reads the Host.
    fn read<R: Send + 'static>(&self, name: &'static str, f: impl FnOnce(&Host) -> R + Send + 'static) -> Option<R>;
}

impl Ask for HostHandle {
    fn call<R: Send + 'static>(&self, name: &'static str, f: impl FnOnce(&mut Host) -> R + Send + 'static) -> Option<R> {
        futures::executor::block_on(self.call_async(name, f))
    }

    fn read<R: Send + 'static>(&self, name: &'static str, f: impl FnOnce(&Host) -> R + Send + 'static) -> Option<R> {
        futures::executor::block_on(self.call_async(name, move |h| f(h)))
    }
}
