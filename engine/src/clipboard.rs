//! The engine has a clipboard of its own (ADR 0194). Input here is real, so a page may write, read, paste and cut. Every one of
//! those is done by this process, not by the renderer, through `+[NSPasteboard generalPasteboard]`: here it answers a private one.
#![allow(unsafe_code)]

use std::sync::OnceLock;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, Imp, Sel};
use objc2::{ClassType, msg_send, sel};
use objc2_app_kit::NSPasteboard;

static OURS: OnceLock<usize> = OnceLock::new();

extern "C-unwind" fn ours(_: &AnyClass, _: Sel) -> *const NSPasteboard {
    OURS.get()
        .map_or(std::ptr::null(), |p| *p as *const NSPasteboard)
}

/// Before CEF starts. `false`: the person's could not be kept apart.
pub fn keep_the_persons() -> bool {
    // Never released: it is answered as long as the process lives.
    let own = Retained::into_raw(NSPasteboard::pasteboardWithUniqueName());
    let method = NSPasteboard::class().class_method(sel!(generalPasteboard));
    let (Some(method), Ok(())) = (method, OURS.set(own as usize)) else {
        return false;
    };
    type Takes = extern "C-unwind" fn(&AnyClass, Sel) -> *const NSPasteboard;
    // SAFETY: the signature of the class method: the class and the selector in, an object that is not owned out.
    unsafe { method.set_implementation(std::mem::transmute::<Takes, Imp>(ours)) };
    true
}

/// Takes the private one out of the system's pasteboard server.
pub fn forget() {
    let own = NSPasteboard::generalPasteboard();
    // SAFETY: a method of the class with no argument and no answer.
    let () = unsafe { msg_send![&*own, releaseGlobally] };
}
