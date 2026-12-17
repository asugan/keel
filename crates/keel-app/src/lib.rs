//! Window, event loop and game loop for the Keel engine.
//!
//! Implement [`Game`] and call [`run`]. Simulation runs at a fixed rate
//! ([`keel_core::FixedClock`]); drawing happens once per displayed frame.
//!
//! Every game gets the same command-line options for agents and CI
//! (see [`Config::parse_args`]): run a fixed number of frames, save a
//! screenshot of the last one and print a JSON report.
//!
//! Native only for now; the web runner comes later.

#![cfg(not(target_arch = "wasm32"))]

mod config;
mod report;
mod runner;

pub use config::Config;
pub use keel_render::{Camera2d, Color, Filter, Gpu, Image, Sprite, SpriteBatch, TextureId, wgpu};
pub use report::{FrameStats, RunReport};
pub use runner::{AppError, run};

/// What a game gets when it is created and before each frame.
pub struct Context<'a> {
    pub gpu: &'a Gpu,
    /// Format of the window surface; pipelines must target it.
    pub surface_format: wgpu::TextureFormat,
    /// Window size in physical pixels.
    pub size: (u32, u32),
}

/// A game driven by [`run`].
pub trait Game: Sized + 'static {
    /// Called once the window and GPU exist. Create pipelines and load
    /// resources here.
    fn new(ctx: &Context<'_>) -> Self;

    /// Advances the simulation by one fixed step of `step` seconds. Called
    /// zero or more times per frame. Must be deterministic: use `step`, not
    /// wall-clock time.
    fn update(&mut self, step: f64) {
        let _ = step;
    }

    /// Colour the frame is cleared to before [`Game::render`].
    fn clear_color(&self) -> Color {
        Color::BLACK
    }

    /// Called once per frame before [`Game::render`], outside the render
    /// pass: queue sprites and upload them here (e.g.
    /// [`SpriteBatch::prepare`]). `ctx.size` is the current window size.
    fn prepare(&mut self, ctx: &Context<'_>) {
        let _ = ctx;
    }

    /// Records draw commands for one frame.
    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>);
}
