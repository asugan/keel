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
//! use keel_app::{Color, Config, Context, Diagnostic, Draw, Frame, Game};
//!
//! struct Hello;
//!
//! impl Game for Hello {
//!     type Sim = ();
//!
//!     fn new(_: &mut Context<'_>, _: &()) -> Result<Self, Diagnostic> {
//!         Ok(Hello)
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

mod audio;
#[cfg(not(target_arch = "wasm32"))]
mod balance;
mod config;
mod headless;
// Compile the real mage example into the native offscreen tests.
#[cfg(all(test, not(target_arch = "wasm32")))]
extern crate self as keel_app;
#[cfg(not(target_arch = "wasm32"))]
mod offscreen;
mod pointer;
mod report;
mod runner;
mod sheet;
mod sound;
mod verbose;
#[cfg(target_arch = "wasm32")]
mod web;

pub use config::Config;
pub use headless::{run_headless, run_ticks, sim_config};
pub use keel_core::{
    Change, Checkpoint, Circle, Code, Diagnostic, Difference, Divergence, Edge, Input, Inspector,
    MAX_POINTERS, Pointer, PointerEvent, Rect, Replay, Rng, Scenario, Session, Setup, SheetData,
    SimConfig, Simulation, SoundData, State, Tick, Value, geom,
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
pub use sheet::{Clip, Sheet, SheetFile};
pub use sound::SoundFile;
pub use winit::keyboard::KeyCode;

/// `docs/api.md`, whose Rust blocks run as doctests so the API reference
/// stays true.
#[cfg(doctest)]
#[doc = include_str!("../../../docs/api.md")]
pub struct ApiReference;

/// Runs `G` with the standard options applied: from the command line
/// natively, from the page URL in a browser (failures go to the console and
/// `window.keelReport`). With `--ticks`, `--scenario`, or `--replay` without
/// `--frames`, only the simulation runs (see [`run_ticks`]); with
/// `--screenshot` too, the game then draws its state once offscreen (see
/// [`run_headless`]).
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
            run_headless::<G>(&config).error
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
                run_headless::<G>(&config);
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
/// each frame): images, sprite sheets and sounds to load, and the GPU for
/// custom rendering.
///
/// In [`check_game`] there is no GPU: images are decoded and checked but not
/// uploaded, and [`gpu`](Self::gpu) panics.
pub struct Context<'a> {
    gpu: Option<&'a Gpu>,
    surface_format: wgpu::TextureFormat,
    size: (u32, u32),
    painter: Option<&'a mut Painter>,
    /// Sounds loaded so far; `None` after `Game::new`.
    sounds: Option<Vec<sound::LoadedSound>>,
}

/// The largest image, on each side, that every GPU and browser loads.
const PORTABLE_TEXTURE_SIZE: u32 = keel_core::sheet::MAX_SHEET_SIZE;

