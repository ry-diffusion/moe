//! What the engine does its own way on Linux: libcef is linked from beside the program, there is no display and no graphics
//! card to count on, and the sandbox is the kernel's user namespaces and seccomp, which Chromium puts on by itself.

use std::path::Path;

use cef::{
    AcceleratedPaintInfo, CefString, CommandLine, ImplCommandLine as _, Settings, args::Args,
};

/// Nothing is kept of a frame here: pictures of a page are asked of DevTools.
pub type Ring = ();

pub const SHARED_TEXTURE: i32 = 0;

/// Nothing to hold: the library was linked, and Chromium puts the sandbox on.
pub struct Loaded;

pub fn load(_apart: bool) -> Option<Loaded> {
    let _ = cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
    Some(Loaded)
}

pub fn load_helper(_: &Args) -> Option<Loaded> {
    load(true)
}

pub fn frames_to(_: Option<String>) {}

pub fn settings(settings: &mut Settings) {
    let helper = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("moe-engine-helper")));
    if let Some(helper) = helper.as_deref().and_then(Path::to_str) {
        settings.browser_subprocess_path = CefString::from(helper);
    }
}

/// What CEF says a pointer is here.
pub type Pointer = u64;

pub fn switches(line: &mut CommandLine, person: bool) {
    // No X and no Wayland, no graphics card, and no keyring to ask on D-Bus. With no display there is no clipboard of a
    // person: what a page copies stays in the engine's memory.
    //
    // `allow-pre-commit-input`: a click right after a load, before the first paint, would be dropped without it. It lets
    // input reach a document before the person could have seen it, so it is only for pages agents drive.
    line.append_switch(Some(&CefString::from("disable-gpu")));
    // WebGL is then drawn by the processor: FigCraft's page needs it, and so do maps and games. Chromium calls it unsafe for pages of anybody;
    // here they are only this computer's.
    line.append_switch(Some(&CefString::from("enable-unsafe-swiftshader")));
    if !person {
        line.append_switch(Some(&CefString::from("allow-pre-commit-input")));
    }
    for (name, value) in [("ozone-platform", "headless"), ("password-store", "basic")] {
        line.append_switch_with_value(Some(&CefString::from(name)), Some(&CefString::from(value)));
    }
}

pub fn from_the_web(_: &std::path::Path) {}

pub fn popup_at(_: &mut Ring, _: Option<(usize, usize)>) {}

pub fn painted(_: impl FnOnce(&mut dyn FnMut(&mut Ring, u64)), _: &AcceleratedPaintInfo, _: bool) {}
