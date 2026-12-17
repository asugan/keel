//! Window, event loop and game loop for the Keel engine.
//!
//! Implement [`Game`] and call [`run`]. Simulation runs at a fixed rate
//! ([`keel_core::FixedClock`]); drawing happens once per displayed frame.
//!
//! Every game gets the same options for agents and CI (see [`Config`]): run
//! a fixed number of frames, save a screenshot of the last one and print a
//! JSON report. Natively they come from the command line, in a browser from
//! the page URL. [`launch`] handles both:
//!
//! ```no_run
//! # use keel_app::{Config, Context, Game, wgpu};
//! # struct MyGame;
//! # impl Game for MyGame {
//! #     fn new(_: &Context<'_>) -> Self { MyGame }
//! #     fn render(&mut self, _: &mut wgpu::RenderPass<'_>) {}
//! # }
//! fn main() {
//!     keel_app::launch::<MyGame>(Config::new("My game"));
//! }
//! ```
//!
//! For the web, build with `keel web build` (see the `keel-cli` crate).

mod config;
mod report;
mod runner;
#[cfg(target_arch = "wasm32")]
mod web;

pub use config::Config;
pub use keel_render::{Camera2d, Color, Filter, Gpu, Image, Sprite, SpriteBatch, TextureId, wgpu};
pub use report::{FrameStats, RunReport};
pub use runner::AppError;
#[cfg(not(target_arch = "wasm32"))]
pub use runner::run;
#[cfg(target_arch = "wasm32")]
pub use runner::spawn;

/// Runs `G` with the standard options applied: from the command line
/// natively (exiting with code 1 on failure, 2 on bad options), from the page
/// URL in a browser (failures go to the console and `window.keelReport`).
pub fn launch<G: Game>(config: Config) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Err(err) = run::<G>(config.parse_args()) {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        web::install_panic_hook();
        match config.parse_query(&web::query()) {
            Ok(Some(config)) => spawn::<G>(config),
            Ok(None) => web::report_error(Config::USAGE),
            Err(msg) => web::report_error(&format!("bad URL option: {msg}")),
        }
    }
}

/// A game setting such as `KEEL_SPRITES`: the environment variable natively,
/// the URL query parameter of the same name in a browser.
pub fn setting(name: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var(name).ok()
    }
    #[cfg(target_arch = "wasm32")]
    {
        web::query_param(name)
    }
}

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

    /// Records draw commands for one frame. May run twice for a frame that
    /// is captured as a screenshot (see `WindowSurface::render`), so draw
    /// only; change state in `update` or `prepare`.
    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>);
}