impl Context<'_> {
    /// Uploads an image for [`Sprite`]s drawn with [`Draw::sprite`].
    /// Fails (`E504`) if it is larger than the GPU allows; 2048×2048 is safe
    /// everywhere.
    pub fn add_texture(&mut self, image: &Image, filter: Filter) -> Result<TextureId, Diagnostic> {
        let (w, h) = (image.width(), image.height());
        match (self.gpu, self.painter.as_deref_mut()) {
            (Some(gpu), Some(painter)) => painter
                .add_texture(gpu, image, filter)
                .map_err(|err| runner::render_error("", &err)),
            _ if w > PORTABLE_TEXTURE_SIZE || h > PORTABLE_TEXTURE_SIZE => Err(Diagnostic::new(
                Code::BAD_ASSET,
                format!(
                    "a {w}x{h} image is larger than {PORTABLE_TEXTURE_SIZE}x\
                     {PORTABLE_TEXTURE_SIZE}, the largest every GPU and browser loads"
                ),
            )),
            _ => TextureId::unloaded(w, h)
                .ok_or_else(|| Diagnostic::new(Code::BAD_ASSET, "the image has no pixels")),
        }
    }

    /// Decodes a PNG and uploads it, e.g.
    /// `ctx.add_png(include_bytes!("../assets/hero.png"), Filter::Nearest)?`.
    /// A PNG that does not decode is `E311`.
    pub fn add_png(&mut self, png: &[u8], filter: Filter) -> Result<TextureId, Diagnostic> {
        let image = Image::decode_png(png)
            .map_err(|err| Diagnostic::new(Code::BAD_ASSET, err.to_string()))?;
        self.add_texture(&image, filter)
    }

    /// Checks and uploads a sprite sheet embedded with [`sheet!`]:
    /// `let mage = ctx.add_sheet(sheet!("mage"))?;` loads
    /// `assets/sprites/mage.png` with `mage.json`, sampled
    /// [`Filter::Nearest`]. A bad image or metadata is `E311`, naming the
    /// file, line and field. Then look clips up with [`Sheet::clip`].
    pub fn add_sheet(&mut self, file: SheetFile) -> Result<Sheet, Diagnostic> {
        let (image, data) = file.load()?;
        let texture = self
            .add_texture(&image, Filter::Nearest)
            .map_err(|err| err.context(file.png_path()))?;
        Ok(Sheet::from_parts(texture, data))
    }

    /// Checks a sound embedded with [`sound!`] and keeps it for the run:
    /// `ctx.add_sound(sound!("hit"))?` loads `assets/sounds/hit.wav`, played
    /// whenever the simulation calls `tick.play("hit")`. Load one file for
    /// each name in `Simulation::SOUNDS`, in [`Game::new`]; a name the
    /// simulation does not declare, or a declared one left without a file,
    /// fails the run at start (`E213`, also in [`check_game`]). A file that
    /// is not a WAV Keel plays is `E311`; loading a name twice is `E212`.
    pub fn add_sound(&mut self, file: SoundFile) -> Result<(), Diagnostic> {
        let sound = sound::LoadedSound::load(&file)?;
        let Some(sounds) = self.sounds.as_mut() else {
            return Err(Diagnostic::new(
                Code::BAD_SOUND_NAME,
                format!(
                    "{}: load sounds in Game::new, not while drawing",
                    file.path()
                ),
            ));
        };
        if sounds.iter().any(|s| s.data.name() == file.name) {
            return Err(Diagnostic::new(
                Code::BAD_SOUND_NAME,
                format!("{}: sound {:?} is loaded twice", file.path(), file.name),
            ));
        }
        sounds.push(sound);
        Ok(())
    }

    /// Window size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Advanced: the GPU, for pipelines of your own (see [`Game::render`]).
    ///
    /// # Panics
    ///
    /// In [`check_game`], which has no GPU.
    pub fn gpu(&self) -> &Gpu {
        self.gpu
            .expect("check_game has no GPU: Context::gpu is only available in a real run")
    }

    /// Advanced: the format of the window surface; pipelines of your own
    /// must target it.
    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.surface_format
    }
}

/// Creates `G` as a run does at start, without a window or GPU, and returns
/// the first failure: a key binding to an unknown action, an image, sprite
/// sheet or sound that does not load, a clip the game asks for that a sheet
/// does not have, a sound file the simulation does not declare or a
/// declared sound without a file. The simulation starts with seed 0 and default settings. Put it in a
/// test so `cargo test` checks the game's assets:
///
/// ```ignore
/// #[test]
/// fn assets_load() {
///     keel_app::check_game::<View>().unwrap();
/// }
/// ```
///
/// Images are decoded and checked against the 2048×2048 limit every GPU
/// loads, not uploaded; [`Context::gpu`] panics.
pub fn check_game<G: Game>() -> Result<(), Diagnostic> {
    let session = Session::<G::Sim>::new(SimConfig::new(0))
        .map_err(|err| Diagnostic::from(err).context("simulation setup failed"))?;
    for &(key, name) in G::BINDINGS {
        keel_core::ActionRef::resolve(name, &session.actions()).map_err(|err| {
            Diagnostic::from(err).context(format_args!("bad key binding {key:?}"))
        })?;
    }
    let ctx = Context {
        gpu: None,
        surface_format: wgpu::TextureFormat::Rgba8UnormSrgb,
        size: (1280, 720),
        painter: None,
        sounds: Some(Vec::new()),
    };
    new_game::<G>(ctx, session.sim()).map(drop)
}

