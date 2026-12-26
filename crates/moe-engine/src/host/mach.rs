//! Receives the engine's frames: each is an `IOSurface`, handed over as a Mach send right. No pixel is read or copied.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};
use std::io;

use crate::wire::{FRAME_BYTES, FRAME_ID, WIDEST};

unsafe extern "C" {
    static mach_task_self_: u32;
    static bootstrap_port: u32;
    fn bootstrap_check_in(bp: u32, name: *const c_char, port: *mut u32) -> i32;
    fn mach_msg(
        msg: *mut u8,
        option: i32,
        send: u32,
        receive: u32,
        name: u32,
        timeout: u32,
        notify: u32,
    ) -> i32;
    fn mach_msg_destroy(msg: *mut u8);
    fn mach_port_mod_refs(task: u32, name: u32, right: u32, delta: i32) -> i32;
}
#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceLookupFromMachPort(port: u32) -> *mut c_void;
    fn IOSurfaceGetWidth(surface: *const c_void) -> usize;
    fn IOSurfaceGetHeight(surface: *const c_void) -> usize;
    fn IOSurfaceGetPixelFormat(surface: *const c_void) -> u32;
    fn IOSurfaceGetBytesPerRow(surface: *const c_void) -> usize;
    fn IOSurfaceGetBaseAddress(surface: *const c_void) -> *const u8;
    fn IOSurfaceLock(surface: *const c_void, options: u32, seed: *mut u32) -> i32;
    fn IOSurfaceUnlock(surface: *const c_void, options: u32, seed: *mut u32) -> i32;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(of: *const c_void);
}

const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
const READ_ONLY: u32 = 1;

/// A frame: a BGRA surface of the checked size. Released on drop.
pub struct Surface {
    raw: *mut c_void,
    pub width: u32,
    pub height: u32,
}

// SAFETY: an IOSurface may be used and released from any thread.
unsafe impl Send for Surface {}

impl Surface {
    /// The `IOSurfaceRef`, alive as long as this is.
    pub fn raw(&self) -> *mut c_void {
        self.raw
    }

    /// Reads the pixels, BGRA with no padding. Only for looking at a frame; drawing never does.
    pub fn pixels(&self) -> Option<Vec<u8>> {
        let row = self.width as usize * 4;
        let mut all = Vec::with_capacity(row * self.height as usize);
        // SAFETY: the surface is alive, locked for reading around the reads, and its size was checked against width and height.
        unsafe {
            if IOSurfaceLock(self.raw, READ_ONLY, std::ptr::null_mut()) != 0 {
                return None;
            }
            let base = IOSurfaceGetBaseAddress(self.raw);
            let stride = IOSurfaceGetBytesPerRow(self.raw);
            if stride >= row && !base.is_null() {
                for y in 0..self.height as usize {
                    all.extend_from_slice(std::slice::from_raw_parts(base.add(y * stride), row));
                }
            }
            IOSurfaceUnlock(self.raw, READ_ONLY, std::ptr::null_mut());
        }
        (!all.is_empty()).then_some(all)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: the reference was given to us by the lookup and is released once.
        unsafe { CFRelease(self.raw) }
    }
}

/// Why an engine did not start.
pub(super) fn why(_program: &std::path::Path) -> String {
    "the engine did not start".into()
}

pub(super) struct Receiver(u32);

impl Receiver {
    pub fn new(name: &CStr) -> io::Result<Self> {
        let mut port = 0;
        // SAFETY: a name that ends in zero and a place for the port.
        if unsafe { bootstrap_check_in(bootstrap_port, name.as_ptr(), &raw mut port) } != 0 {
            return Err(io::Error::other("no Mach port for the frames"));
        }
        Ok(Self(port))
    }

