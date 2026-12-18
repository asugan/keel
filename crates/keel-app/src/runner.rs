use std::fmt;
use std::sync::Arc;

use keel_core::{Action, ActionRef, Code, Diagnostic, FixedClock, Session};
use keel_render::{
    FrameOutcome, Gpu, Painter, PendingImage, RenderError, SkipReason, SurfaceOptions,
    WindowSurface,
};
use web_time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::audio::Audio;
use crate::pointer::{Pointers, Source};
use crate::verbose::note;
use crate::{Config, Context, Frame, FrameStats, Game, RunReport};

/// A run that did not finish normally, with its stable code (see
/// [`keel_core::Code`]). `report` holds whatever was measured before the
/// failure, if the window got that far.
#[derive(Debug)]
pub struct AppError {
    pub code: Code,
    pub message: String,
    pub report: Option<Box<RunReport>>,
}

impl AppError {
    /// The code and message, without the report.
    pub fn diagnostic(&self) -> Diagnostic {
        Diagnostic::new(self.code, self.message.clone())
    }
}

/// `context: err`, with the code for what failed.
pub(crate) fn render_error(context: &str, err: &RenderError) -> Diagnostic {
    let code = match err {
        RenderError::NoAdapter(_) => Code::NO_ADAPTER,
        RenderError::Png(_) | RenderError::Io(_) => Code::WRITE_FAILED,
        _ => Code::GPU_FAILED,
    };
    let message = if context.is_empty() {
        err.to_string()
    } else {
        format!("{context}: {err}")
    };
    Diagnostic::new(code, message)
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

/// Opens a window, runs `G` until it is closed (or `config.frames` are
/// presented) and returns what happened.
///
/// With `config.json`, the report is also printed to stdout as one JSON line,
/// including on failure. An unbound Escape closes the window. With `config.replay` the
/// replay's input drives the simulation and keys are ignored; with
/// `config.record` the run is saved as a replay file when the window closes.
#[cfg(not(target_arch = "wasm32"))]
pub fn run<G: Game>(config: Config) -> Result<RunReport, AppError> {
    let started = Instant::now();
    let json = config.json;
    crate::verbose::init_log(&config);
    let early = |err: Diagnostic| {
        if json {
            println!("{}", crate::report::error_json(&err));
        }
        AppError {
            code: err.code,
            message: err.message,
            report: None,
        }
    };
    if config.is_headless() {
        return Err(early(Diagnostic::new(
            Code::OPTION_CONFLICT,
            "--ticks, --scenario, and --replay without --frames, run without a window: \
             use run_ticks, or launch",
        )));
    }
    let mut runner = Runner::<G>::new(config, started).map_err(early)?;
    let event_loop = EventLoop::new().map_err(|err| {
        early(Diagnostic::new(
            Code::NO_DISPLAY,
            match err {
                winit::error::EventLoopError::RecreationAttempt => {
                    "could not start the event loop: winit allows only one per process, \
                     so run each windowed test in its own binary"
                        .into()
                }
                err => format!(
                    "could not start the event loop: {err}. Is there a display? \
                     (DISPLAY or WAYLAND_DISPLAY must be set)"
                ),
            },
        ))
    })?;

    if let Err(err) = event_loop.run_app(&mut runner) {
        runner.error.get_or_insert(Diagnostic::new(
            Code::NO_DISPLAY,
            format!("event loop failed: {err}"),
        ));
    }
    runner.finish();
    if let Some(path) = runner.config.record.clone() {
        match crate::headless::save_replay(&runner.session.replay(), &path) {
            Ok(()) => runner.recorded = Some(path),
            Err(err) => {
                runner.error.get_or_insert(err);
            }
        }
    }

    let report = runner.report();
    if runner.config.json {
        println!("{}", runner.report_json());
    }
    match runner.error {
        None => Ok(report.expect("a run without errors always has a report")),
        Some(err) => Err(AppError {
            code: err.code,
            message: err.message,
            report: report.map(Box::new),
        }),
    }
}

/// Starts `G` on a canvas appended to the page and returns immediately; the
/// browser drives the event loop from then on.
///
/// When the run ends (after `config.frames`, or on an error), the JSON report
/// is logged to the console and passed to `window.keelReport(json, png)` if
/// the page defines it, together with the screenshot as PNG bytes when one
/// was requested. `keel web run` uses this to collect results.
#[cfg(target_arch = "wasm32")]
pub fn spawn<G: Game>(config: Config) {
    use winit::platform::web::EventLoopExtWebSys;

    let started = Instant::now();
    let runner = match Runner::<G>::new(config, started) {
        Ok(runner) => runner,
        Err(err) => return crate::web::report_error(&err),
    };
    match EventLoop::new() {
        Ok(event_loop) => event_loop.spawn_app(runner),
        Err(err) => crate::web::report_error(&Diagnostic::new(
            Code::NO_DISPLAY,
            format!("could not start the event loop: {err}"),
        )),
    }
}

/// The GPU, created asynchronously in the browser and picked up by the next
/// redraw.
#[cfg(target_arch = "wasm32")]
type GpuSlot = std::rc::Rc<std::cell::RefCell<Option<Result<(Gpu, WindowSurface), Diagnostic>>>>;

struct Runner<G: Game> {
    config: Config,
    started: Instant,
    /// The simulation; exists before the window so setup errors come first.
    session: Session<G::Sim>,
    #[cfg(not(target_arch = "wasm32"))]
    balance: crate::balance::Watch,
    /// Playing a replay back: keys do not reach the simulation.
    replaying: bool,
    /// Where the run was saved as a replay, once it has been.
    recorded: Option<std::path::PathBuf>,
    /// The fields selected with `--fields`, once the run has ended.
    end_state: Option<keel_core::State>,
    bindings: Vec<(KeyCode, Action)>,
    /// Bound keys currently down, so releasing one of two keys bound to the
    /// same action keeps the action held.
    keys_down: Vec<KeyCode>,
    pointers: Pointers,
    window: Option<Arc<Window>>,
    #[cfg(target_arch = "wasm32")]
    gpu_slot: GpuSlot,
    state: Option<Running<G>>,
    /// A captured frame still being read back (browser only; natively the
    /// readback blocks).
    capture: Option<PendingImage>,
    /// The screenshot as PNG, handed to the page at the end (browser only).
    #[cfg(target_arch = "wasm32")]
    png: Option<Vec<u8>>,
    error: Option<Diagnostic>,
}

struct Running<G: Game> {
    gpu: Gpu,
    surface: WindowSurface,
    painter: Painter,
    game: G,
    /// Plays what the simulation plays; `None` if the game loads no sounds.
    audio: Option<Audio>,
    clock: FixedClock,
    frames: u64,
    skipped: u64,
    startup_ms: f64,
    page_first_frame_ms: Option<f64>,
    last_frame: Option<Instant>,
    last_present: Option<Instant>,
    intervals_ms: Vec<f64>,
    cpu_ms: Vec<f64>,
    screenshot: Option<std::path::PathBuf>,
    /// Why the last frame was skipped, if it was (`--verbose` notes changes).
    last_skip: Option<SkipReason>,
}

impl<G: Game> Runner<G> {
    /// Creates the simulation (or loads the replay) and checks the key
    /// bindings.
    fn new(config: Config, started: Instant) -> Result<Self, Diagnostic> {
        let crate::headless::Start {
            session, length, ..
        } = crate::headless::start_session::<G::Sim>(&config)?;
        let bindings = G::BINDINGS
            .iter()
            .map(|&(key, name)| {
                name.resolve(&session.actions())
                    .map(|action| (key, action))
                    .map_err(|err| {
                        Diagnostic::from(err).context(format_args!("bad key binding {key:?}"))
                    })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            config,
            started,
            session,
            #[cfg(not(target_arch = "wasm32"))]
            balance: Default::default(),
            replaying: length.is_some(),
            recorded: None,
            end_state: None,
            bindings,
            keys_down: Vec::new(),
            pointers: Pointers::new(G::POINTER_AREA),
            window: None,
            #[cfg(target_arch = "wasm32")]
            gpu_slot: GpuSlot::default(),
            state: None,
            capture: None,
            #[cfg(target_arch = "wasm32")]
            png: None,
            error: None,
        })
    }

    /// Presses or releases the actions bound to a key, at the next tick.
    fn key(&mut self, event: &KeyEvent) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        if event.repeat || self.replaying {
            return;
        }
        let down = event.state == ElementState::Pressed;
        let was_down = self.keys_down.contains(&code);
        if down == was_down {
            return;
        }
        if down {
            self.keys_down.push(code);
        } else {
            self.keys_down.retain(|&k| k != code);
        }
        for &(key, action) in &self.bindings {
            if key != code {
                continue;
            }
            let result = if down {
                self.session.press(action)
            } else if self
                .bindings
                .iter()
                .any(|&(k, a)| a == action && self.keys_down.contains(&k))
            {
                Ok(())
            } else {
                self.session.release(action)
            };
            result.expect("bindings are resolved when the runner is created");
        }
    }

    /// The window's inner size in physical pixels, which pointer positions
    /// are in.
    fn window_size(&self) -> [u32; 2] {
        self.window.as_ref().map_or([1, 1], |w| {
            // Web pointer events use CSS coordinates multiplied by the DPR.
            // The canvas backing store can have a different pixel density.
            #[cfg(target_arch = "wasm32")]
            {
                use winit::platform::web::WindowExtWebSys;
                if let Some(canvas) = w.canvas() {
                    return [canvas.client_width(), canvas.client_height()]
                        .map(|v| (f64::from(v) * w.scale_factor()).round() as u32);
                }
            }
            let size = w.inner_size();
            [size.width, size.height]
        })
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, err: Diagnostic) {
        self.error.get_or_insert(err);
        event_loop.exit();
    }

    fn surface_options(&self) -> SurfaceOptions {
        SurfaceOptions {
            vsync: self.config.vsync,
            backends: self.config.backends,
        }
    }

    fn create_window(&self, event_loop: &ActiveEventLoop) -> Result<Arc<Window>, Diagnostic> {
        let mut attributes = Window::default_attributes()
            .with_title(self.config.title.clone())
            .with_resizable(self.config.frames.is_none());
        // In the browser an interactive run fills whatever space the page's
        // CSS gives the canvas; automated runs use a fixed size.
        if cfg!(not(target_arch = "wasm32")) || self.config.frames.is_some() {
            attributes =
                attributes.with_inner_size(LogicalSize::new(self.config.width, self.config.height));
        }
        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowAttributesExtWebSys;
            attributes = attributes.with_append(true);
        }
        event_loop
            .create_window(attributes)
            .map(Arc::new)
            .map_err(|err| {
                Diagnostic::new(
                    Code::WINDOW_FAILED,
                    format!("could not create window: {err}"),
                )
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Diagnostic> {
        let window = self.create_window(event_loop)?;
        self.window = Some(window.clone());
        let size = window.inner_size();
        let (gpu, surface) = pollster::block_on(Gpu::with_window(
            window,
            Some(Box::new(event_loop.owned_display_handle())),
            size.width,
            size.height,
            self.surface_options(),
        ))
        .map_err(|err| render_error("", &err))?;
        self.begin(gpu, surface)
    }

    /// Browsers cannot block on the GPU, so it is created in a task that
    /// fills `gpu_slot` and asks for a redraw; [`Runner::frame`] picks it up.
    #[cfg(target_arch = "wasm32")]
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Diagnostic> {
        use winit::platform::web::WindowExtWebSys;

        let window = self.create_window(event_loop)?;
        self.window = Some(window.clone());
        let canvas = window
            .canvas()
            .ok_or_else(|| Diagnostic::new(Code::WINDOW_FAILED, "the window has no canvas"))?;
        let size = window.inner_size();
        let options = self.surface_options();
        let slot = self.gpu_slot.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = Gpu::with_window(
                keel_render::wgpu::SurfaceTarget::Canvas(canvas),
                None,
                size.width,
                size.height,
                options,
            )
            .await
            .map_err(|err| render_error("", &err));
            *slot.borrow_mut() = Some(result);
            window.request_redraw();
        });
        Ok(())
    }

    fn begin(&mut self, gpu: Gpu, mut surface: WindowSurface) -> Result<(), Diagnostic> {
        let window = self
            .window
            .as_ref()
            .expect("the window exists before the GPU");
        // The window may have been resized while the GPU was being created.
        let size = window.inner_size();
        surface.resize(&gpu, size.width, size.height);

        note(&self.config, || {
            let a = gpu.adapter_summary();
            let (w, h) = surface.size();
            format!(
                "GPU {} ({}, {}, driver {}), surface {:?} {w}x{h}, present {:?}; {}",
                a.name,
                a.backend,
                a.device_type,
                if a.driver.is_empty() {
                    "unknown"
                } else {
                    &a.driver
                },
                surface.format(),
                surface.present_mode(),
                crate::headless::describe(self.session.config()),
            )
        });
        let mut painter = Painter::new(&gpu, surface.format());
        let (game, sounds) = crate::new_game::<G>(
            Context {
                gpu: Some(&gpu),
                surface_format: surface.format(),
                size: surface.size(),
                painter: Some(&mut painter),
                sounds: Some(Vec::new()),
            },
            self.session.sim(),
        )?;
        let audio = Audio::open(&sounds, self.config.mute);
        if let Some(audio) = &audio {
            note(&self.config, || {
                format!("audio: {} sounds, {}", sounds.len(), audio.status())
            });
        }
        window.request_redraw();
        self.state = Some(Running {
            gpu,
            surface,
            painter,
            game,
            audio,
            clock: FixedClock::new(self.session.config().tick_hz, 8),
            frames: 0,
            skipped: 0,
            startup_ms: 0.0,
            page_first_frame_ms: None,
            last_frame: None,
            last_present: None,
            intervals_ms: Vec::new(),
            cpu_ms: Vec::new(),
            screenshot: None,
            last_skip: None,
        });
        Ok(())
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Diagnostic> {
        #[cfg(target_arch = "wasm32")]
        if self.state.is_none() {
            let ready = self.gpu_slot.borrow_mut().take();
            match ready {
                Some(Ok((gpu, surface))) => self.begin(gpu, surface)?,
                Some(Err(err)) => return Err(err),
                None => return Ok(()),
            }
        }
        if self.capture.is_some() {
            return self.finish_capture(event_loop);
        }
        self.frame(event_loop)
    }

    fn frame(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Diagnostic> {
        let (Some(state), Some(window)) = (self.state.as_mut(), self.window.as_ref()) else {
            return Ok(());
        };
        let now = Instant::now();
        let dt = state
            .last_frame
            .map_or(0.0, |last| now.duration_since(last).as_secs_f64());
        state.last_frame = Some(now);

        #[cfg(not(target_arch = "wasm32"))]
        if !self.replaying {
            self.balance.poll(&self.config, &mut self.session);
        }
        for _ in 0..state.clock.advance(dt) {
            self.session.step();
            if let Some(audio) = &mut state.audio {
                self.session.sound_indices().for_each(|i| audio.play(i));
            }
        }
        let frame = Frame {
            sim: self.session.sim(),
            tick: self.session.tick(),
            alpha: state.clock.alpha(),
            tick_hz: self.session.config().tick_hz,
        };

        let is_last = self.config.frames == Some(state.frames + 1);
        let capture = is_last && self.config.screenshot.is_some();
        let size = state.surface.size();
        if size.0 > 0 && size.1 > 0 {
            state
                .game
                .draw(&mut state.painter.begin(size.0, size.1), &frame);
            state.game.prepare(
                &mut Context {
                    gpu: Some(&state.gpu),
                    surface_format: state.surface.format(),
                    size,
                    painter: Some(&mut state.painter),
                    sounds: None,
                },
                &frame,
            );
            state.painter.prepare(&state.gpu);
        }
        let clear = state.painter.clear_color();
        window.pre_present_notify();
        let (game, painter) = (&mut state.game, &state.painter);
        let outcome = state
            .surface
            .render(&state.gpu, clear, capture, |pass| {
                painter.render(pass);
                game.render(pass);
            })
            .map_err(|err| render_error("", &err))?;
        let presented_at = Instant::now();

        match outcome {
            FrameOutcome::Skipped(reason) => {
                state.skipped += 1;
                if state.last_skip != Some(reason) {
                    state.last_skip = Some(reason);
                    let frame = state.frames;
                    note(&self.config, || {
                        format!("skipping frames after frame {frame}: {reason:?}")
                    });
                }
                if reason == SkipReason::ZeroSize {
                    // Wait for a Resized event instead of spinning.
                    return Ok(());
                }
            }
            FrameOutcome::Presented | FrameOutcome::Captured(_) => {
                state.frames += 1;
                state.last_skip = None;
                state
                    .cpu_ms
                    .push(presented_at.duration_since(now).as_secs_f64() * 1000.0);
                if let Some(last) = state.last_present {
                    state
                        .intervals_ms
                        .push(presented_at.duration_since(last).as_secs_f64() * 1000.0);
                } else {
                    state.startup_ms =
                        presented_at.duration_since(self.started).as_secs_f64() * 1000.0;
                    state.page_first_frame_ms = page_time_ms();
                    let ms = state.startup_ms;
                    note(&self.config, || format!("first frame after {ms:.1} ms"));
                }
                state.last_present = Some(presented_at);

                if let FrameOutcome::Captured(pending) = outcome {
                    self.capture = Some(pending);
                    return self.finish_capture(event_loop);
                }
            }
        }

        if self.config.frames.is_some_and(|n| state.frames >= n) {
            event_loop.exit();
        } else {
            window.request_redraw();
        }
        Ok(())
    }

    /// Saves (natively) or keeps (browser) the captured frame once its pixels
    /// are back, then ends the run. Captures only happen on the last frame.
    fn finish_capture(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Diagnostic> {
        let (Some(state), Some(pending)) = (self.state.as_mut(), self.capture.take()) else {
            return Ok(());
        };
        let path = self
            .config
            .screenshot
            .clone()
            .expect("capture is only requested with a screenshot path");

        #[cfg(not(target_arch = "wasm32"))]
        {
            pending
                .wait(&state.gpu)
                .and_then(|image| image.save_png(&path))
                .map_err(|err| render_error("could not save screenshot", &err))?;
        }
        #[cfg(target_arch = "wasm32")]
        {
            if !pending.is_ready(&state.gpu) {
                self.capture = Some(pending);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                return Ok(());
            }
            let png = pending
                .into_image()
                .and_then(|image| image.encode_png())
                .map_err(|err| render_error("could not capture screenshot", &err))?;
            self.png = Some(png);
        }

        state.screenshot = Some(path);
        event_loop.exit();
        Ok(())
    }

    /// Checks the replay's checkpoints and selects the reported fields once
    /// the run has ended.
    fn finish(&mut self) {
        let (state, error) = crate::headless::finish(&self.session, &self.config);
        self.end_state = state;
        if let Some(err) = error {
            self.error.get_or_insert(err);
        }
        note(&self.config, || {
            let (frames, skipped) = self
                .state
                .as_ref()
                .map_or((0, 0), |s| (s.frames, s.skipped));
            format!(
                "presented {frames} frames, skipped {skipped}, ran {} ticks, {} checkpoints \
                 matched{}",
                self.session.tick(),
                self.session.checkpoints_matched(),
                self.error
                    .as_ref()
                    .map_or_else(String::new, |e| format!(", failed: {}", e.code))
            )
        });
    }

    fn report(&self) -> Option<RunReport> {
        let state = self.state.as_ref()?;
        let window = self.window.as_ref()?;
        let adapter = state.gpu.adapter_summary();
        let (width, height) = state.surface.size();
        Some(RunReport {
            adapter: adapter.name,
            backend: adapter.backend,
            device_type: adapter.device_type,
            surface_format: format!("{:?}", state.surface.format()),
            present_mode: format!("{:?}", state.surface.present_mode()),
            width,
            height,
            scale_factor: window.scale_factor(),
            frames: state.frames,
            skipped: state.skipped,
            ticks: self.session.tick(),
            seed: self.session.config().seed,
            tick_hz: self.session.config().tick_hz,
            inputs: self.session.inputs_applied() as u64,
            replay: self.config.replay.clone(),
            record: self.recorded.clone(),
            startup_ms: state.startup_ms,
            page_first_frame_ms: state.page_first_frame_ms,
            elapsed_ms: self.started.elapsed().as_secs_f64() * 1000.0,
            frame_interval: FrameStats::from_samples(&state.intervals_ms),
            frame_cpu: FrameStats::from_samples(&state.cpu_ms),
            checkpoint: Some(self.session.checkpoint()),
            checks: self.session.checkpoints_matched(),
            diverged_at: self.session.divergence().map(|d| d.tick),
            state: self.end_state.clone(),
            screenshot: state.screenshot.clone(),
            audio: state.audio.as_ref().map(Audio::status),
            sounds_played: state.audio.as_ref().map_or(0, Audio::played),
            error: self.error.clone(),
        })
    }

    /// The report as one JSON line, or `{"error": ...}` if the run failed
    /// before the window and GPU existed.
    fn report_json(&self) -> String {
        if let Some(report) = self.report() {
            return report.to_json();
        }
        let ended = Diagnostic::new(Code::WINDOW_FAILED, "the run ended before it started");
        crate::report::error_json(self.error.as_ref().unwrap_or(&ended))
    }
}

/// Milliseconds since the page started loading (browser only).
fn page_time_ms() -> Option<f64> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()?.performance().map(|p| p.now())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

impl<G: Game> ApplicationHandler for Runner<G> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Some(timeout) = self.config.timeout {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.started + timeout));
        }
        if let Err(message) = self.start(event_loop) {
            self.fail(event_loop, message);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let WindowEvent::KeyboardInput { .. }
        | WindowEvent::MouseInput { .. }
        | WindowEvent::Touch(_) = event
            && let Some(audio) = self.state.as_ref().and_then(|s| s.audio.as_ref())
        {
            audio.resume();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            #[cfg(not(target_arch = "wasm32"))]
            WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        logical_key: winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
                        state: winit::event::ElementState::Pressed,
                        ..
                    },
                ..
            } if self.replaying
                || !self.bindings.iter().any(|&(key, _)| key == KeyCode::Escape) =>
            {
                event_loop.exit()
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(&event),
            WindowEvent::CursorMoved { position, .. } if !self.replaying => {
                let window = self.window_size();
                let at = [position.x, position.y];
                self.pointers.cursor_moved(&mut self.session, window, at);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if !self.replaying => {
                let window = self.window_size();
                let down = state == ElementState::Pressed;
                self.pointers.mouse(&mut self.session, window, down);
            }
            WindowEvent::Touch(touch) if !self.replaying => {
                let window = self.window_size();
                let (source, at) = (
                    Source::Touch(touch.id),
                    [touch.location.x, touch.location.y],
                );
                let session = &mut self.session;
                match touch.phase {
                    TouchPhase::Started => self.pointers.down(session, source, window, at),
                    TouchPhase::Moved => self.pointers.moved(session, source, window, at),
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        self.pointers.up(session, source, window, at);
                    }
                }
            }
            // Key-up events for keys released elsewhere never arrive, nor
            // button-up events for a mouse released outside the window.
            WindowEvent::Focused(false) => {
                self.keys_down.clear();
                self.pointers.clear();
                if !self.replaying {
                    self.session.release_all();
                }
            }
            WindowEvent::Resized(size) => {
                if let (Some(state), Some(window)) = (self.state.as_mut(), self.window.as_ref()) {
                    state.surface.resize(&state.gpu, size.width, size.height);
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(message) = self.redraw(event_loop) {
                    self.fail(event_loop, message);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(timeout), Some(wanted)) = (self.config.timeout, self.config.frames) else {
            return;
        };
        if self.started.elapsed() >= timeout {
            let got = self.state.as_ref().map_or(0, |s| s.frames);
            let why = if self.capture.is_some() {
                "the screenshot never came back from the GPU"
            } else {
                "window hidden or minimised?"
            };
            self.fail(
                event_loop,
                Diagnostic::new(
                    Code::TIMED_OUT,
                    format!(
                        "timed out after {:.1} s with {got}/{wanted} frames presented ({why})",
                        timeout.as_secs_f64()
                    ),
                ),
            );
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.finish();
        if self.config.json || self.error.is_some() {
            crate::web::report(&self.report_json(), self.png.as_deref());
        }
    }
}
