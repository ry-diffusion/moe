//! avatar-lab (card #626): renders an Inochi2D puppet with inox2d (OpenGL) in a HIDDEN window and
//! streams RGBA frames to stdout; the Moe panel (behind the debug flag) turns them into an image.
//!
//! stdin, one command per line: `state <idle|thinking|speaking|happy|sad>`, `pause`, `resume`,
//! `quit`. stdout: frames `MOEF` + u32 len (LE) + a PNG of len bytes (so the panel needs no decoder
//! of its own). Paused = the event loop is in `ControlFlow::Wait`: no timers, no GPU work.
mod pose;

use std::ffi::CString;
use std::io::{BufRead, Write};
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use glam::Vec2;
use image::ImageEncoder as _;
use glow::HasContext;
use glutin::config::ConfigTemplateBuilder;
use glutin::context::{ContextApi, ContextAttributesBuilder};
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin::surface::SwapInterval;
use glutin_winit::{DisplayBuilder, GlWindow};
use inox2d::formats::inp::parse_inp;
use inox2d::render::InoxRendererExt;
use inox2d_opengl::OpenglRenderer;
use pose::{Pose, State};
use raw_window_handle::HasRawWindowHandle;
use winit::event::{Event, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoopBuilder};
use winit::window::WindowBuilder;

enum Cmd {
    State(State),
    Pause,
    Resume,
    Quit,
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: avatar-lab <model.inp> [size] [--png-dir DIR]");
    let size: u32 = args.next().and_then(|s| s.parse().ok()).unwrap_or(256);
    let png_dir = args.next().filter(|a| a == "--png-dir").and_then(|_| args.next());

