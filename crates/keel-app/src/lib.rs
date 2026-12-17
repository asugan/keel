//! Window, event loop and game loop for the Keel engine.
//!
//! A game is two parts. Its state and rules implement [`Simulation`]
//! (from `keel-core`): fixed ticks, named input actions, no window or GPU.
//! Its presentation implements [`Game`]: it reads the simulation and draws
//! it once per displayed frame, and maps keys to actions.
//!
//! Every game gets the same options for agents and CI (see [`Config`]): run
//! exact simulation ticks headless (`--ticks`), record a run and play it
//! back (`--record`, `--replay`), check a scenario (`--scenario`), find
//! where two runs first differ (`--compare`), or run a fixed number of frames, save a
//! screenshot of the last one and print a JSON report.
//! Natively they come from the command line, in a browser from the page URL.
//! [`launch`] handles both:
//!
//! ```no_run
//! # use keel_app::{Config, Context, Game, wgpu};
//! # struct MyGame;
//! # impl Game for MyGame {
//! #     type Sim = ();
//! #     fn new(_: &Context<'_>, _: &()) -> Self { MyGame }
//! #     fn render(&mut self, _: &mut wgpu::RenderPass<'_>) {}
//! # }
//! fn main() {
//!     keel_app::launch::<MyGame>(Config::new("My game"));
//! }
//! ```
//!
//! For the web, build with `keel web build` (see the `keel-cli` crate).

mod config;
mod headless;
mod report;
mod runner;
mod verbose;
#[cfg(target_arch = "wasm32")]
mod web;

pub use config::Config;
pub use headless::{run_ticks, sim_config};
pub use keel_core::{
    Change, Checkpoint, Code, Diagnostic, Difference, Divergence, Edge, Input, Inspector, Replay,
    Rng, Scenario, Session, Setup, SimConfig, Simulation, State, Tick, Value,
};
pub use keel_render::{Camera2d, Color, Filter, Gpu, Image, Sprite, SpriteBatch, TextureId, wgpu};
pub use report::{CompareReport, FrameStats, RunReport, SCHEMA, ScenarioReport, TickReport};
pub use runner::AppError;
#[cfg(not(target_arch = "wasm32"))]
pub use runner::run;
#[cfg(target_arch = "wasm32")]
pub use runner::spawn;
pub use winit::keyboard::KeyCode;

/// Runs `G` with the standard options applied: from the command line
/// natively, from the page URL in a browser (failures go to the console and
/// `window.keelReport`). With `--ticks`, `--scenario`, or `--replay` without
/// `--frames`, only the simulation runs (see [`run_ticks`]).
///
/// Natively a failed run prints `error[CODE]: message` on stderr, its JSON
/// report on stdout, and exits with the code's status
/// ([`keel_core::Code::exit_status`]): 1 when a check failed, 2 for a bad
/// option, 3 for a bad game or input file, 4 when the environment failed.
pub fn launch<G: Game>(config: Config) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let config = config.parse_args();
        let error = if config.is_headless() {
            run_ticks::<G::Sim>(&config).error
        } else {
            let json = config.json;
            run::<G>(config).err().map(|err| {
                let diagnostic = err.diagnostic();
                if !json {
                    // Failed runs always leave a JSON line on stdout.
                    println!("{}", report::error_json(&diagnostic));
                }
                diagnostic
            })
        };
        if let Some(err) = error {
            eprintln!("{}", err.line());
            std::process::exit(i32::from(err.code.exit_status()));
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        web::install_panic_hook();
        match config.parse_query(&web::query()) {
            Ok(Some(config)) if config.is_headless() => {
                run_ticks::<G::Sim>(&config);
            }
            Ok(Some(config)) => spawn::<G>(config),
            Ok(None) => web::report_error(&keel_core::Diagnostic::new(
                keel_core::Code::UNKNOWN_OPTION,
                Config::USAGE,
            )),
            Err(err) => web::report_error(&err.context("bad URL option")),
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

/// The simulation as of a displayed frame.
pub struct Frame<'a, S> {
    pub sim: &'a S,
    /// Ticks run so far.
    pub tick: u64,
    /// How far real time is between the last tick and the next one (0..1),
    /// for interpolating what is drawn.
    pub alpha: f64,
}

/// The presentation of a [`Simulation`], driven by [`run`].
///
/// The runner owns the simulation and steps it at `Config::update_hz`; the
/// game only reads it. Use `type Sim = ()` for a game that only draws.
pub trait Game: Sized + 'static {
    type Sim: Simulation;

    /// Keys that press the simulation's actions, e.g.
    /// `&[(KeyCode::ArrowLeft, "left"), (KeyCode::KeyA, "left")]`. Keys are
    /// physical positions, so WASD stays in place on other layouts. Unknown
    /// action names fail the run at start.
    const BINDINGS: &'static [(KeyCode, &'static str)] = &[];

    /// Called once the window and GPU exist. Create pipelines and load
    /// resources here.
    fn new(ctx: &Context<'_>, sim: &Self::Sim) -> Self;

    /// Colour the frame is cleared to before [`Game::render`].
    fn clear_color(&self, frame: &Frame<'_, Self::Sim>) -> Color {
        let _ = frame;
        Color::BLACK
    }

    /// Called once per frame before [`Game::render`], outside the render
    /// pass: queue sprites and upload them here (e.g.
    /// [`SpriteBatch::prepare`]). `ctx.size` is the current window size.
    fn prepare(&mut self, ctx: &Context<'_>, frame: &Frame<'_, Self::Sim>) {
        let _ = (ctx, frame);
    }

    /// Records draw commands for one frame. May run twice for a frame that
    /// is captured as a screenshot (see `WindowSurface::render`), so draw
    /// only; change state in `update` or `prepare`.
    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>);
}
