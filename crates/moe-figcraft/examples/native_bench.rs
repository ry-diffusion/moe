#![allow(clippy::doc_markdown)] // "FigCraft" is a product name, not code
#![allow(unsafe_code)] // one proc_pid_rusage call for phys_footprint
//! Spike benchmark (card #162), not part of any gate:
//!   `FIGCRAFT_BENCH_DOC=/tmp/copy.figcraft cargo run -p moe-figcraft --features native --example native_bench`
//! Loads the file in-process, times the 5 largest frames at scale 1, 2 and 4, and, when a FigCraft
//! app with --control has the same file open in its front tab, compares each render with the app's
//! `ui.render` (read-only). PNGs of both go to a temp dir: never commit them.
use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::Engine as _;
use moe_figcraft::native::{self, Rgba};
use moe_figcraft::{Client, control_dir, discover};
use serde_json::json;

/// macOS `phys_footprint` (what Activity Monitor calls Memory), else RSS from `ps`. Returns MB.
fn ram() -> (f64, &'static str) {
    #[cfg(target_os = "macos")]
    {
        let mut ri: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::proc_pid_rusage(std::process::id() as i32, libc::RUSAGE_INFO_V2, (&raw mut ri).cast()) };
        if r == 0 {
            return (ri.ri_phys_footprint as f64 / 1048576., "phys_footprint");
        }
    }
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok();
    let kb: f64 = out.and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| s.trim().parse().ok()).unwrap_or(0.);
    (kb / 1024., "rss")
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) {
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).expect("png file")), w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().and_then(|mut w| w.write_image_data(rgba)).expect("png write");
}

fn decode(bytes: &[u8]) -> Option<Rgba> {
    let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
    d.set_transformations(png::Transformations::EXPAND);
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut buf).ok()?;
    buf.truncate(i.buffer_size());
    let data = match i.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    Some(Rgba { width: i.width, height: i.height, data })
}

/// (mean abs diff over RGBA channels 0..255, % of pixels with any channel differing by > 8)
fn diff(a: &Rgba, b: &Rgba) -> Option<(f64, f64)> {
    if (a.width, a.height) != (b.width, b.height) {
        return None;
    }
    let (mut sum, mut over) = (0u64, 0u64);
    for (p, q) in a.data.chunks(4).zip(b.data.chunks(4)) {
        let d: Vec<u32> = p.iter().zip(q).map(|(x, y)| u32::from(x.abs_diff(*y))).collect();
        sum += d.iter().map(|x| u64::from(*x)).sum::<u64>();
        over += u64::from(d.iter().any(|x| *x > 8));
    }
    let px = f64::from(a.width) * f64::from(a.height);
    Some((sum as f64 / (px * 4.), over as f64 * 100. / px))
}

fn main() {
    let path = PathBuf::from(std::env::var("FIGCRAFT_BENCH_DOC").expect("set FIGCRAFT_BENCH_DOC to a .figcraft copy"));
    let out = std::env::temp_dir().join("moe-figcraft-native-bench");
    std::fs::create_dir_all(&out).expect("temp dir");
    let (r0, kind) = ram();
    println!("ram metric: {kind}; before load {r0:.0} MB; PNGs in {}", out.display());

    let t = Instant::now();
    let doc = native::open(&path).expect("open");
    let load = t.elapsed();
    let (r1, _) = ram();
    println!("load {:.0} ms; after load {r1:.0} MB (+{:.0})", load.as_secs_f64() * 1e3, r1 - r0);

    let mut frames = doc.frames();
    println!("{} top-level frames", frames.len());
    frames.sort_by(|a, b| (b.1 * b.2).total_cmp(&(a.1 * a.2)));
    frames.truncate(5);

    // Only document.inspect and ui.render are issued. Inspect the front document of each app,
    // matching the copied input by its basename without logging the document name or path.
    let apps = control_dir().map_or_else(Vec::new, |d| discover(&d));
    let app_count = apps.len();
    let app_doc = apps.into_iter().find_map(|found| {
        let c = Client::new(found);
        let inspect = c.call("document.inspect", &json!({"depth": 0}), std::time::Duration::from_secs(10)).ok()?;
        let same_path = inspect["path"].as_str().and_then(|p| Path::new(p).file_name()) == path.file_name();
        let stem = path.file_stem().and_then(|s| s.to_str());
        let same_name = stem.is_some_and(|s| inspect["name"].as_str() == Some(s));
        (same_path || same_name).then(|| (c, inspect["id"].clone()))
    });
    let fidelity = if app_doc.is_some() {
        "same file open in FigCraft"
    } else if app_count == 0 {
        "skipped (no --control app discovered)"
    } else {
        "skipped (no matching front document)"
    };
    println!("app fidelity: {fidelity}");

    println!("| frame (w×h) | scale | px | native ms | app ms | mean abs diff | % px > 8 |\n|---|---|---|---|---|---|---|");
    for (id, w, h) in &frames {
        for scale in [1.0, 2.0, 4.0] {
            let t = Instant::now();
            let img = native::render_frame(&doc, *id, scale);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            let Ok(img) = img else {
                println!("| #{id} ({w:.0}×{h:.0}) | {scale} | - | failed | | | |");
                continue;
            };
            write_png(&out.join(format!("native-{id}-x{scale}.png")), img.width, img.height, &img.data);
            let mut cmp = (String::from("-"), String::from("-"), String::from("-"));
            let t = Instant::now();
            let bytes = match &app_doc {
                _ if std::env::var_os("FIGCRAFT_BENCH_NOREF").is_some() => None, // clean native timings, no reference render
                Some((c, d)) => c
                    .call("ui.render", &json!({"document": d, "ids": [id], "scale": scale}), std::time::Duration::from_secs(60))
                    .ok()
                    .and_then(|v| v["data"].as_str().and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())),
                _ => None,
            };
            {
                let ams = t.elapsed().as_secs_f64() * 1e3;
                if let Some(bytes) = bytes {
                    let _ = std::fs::write(out.join(format!("ref-{id}-x{scale}.png")), &bytes);
                    let dd = decode(&bytes).and_then(|a| diff(&img, &a));
                    cmp = (format!("{ams:.0}"), dd.map_or("size differs".into(), |x| format!("{:.2}", x.0)), dd.map_or("-".into(), |x| format!("{:.2}", x.1)));
                }
            }
            println!("| #{id} ({w:.0}×{h:.0}) | {scale} | {}×{} | {ms:.0} | {} | {} | {} |", img.width, img.height, cmp.0, cmp.1, cmp.2);
        }
    }
    let (r2, _) = ram();
    println!("after rendering {r2:.0} MB (+{:.0} over after-load)", r2 - r1);

    println!("\nhit-test (frame center, deepest layer):");
    for (id, w, h) in &frames {
        if let Some(b) = u64::try_from(*id).ok().and_then(|u| doc.0.world_bounds(figcraft_doc::NodeId(u))) {
            let (cx, cy) = (b.x0 + b.width() * 0.5, b.y0 + b.height() * 0.5);
            let t = Instant::now();
            let hit = native::hit_test(&doc, *id, cx, cy);
            let us = t.elapsed().as_secs_f64() * 1e6;
            println!("  #{id} ({w:.0}×{h:.0}) -> {hit:?} in {us:.0} µs");
        }
    }
}
