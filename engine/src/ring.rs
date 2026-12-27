//! CEF takes its surface back as soon as the callback returns, so each frame is copied on the graphics card into one of our own
//! and that one is handed over.
#![allow(unsafe_code)]

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::{CFDictionary, CFRetained};
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use objc2_io_surface::IOSurfaceRef;
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLOrigin, MTLPixelFormat, MTLSize, MTLTexture,
    MTLTextureDescriptor,
};

/// Moe shows one and holds the one before it while the next is written.
const SLOTS: usize = 3;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {}

pub struct Gpu {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
}

struct Slot {
    surface: CFRetained<IOSurfaceRef>,
    texture: Retained<ProtocolObject<dyn MTLTexture>>,
}

#[derive(Default)]
pub struct Ring {
    slots: Vec<Slot>,
    size: (usize, usize),
    next: usize,
    /// Where the page's popup is, in pixels, its picture, and the slot of the last frame it goes over.
    popup_at: Option<(usize, usize)>,
    popup: Option<(Slot, (usize, usize))>,
    last: Option<usize>,
}

impl Ring {
    pub fn popup_at(&mut self, at: Option<(usize, usize)>) {
        self.popup_at = at;
        if at.is_none() {
            self.popup = None;
        }
    }
}

impl Gpu {
    pub fn new() -> Option<Self> {
        let device = MTLCreateSystemDefaultDevice()?;
        let queue = device.newCommandQueue()?;
        Some(Self { device, queue })
    }

    fn texture(
        &self,
        surface: &IOSurfaceRef,
        width: usize,
        height: usize,
    ) -> Option<Retained<ProtocolObject<dyn MTLTexture>>> {
        // SAFETY: a plain 2D texture of the size given.
        let look = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                width,
                height,
                false,
            )
        };
        self.device
            .newTextureWithDescriptor_iosurface_plane(&look, surface, 0)
    }

    fn slot(&self, width: usize, height: usize) -> Option<Slot> {
        let keys = [
            "IOSurfaceWidth",
            "IOSurfaceHeight",
            "IOSurfaceBytesPerElement",
            "IOSurfacePixelFormat",
        ];
        let keys = keys.map(NSString::from_str);
        let values =
            [width, height, 4, u32::from_be_bytes(*b"BGRA") as usize].map(NSNumber::new_usize);
        let keys: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
        let values: Vec<&NSNumber> = values.iter().map(|v| &**v).collect();
        let properties = NSDictionary::from_slices(&keys, &values);
        // SAFETY: NSDictionary and CFDictionary are the same object to the system.
        let properties: &CFDictionary = unsafe { &*std::ptr::from_ref(&*properties).cast() };
        // SAFETY: the dictionary has the keys a surface needs, with numbers.
        let surface = unsafe { IOSurfaceRef::new(properties) }?;
        let texture = self.texture(&surface, width, height)?;
        Some(Slot { surface, texture })
    }

    /// Copies `from` (CEF's surface) into the next surface of the ring, with the popup over it, and gives that one once the
    /// copy is done.
    pub fn copy(
        &self,
        ring: &mut Ring,
        from: *const c_void,
        width: usize,
        height: usize,
    ) -> Option<(*const c_void, usize, usize)> {
        if ring.size != (width, height) {
            ring.slots = (0..SLOTS)
                .map(|_| self.slot(width, height))
                .collect::<Option<_>>()?;
            (ring.size, ring.last) = ((width, height), None);
        }
        // SAFETY: CEF's surface is alive for the whole callback, which is where this runs.
        let from: &IOSurfaceRef = unsafe { from.cast::<IOSurfaceRef>().as_ref() }?;
        let from = self.texture(from, width, height)?;
        self.frame(ring, &from)
    }

    /// Keeps the popup's picture and gives the last frame again with it over.
    pub fn popup(
        &self,
        ring: &mut Ring,
        from: *const c_void,
        width: usize,
        height: usize,
    ) -> Option<(*const c_void, usize, usize)> {
        // SAFETY: CEF's surface is alive for the whole callback, which is where this runs.
        let from: &IOSurfaceRef = unsafe { from.cast::<IOSurfaceRef>().as_ref() }?;
        let from = self.texture(from, width, height)?;
        let slot = match ring.popup.take() {
            Some((slot, size)) if size == (width, height) => slot,
            _ => self.slot(width, height)?,
        };
        let commands = self.queue.commandBuffer()?;
        let blit = commands.blitCommandEncoder()?;
        copy_part(&blit, &from, &slot.texture, (width, height), (0, 0));
        blit.endEncoding();
        commands.commit();
        commands.waitUntilCompleted();
        ring.popup = Some((slot, (width, height)));
        let last = ring.slots.get(ring.last?)?.texture.clone();
        self.frame(ring, &last)
    }

    fn frame(
        &self,
        ring: &mut Ring,
        from: &ProtocolObject<dyn MTLTexture>,
    ) -> Option<(*const c_void, usize, usize)> {
        let (width, height) = ring.size;
        // One that something still reads is passed over, and never the one that is copied from.
        let at = (0..SLOTS)
            .map(|n| (ring.next + n) % SLOTS)
            .find(|at| Some(*at) != ring.last && !ring.slots[*at].surface.is_in_use())
            .unwrap_or_else(|| (ring.last.map_or(ring.next, |last| last + 1)) % SLOTS);
        ring.next = at + 1;
        let slot = &ring.slots[at];
        let commands = self.queue.commandBuffer()?;
        let blit = commands.blitCommandEncoder()?;
        copy_part(&blit, from, &slot.texture, (width, height), (0, 0));
        if let (Some((popup, size)), Some((x, y))) = (&ring.popup, ring.popup_at)
            && x < width
            && y < height
        {
            let size = (size.0.min(width - x), size.1.min(height - y));
            copy_part(&blit, &popup.texture, &slot.texture, size, (x, y));
        }
        blit.endEncoding();
        commands.commit();
        commands.waitUntilCompleted();
        ring.last = Some(at);
        let surface = std::ptr::from_ref::<IOSurfaceRef>(&slot.surface).cast();
        Some((surface, width, height))
    }
}

