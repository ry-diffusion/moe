//! What the engine does its own way on a Mac: the framework is loaded by hand, AppKit wants an application object, and frames
//! leave as surfaces through Mach ports.
#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use cef::{
    AcceleratedPaintInfo, CefString, CommandLine, ImplCommandLine as _, Settings, args::Args,
};

use crate::clipboard;
use crate::ring::{self, Gpu};

pub use crate::ring::Ring;

pub const SHARED_TEXTURE: i32 = 1;

static PORT: OnceLock<u32> = OnceLock::new();
static FRAMES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static GPU: Option<Gpu> = Gpu::new();
}

/// The framework, loaded, and the private clipboard: dropped when CEF is shut down.
pub struct Loaded {
    _framework: cef::library_loader::LibraryLoader,
    /// Whether the clipboard is one of the engine's own.
    apart: bool,
}

impl Drop for Loaded {
    fn drop(&mut self) {
        // Never the person's: letting that one go would take it from every program.
        if self.apart {
            clipboard::forget();
        }
    }
}

/// Loads the framework, makes the application object and, with `apart`, keeps the person's clipboard apart.
pub fn load(apart: bool) -> Option<Loaded> {
    let exe = std::env::current_exe().ok()?;
    let loader = cef::library_loader::LibraryLoader::new(&exe, false);
    if !loader.load() {
        return None;
    }
    let _ = cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
    app_object::init();
    (!apart || clipboard::keep_the_persons()).then_some(Loaded {
        _framework: loader,
        apart,
    })
}

/// The same for a helper process, where the sandbox goes on before the framework is loaded.
pub fn load_helper(
    args: &Args,
) -> Option<(cef::sandbox::Sandbox, cef::library_loader::LibraryLoader)> {
    let mut sandbox = cef::sandbox::Sandbox::new();
    sandbox.initialize(args.as_main_args());
    let exe = std::env::current_exe().ok()?;
    let loader = cef::library_loader::LibraryLoader::new(&exe, true);
    loader.load().then_some((sandbox, loader))
}

/// The service Moe takes the frames on.
pub fn frames_to(service: Option<String>) {
    let _ = PORT.set(service.map_or(0, |name| ring::look_up(&name)));
}

pub fn settings(_: &mut Settings) {}

/// What CEF says a pointer is here.
pub type Pointer = *mut u8;

pub fn switches(line: &mut CommandLine, _person: bool) {
    // No Keychain item.
    line.append_switch(Some(&CefString::from("use-mock-keychain")));
}

/// Marks a downloaded file as one of the web, unless it is marked: without it macOS opens a program with no question.
pub fn from_the_web(path: &std::path::Path) {
    use std::os::unix::ffi::OsStrExt as _;
    unsafe extern "C" {
        fn setxattr(
            path: *const c_char,
            name: *const c_char,
            value: *const c_void,
            size: usize,
            position: u32,
            options: c_int,
        ) -> c_int;
    }
    const XATTR_CREATE: c_int = 2;
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return;
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let mark = format!("0081;{:08x};Moe;", now.map_or(0, |t| t.as_secs()));
    // SAFETY: both names end in a zero, and `mark` is alive and this long.
    unsafe {
        let name = c"com.apple.quarantine".as_ptr();
        setxattr(path.as_ptr(), name, mark.as_ptr().cast(), mark.len(), 0, XATTR_CREATE);
    }
}

pub fn popup_at(ring: &mut Ring, at: Option<(usize, usize)>) {
    ring.popup_at(at);
}

/// Hands Moe a copy of the frame CEF painted, or of the last one with the page's popup over it.
pub fn painted(
    ring: impl FnOnce(&mut dyn FnMut(&mut Ring, u64)),
    info: &AcceleratedPaintInfo,
    popup: bool,
) {
    let from = info.shared_texture_io_surface as *const c_void;
    let (width, height) = (info.extra.coded_size.width, info.extra.coded_size.height);
    let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else {
        return;
    };
    let number = FRAMES.fetch_add(1, Ordering::Relaxed);
    GPU.with(|gpu| {
        let Some(gpu) = gpu else { return };
        ring(&mut |ring, page| {
            let own = if popup {
                gpu.popup(ring, from, width as usize, height as usize)
            } else {
                gpu.copy(ring, from, width as usize, height as usize)
            };
            if let Some((own, width, height)) = own {
                ring::send(
                    PORT.get().copied().unwrap_or(0),
                    own,
                    page,
                    number,
                    width as u32,
                    height as u32,
                );
            }
        });
    });
}

mod app_object {
    use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
    use objc2::{ClassType, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::Bool};
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    define_class!(
        // SAFETY: NSApplication may be subclassed, and nothing is stored.
        #[unsafe(super(NSApplication))]
        #[thread_kind = MainThreadOnly]
        struct EngineApplication;
        // SAFETY: the methods have the signatures CEF's protocols declare.
        unsafe impl CrAppProtocol for EngineApplication {
            // SAFETY: as above.
            #[unsafe(method(isHandlingSendEvent))]
            unsafe fn is_handling(&self) -> Bool {
                Bool::NO
            }
        }
        // SAFETY: as above.
        unsafe impl CrAppControlProtocol for EngineApplication {
            // SAFETY: as above.
            #[unsafe(method(setHandlingSendEvent:))]
            unsafe fn set_handling(&self, _value: Bool) {}
        }
        // SAFETY: CefAppProtocol only joins the two above.
        unsafe impl CefAppProtocol for EngineApplication {}
    );

    pub fn init() {
        // SAFETY: the first call for the application object, on the main thread, before CEF.
        let app: Retained<NSApplication> =
            unsafe { msg_send![EngineApplication::class(), sharedApplication] };
        app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    }
}