    /// The next frame of the process `from` and the page it is of, waiting a little. Anything else is destroyed.
    pub fn next(&self, from: u32) -> Option<(u64, Surface)> {
        #[repr(C, align(8))]
        struct Buffer([u8; 160]);
        let mut buffer = Buffer([0; 160]);
        // MACH_RCV_MSG | MACH_RCV_TIMEOUT | an audit trailer, which says who sent it.
        let options = 0x2 | 0x100 | (3 << 24);
        // SAFETY: the buffer is as long as said; a larger message is dropped by the kernel.
        let got = unsafe { mach_msg(buffer.0.as_mut_ptr(), options, 0, 160, self.0, 200, 0) };
        if got != 0 {
            return None;
        }
        let word = |at: usize| {
            u32::from_ne_bytes([
                buffer.0[at],
                buffer.0[at + 1],
                buffer.0[at + 2],
                buffer.0[at + 3],
            ])
        };
        // Header: bits, size, ..., id at 20; one port descriptor at 28; then ours. The sender's pid is in the trailer.
        let plain = word(0) & 0x8000_0000 != 0
            && word(4) == FRAME_BYTES
            && word(20) == FRAME_ID as u32
            && word(24) == 1
            && buffer.0[39] == 0;
        if !plain || word(104) != from {
            // SAFETY: a message the kernel just wrote; this frees the rights in it.
            unsafe { mach_msg_destroy(buffer.0.as_mut_ptr()) };
            return None;
        }
        let right = word(28);
        let page = u64::from(word(40)) | u64::from(word(44)) << 32;
        let (width, height) = (word(56), word(60));
        // SAFETY: a port name the kernel gave us; the lookup gives nil for one that is not a surface. Then every right the message
        // brought is given up: the one looked up, and a reply port or a voucher it may carry.
        let raw = unsafe {
            let raw = IOSurfaceLookupFromMachPort(right);
            mach_msg_destroy(buffer.0.as_mut_ptr());
            raw
        };
        if raw.is_null() {
            return None;
        }
        let surface = Surface { raw, width, height };
        // SAFETY: the surface is alive.
        let real = unsafe {
            (
                IOSurfaceGetWidth(raw),
                IOSurfaceGetHeight(raw),
                IOSurfaceGetPixelFormat(raw),
            )
        };
        let fits = |n: u32| (1..=WIDEST).contains(&n);
        let good = fits(width) && fits(height) && real == (width as usize, height as usize, BGRA);
        good.then_some((page, surface))
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        // SAFETY: the receive right is ours and is given up once (1 = MACH_PORT_RIGHT_RECEIVE).
        unsafe { mach_port_mod_refs(mach_task_self_, self.0, 1, -1) };
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    unsafe extern "C" {
        fn bootstrap_look_up(bp: u32, name: *const c_char, port: *mut u32) -> i32;
        fn mach_port_allocate(task: u32, right: u32, name: *mut u32) -> i32;
        fn mach_port_get_refs(task: u32, name: u32, right: u32, refs: *mut u32) -> i32;
    }

    /// A message with everything in order but what it brings: a right that is no surface, and a reply port.
    #[test]
    fn a_message_leaves_no_right_behind() {
        let name = CString::new(format!("dev.moe.test.{}", std::process::id())).unwrap();
        let receiver = Receiver::new(&name).unwrap();
        let (mut to, mut other) = (0, 0);
        // SAFETY: places for the port names, and a name that ends in zero.
        unsafe {
            assert_eq!(
                bootstrap_look_up(bootstrap_port, name.as_ptr(), &raw mut to),
                0
            );
            assert_eq!(mach_port_allocate(mach_task_self_, 1, &raw mut other), 0);
        }
        let mut words = [0u32; 16];
        // Complex; the destination copied (19), a send right made for the reply (20).
        words[0] = 0x8000_0000 | 0x13 | 0x14 << 8;
        words[1] = FRAME_BYTES;
        words[2] = to;
        words[3] = other;
        words[5] = FRAME_ID as u32;
        words[6] = 1;
        // The descriptor: the port, and a send right made of the receive right.
        words[7] = other;
        words[9] = 0x14 << 16;
        // SAFETY: a message of the length said (1 = MACH_SEND_MSG).
        let sent = unsafe { mach_msg(words.as_mut_ptr().cast(), 1, FRAME_BYTES, 0, 0, 0, 0) };
        assert_eq!(sent, 0);
        assert!(receiver.next(std::process::id()).is_none());
        let mut refs = u32::MAX;
        // SAFETY: a place for the count (0 = MACH_PORT_RIGHT_SEND).
        unsafe { mach_port_get_refs(mach_task_self_, other, 0, &raw mut refs) };
        assert_eq!(refs, 0, "send rights stayed");
    }
}