/// The top left `size` of `from`, to `at` of `to`. Both hold it.
fn copy_part(
    blit: &ProtocolObject<dyn MTLBlitCommandEncoder>,
    from: &ProtocolObject<dyn MTLTexture>,
    to: &ProtocolObject<dyn MTLTexture>,
    size: (usize, usize),
    at: (usize, usize),
) {
    let size = MTLSize {
        width: size.0,
        height: size.1,
        depth: 1,
    };
    let origin = |(x, y)| MTLOrigin { x, y, z: 0 };
    // SAFETY: the caller keeps the part inside both textures, which have one format.
    unsafe {
        blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
            from, 0, 0, origin((0, 0)), size, to, 0, 0, origin(at),
        );
    }
}

unsafe extern "C" {
    static mach_task_self_: u32;
    static bootstrap_port: u32;
    fn bootstrap_look_up(bp: u32, name: *const std::ffi::c_char, port: *mut u32) -> i32;
    fn mach_msg(
        msg: *mut Frame,
        option: i32,
        send: u32,
        receive: u32,
        name: u32,
        timeout: u32,
        notify: u32,
    ) -> i32;
    fn mach_msg_destroy(msg: *mut Frame);
    fn mach_port_deallocate(task: u32, name: u32) -> i32;
}
#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceCreateMachPort(surface: *const c_void) -> u32;
}

/// The message Moe reads (`moe_engine::host`).
#[repr(C)]
struct Frame {
    bits: u32,
    size: u32,
    remote: u32,
    local: u32,
    voucher: u32,
    id: i32,
    descriptors: u32,
    port: u32,
    pad1: u32,
    pad2: u16,
    disposition: u8,
    kind: u8,
    page: u64,
    number: u64,
    width: u32,
    height: u32,
}

const _: () = assert!(size_of::<Frame>() == moe_engine::wire::FRAME_BYTES as usize);

pub fn look_up(name: &str) -> u32 {
    let Ok(name) = std::ffi::CString::new(name) else {
        return 0;
    };
    let mut port = 0;
    // SAFETY: a name that ends in zero and a place for the port.
    if unsafe { bootstrap_look_up(bootstrap_port, name.as_ptr(), &raw mut port) } == 0 {
        port
    } else {
        0
    }
}

pub fn send(to: u32, surface: *const c_void, page: u64, number: u64, width: u32, height: u32) {
    if to == 0 {
        return;
    }
    // SAFETY: a surface of the ring, alive.
    let port = unsafe { IOSurfaceCreateMachPort(surface) };
    if port == 0 {
        return;
    }
    const COPY_SEND: u32 = 19;
    let mut msg = Frame {
        bits: 0x8000_0000 | COPY_SEND,
        size: moe_engine::wire::FRAME_BYTES,
        remote: to,
        local: 0,
        voucher: 0,
        id: moe_engine::wire::FRAME_ID,
        descriptors: 1,
        port,
        pad1: 0,
        pad2: 0,
        disposition: COPY_SEND as u8,
        kind: 0,
        page,
        number,
        width,
        height,
    };
    // SAFETY: a whole message of the size it says; with a timeout of zero a stuck Moe never holds the engine.
    unsafe {
        if mach_msg(&raw mut msg, 0x11, msg.size, 0, 0, 0, 0) != 0 {
            mach_msg_destroy(&raw mut msg);
        }
        mach_port_deallocate(mach_task_self_, port);
    }
}
