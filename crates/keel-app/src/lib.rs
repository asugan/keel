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
//! use keel_app::{Color, Config, Context, Draw, Frame, Game};
//!
//! struct Hello;
//!
//! impl Game for Hello {
//!     type Sim = ();
//!
//!     fn new(_: &mut Context<'_>, _: &()) -> Self {
//!         Hello
//!     }
//!
//!     fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, ()>) {
//!         d.fit([160.0, 90.0]);
//!         d.text([8.0, 8.0], format_args!("TICK {}", frame.tick), 8.0, Color::WHITE);
//!     }
//! }
//!
//! fn main() {
//!     keel_app::launch::<Hello>(Config::new("Hello"));
//! }
//! ```
//!
//! The API games use is described, with tested examples, in Keel's
//! `docs/api.md`.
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
pub use keel_render::{
    Camera2d, Color, Draw, Filter, Gpu, Image, Painter, RenderError, Sprite, SpriteBatch,
    TextureId, frame_at, wgpu,
};
pub use report::{CompareReport, FrameStats, RunReport, SCHEMA, ScenarioReport, TickReport};
pub use runner::AppError;
#[cfg(not(target_arch = "wasm32"))]
pub use runner::run;
#[cfg(target_arch = "wasm32")]
pub use runner::spawn;
pub use winit::keyboard::KeyCode;

/// `docs/api.md`, whose Rust blocks run as doctests so the API reference
/// stays true.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/api.md")]
pub struct ApiReference;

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

/// What a game gets when it is created (and, in [`Game::prepare`], before
/// each frame): textures to load, and the GPU for custom rendering.
pub struct Context<'a> {
    gpu: &'a Gpu,
    surface_format: wgpu::TextureFormat,
    size: (u32, u32),
    painter: &'a mut Painter,
}

impl Context<'_> {
    /// Uploads an image for [`Sprite`]s drawn with [`Draw::sprite`].
    /// Fails if it is larger than the GPU allows (2048×2048 is safe
    /// everywhere).
    pub fn add_texture(&mut self, image: &Image, filter: Filter) -> Result<TextureId, RenderError> {
        self.painter.add_texture(self.gpu, image, filter)
    }

    /// Decodes a PNG and uploads it, e.g.
    /// `ctx.add_png(include_bytes!("../assets/hero.png"), Filter::Nearest)`.
    pub fn add_png(&mut self, png: &[u8], filter: Filter) -> Result<TextureId, RenderError> {
        self.add_texture(&Image::decode_png(png)?, filter)
    }

    /// Window size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Advanced: the GPU, for pipelines of your own (see [`Game::render`]).
    pub fn gpu(&self) -> &Gpu {
        self.gpu
    }

    /// Advanced: the format of the window surface; pipelines of your own
    /// must target it.
    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.surface_format
    }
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

impl<S> Frame<'_, S> {
    /// The point between `previous` (before the last tick) and `current`
    /// that matches this frame's real time, for smooth motion at any frame
    /// rate: `frame.lerp(world.previous, world.player)`.
    pub fn lerp(&self, previous: [f32; 2], current: [f32; 2]) -> [f32; 2] {
        let t = self.alpha as f32;
        [0, 1].map(|i| previous[i] + (current[i] - previous[i]) * t)
    }
}

/// The presentation of a [`Simulation`], driven by [`run`].
///
/// The runner owns the simulation and steps it at `Config::update_hz`; the
/// game reads it and draws it in [`Game::draw`], once per displayed frame.
/// Use `type Sim = ()` for a game that only draws.
pub trait Game: Sized + 'static {
    type Sim: Simulation;

    /// Keys that press the simulation's actions, e.g.
    /// `&[(KeyCode::ArrowLeft, "left"), (KeyCode::KeyA, "left")]`. Keys are
    /// physical positions, so WASD stays in place on other layouts. Unknown
    /// action names fail the run at start.
    const BINDINGS: &'static [(KeyCode, &'static str)] = &[];

    /// Called once the window exists. Load textures here
    /// ([`Context::add_png`]).
    fn new(ctx: &mut Context<'_>, sim: &Self::Sim) -> Self;

    /// Draws one frame from the simulation: [`Draw::clear`], a camera
    /// ([`Draw::fit`]), then rectangles, sprites and text, back to front.
    /// Runs once per displayed frame and must only draw: change no state
    /// that later frames depend on, and derive animation from
    /// `frame.tick` ([`frame_at`]), not from a counter in the view.
    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, Self::Sim>);

    /// Advanced, for pipelines of your own: called after [`Game::draw`],
    /// outside the render pass, to upload what [`Game::render`] draws.
    fn prepare(&mut self, ctx: &mut Context<'_>, frame: &Frame<'_, Self::Sim>) {
        let _ = (ctx, frame);
    }

    /// Advanced, for pipelines of your own: records draw commands on top of
    /// what [`Game::draw`] drew. May run twice for a frame that is captured
    /// as a screenshot (see `WindowSurface::render`), so draw only.
    fn render(&mut self, pass: &mut wgpu::RenderPass<'_>) {
        let _ = pass;
    }
}