    let mut model = parse_inp(std::fs::read(&path).expect("read model").as_slice()).expect("parse model");
    model.puppet.init_transforms();
    model.puppet.init_rendering();
    model.puppet.init_params();
    model.puppet.init_physics();

    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build().expect("event loop");
    let proxy = event_loop.create_proxy();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            let mut it = l.split_whitespace();
            let c = match (it.next(), it.next()) {
                (Some("state"), Some(s)) => State::parse(s).map(Cmd::State),
                (Some("pause"), _) => Some(Cmd::Pause),
                (Some("resume"), _) => Some(Cmd::Resume),
                (Some("quit"), _) => Some(Cmd::Quit),
                _ => None,
            };
            if let Some(c) = c {
                if proxy.send_event(c).is_err() {
                    return;
                }
            }
        }
        let _ = proxy.send_event(Cmd::Quit); // stdin closed: the panel went away
    });

    let wb = WindowBuilder::new()
        .with_visible(false) // the proof runs with the window hidden; frames leave through stdout
        .with_inner_size(winit::dpi::PhysicalSize::new(size, size));
    let template = ConfigTemplateBuilder::new().with_alpha_size(8).with_transparency(cfg!(target_os = "macos"));
    let (window, gl_config) = DisplayBuilder::new()
        .with_window_builder(Some(wb.clone()))
        .build(&event_loop, template, |c| c.reduce(|a, b| if b.num_samples() < a.num_samples() { b } else { a }).unwrap())
        .expect("gl config");
    let window = window.expect("window");
    let rwh = window.raw_window_handle();
    let display = gl_config.display();
    let ctx = unsafe {
        display
            .create_context(&gl_config, &ContextAttributesBuilder::new().build(Some(rwh)))
            .or_else(|_| display.create_context(&gl_config, &ContextAttributesBuilder::new().with_context_api(ContextApi::Gles(None)).build(Some(rwh))))
            .expect("gl context")
    };
    let surface = unsafe { display.create_window_surface(&gl_config, &window.build_surface_attributes(Default::default())).expect("surface") };
    let ctx = ctx.make_current(&surface).expect("make current");
    let load = |s: &str| display.get_proc_address(&CString::new(s).unwrap()) as *const _;
    let gl = unsafe { glow::Context::from_loader_function(load) };
    // a second handle on the same current context, for read-back (the renderer owns the first)
    let rd = unsafe { glow::Context::from_loader_function(load) };
    let _ = surface.set_swap_interval(&ctx, SwapInterval::DontWait);

    let mut renderer = OpenglRenderer::new(gl, &model).expect("renderer");
    renderer.resize(size, size);
    renderer.camera.scale = Vec2::splat(size as f32 / 5200.0 * 2.2);
    renderer.camera.position = Vec2::new(0.0, 1200.0);

    let mut state = State::Idle;
    let mut paused = false;
    let t0 = Instant::now();
    let mut last = Instant::now();
    let mut state_at = 0.0f32;
    let mut pose = Pose::default();
    let mut png_n = 0;
    let mut png_n_tick = 0u32;
    let frame = Duration::from_millis(33); // 30 fps while animating
    let mut next = Instant::now();
    let mut out = std::io::stdout().lock();

    event_loop
        .run(move |event, elwt| {
            match event {
                Event::UserEvent(Cmd::State(s)) => {
                    state = s;
                    state_at = t0.elapsed().as_secs_f32();
                    eprintln!("state {s:?}");
                }
                Event::UserEvent(Cmd::Pause) => paused = true,
                Event::UserEvent(Cmd::Resume) => {
                    paused = false;
                    last = Instant::now();
                    next = last;
                }
                Event::UserEvent(Cmd::Quit) => elwt.exit(),
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => elwt.exit(),
                Event::AboutToWait => {
                    if paused {
                        elwt.set_control_flow(ControlFlow::Wait);
                        return;
                    }
                    let now = Instant::now();
                    if now < next {
                        elwt.set_control_flow(ControlFlow::WaitUntil(next));
                        return;
                    }
                    next = now + frame;
                    let dt = (now - last).as_secs_f32().min(0.1);
                    last = now;
                    let t = t0.elapsed().as_secs_f32();
                    if png_dir.is_some() {
                        // demo mode without a controller: cycle the five states every 3 s
                        let want = [State::Idle, State::Thinking, State::Speaking, State::Happy, State::Sad][((t / 3.0) as usize) % 5];
                        if want != state {
                            state = want;
                            state_at = t;
                        }
                        if t > 15.0 {
                            elwt.exit();
                        }
                    }
                    pose.update(state, t, t - state_at);

                    let p = &mut model.puppet;
                    p.begin_frame();
                    for (name, v) in pose.params() {
                        let _ = p.param_ctx.as_mut().unwrap().set(name, v);
                    }
                    p.end_frame(dt);
                    renderer.clear();
                    renderer.on_begin_draw(p);
                    renderer.draw(p);
                    renderer.on_end_draw(p);

                    let mut px = vec![0u8; (size * size * 4) as usize];
                    unsafe {
                        rd.read_pixels(0, 0, size as i32, size as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(&mut px));
                    }
                    // GL rows are bottom-up
                    let row = (size * 4) as usize;
                    let rgba: Vec<u8> = px.chunks_exact(row).rev().flatten().copied().collect();
                    let _ = surface.swap_buffers(&ctx);
                    let _ = NonZeroU32::new(1);

                    png_n_tick += 1;
                    if let Some(dir) = &png_dir {
                        if png_n < 60 && png_n_tick % 15 == 1 {
                            image::save_buffer(format!("{dir}/{png_n:02}-{state:?}.png"), &rgba, size, size, image::ColorType::Rgba8).unwrap();
                            png_n += 1;
                        }
                    } else {
                        let mut png = Vec::new();
                        let _ = image::codecs::png::PngEncoder::new_with_quality(&mut png, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::NoFilter)
                            .write_image(&rgba, size, size, image::ExtendedColorType::Rgba8);
                        let ok = out
                            .write_all(b"MOEF")
                            .and_then(|_| out.write_all(&(png.len() as u32).to_le_bytes()))
                            .and_then(|_| out.write_all(&png))
                            .and_then(|_| out.flush());
                        if ok.is_err() {
                            elwt.exit(); // the panel closed the pipe
                        }
                    }
                    elwt.set_control_flow(ControlFlow::WaitUntil(next));
                }
                _ => {}
            }
        })
        .expect("run");
}
