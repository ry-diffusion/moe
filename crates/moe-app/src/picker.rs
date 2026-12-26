//! Whether the system gives its panel to choose files (MOE-1286). It has answered with nothing once, and the interface took the app down with it.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

/// Asks for the panel as the interface will, and lets it go. Only on the main thread, where a press is handled.
pub fn opens() -> bool {
    // SAFETY: `openPanel` takes nothing and gives an object or nil.
    #[allow(unsafe_code)]
    let panel: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSOpenPanel), openPanel] };
    if panel.is_none() {
        tracing::error!("the system gave no panel to choose files");
    }
    panel.is_some()
}
