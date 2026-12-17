//! Renders the debug triangle without a window and saves it as a PNG.
//!
//! ```sh
//! cargo run -p keel-render --example offscreen -- [OUT.png] [SIZE]
//! ```
//!
//! Prints one JSON line with the adapter, timings and output path.

use std::time::Instant;

use keel_render::debug::TrianglePipeline;
use keel_render::{Color, Gpu, OffscreenTarget};

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let out = args
        .next()
        .unwrap_or_else(|| "target/keel/triangle.png".into());
    let size: u32 = args.next().map(|s| s.parse()).transpose()?.unwrap_or(256);

    let start = Instant::now();
    let gpu = Gpu::new_blocking()?;
    let init_ms = start.elapsed().as_secs_f64() * 1000.0;

    let start = Instant::now();
    let target = OffscreenTarget::new(&gpu, size, size);
    let triangle = TrianglePipeline::new(&gpu, target.format());
    let image = target.render(&gpu, Color::from_srgb8(24, 24, 32, 255), |pass| {
        triangle.draw(pass)
    })?;
    let render_ms = start.elapsed().as_secs_f64() * 1000.0;

    image.save_png(&out)?;

    let adapter = gpu.adapter_summary();
    println!(
        "{{\"adapter\":{:?},\"backend\":{:?},\"device_type\":{:?},\"width\":{size},\"height\":{size},\"init_ms\":{init_ms:.1},\"render_ms\":{render_ms:.1},\"path\":{out:?}}}",
        adapter.name, adapter.backend, adapter.device_type
    );
    Ok(())
}