/// Runs [`Game::new`] with `ctx`, then pairs the sounds it loaded with
/// `Simulation::SOUNDS`, in that order.
pub(crate) fn new_game<G: Game>(
    mut ctx: Context<'_>,
    sim: &G::Sim,
) -> Result<(G, Vec<sound::LoadedSound>), Diagnostic> {
    let game = G::new(&mut ctx, sim)?;
    let loaded = ctx.sounds.take().unwrap_or_default();
    let sounds = sound::match_declared(<G::Sim as Simulation>::SOUNDS, loaded)?;
    Ok((game, sounds))
}

/// The simulation as of a displayed frame.
pub struct Frame<'a, S> {
    pub sim: &'a S,
    /// Ticks run so far.
    pub tick: u64,
    /// How far real time is between the last tick and the next one (0..1),
    /// for interpolating what is drawn.
    pub alpha: f64,
    tick_hz: u32,
}

impl<S> Frame<'_, S> {
    /// Simulation time in whole milliseconds: `tick * 1000 / ticks per
    /// second`. For animations that loop for ever, e.g.
    /// `clip.sprite(frame.ms(), at)`. The same tick always gives the same
    /// value, however often it is drawn.
    pub fn ms(&self) -> u64 {
        ticks_to_ms(self.tick, self.tick_hz)
    }

    /// Simulation milliseconds since tick `start` (0 before it), for an
    /// animation that starts at an event: store `tick.index` in the
    /// simulation when it happens and draw
    /// `clip.sprite(frame.ms_since(world.run_started), at)`.
    pub fn ms_since(&self, start: u64) -> u64 {
        ticks_to_ms(self.tick.saturating_sub(start), self.tick_hz)
    }

    /// The point between `previous` (before the last tick) and `current`
    /// that matches this frame's real time, for smooth motion at any frame
    /// rate: `frame.lerp(world.previous, world.player)`.
    pub fn lerp(&self, previous: [f32; 2], current: [f32; 2]) -> [f32; 2] {
        let t = self.alpha as f32;
        [0, 1].map(|i| previous[i] + (current[i] - previous[i]) * t)
    }
}

fn ticks_to_ms(ticks: u64, tick_hz: u32) -> u64 {
    let ms = u128::from(ticks) * 1000 / u128::from(tick_hz.max(1));
    u64::try_from(ms).unwrap_or(u64::MAX)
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

    /// The area mouse and touch input are reported in, e.g.
    /// `Some([480.0, 270.0])`: the simulation sees pointers
    /// ([`Input::pointers`]) at positions in these units, mapped the way
    /// [`Draw::fit`] shows the area, so `[0, 0]` is its top left corner
    /// whatever the window's size and the bars beside it. Draw with
    /// `d.fit(area)` so what is under a finger is what the simulation
    /// gets. `None` (the default) ignores the mouse and touches.
    ///
    /// The mouse is a pointer while its left button is down; each finger is
    /// another, up to [`MAX_POINTERS`].
    const POINTER_AREA: Option<[f32; 2]> = None;

    /// Called once the window exists. Load images, sprite sheets and sounds
    /// here ([`Context::add_sheet`], [`Context::add_png`],
    /// [`Context::add_sound`]) and look up the clips you draw
    /// ([`Sheet::clip`]). An error fails the run at start with its
    /// code; [`check_game`] runs this without a GPU.
    fn new(ctx: &mut Context<'_>, sim: &Self::Sim) -> Result<Self, Diagnostic>;

    /// Draws one frame from the simulation: [`Draw::clear`], a camera
    /// ([`Draw::fit`]), then rectangles, sprites and text, back to front.
    /// Runs once per displayed frame and must only draw: change no state
    /// that later frames depend on, and derive animation from
    /// simulation time ([`Frame::ms`], [`Clip::sprite`]), not from a counter
    /// in the view.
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

#[cfg(test)]
mod tests {
    use super::ticks_to_ms;

    #[test]
    fn ticks_become_whole_simulation_milliseconds() {
        assert_eq!(ticks_to_ms(0, 60), 0);
        assert_eq!(ticks_to_ms(1, 60), 16);
        assert_eq!(ticks_to_ms(6, 60), 100);
        assert_eq!(ticks_to_ms(10, 60), 166);
        assert_eq!(ticks_to_ms(11, 60), 183);
        assert_eq!(ticks_to_ms(36, 60), 600);
        assert_eq!(ticks_to_ms(3, 30), 100);
        assert_eq!(ticks_to_ms(u64::MAX, 1), u64::MAX);
    }
}
