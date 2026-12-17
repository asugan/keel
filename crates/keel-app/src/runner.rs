use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use keel_core::FixedClock;
use keel_render::{FrameOutcome, Gpu, SkipReason, SurfaceOptions, WindowSurface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::{Config, Context, FrameStats, Game, RunReport};

/// A run that did not finish normally. `report` holds whatever was measured
/// before the failure, if the window got that far.
#[derive(Debug)]
pub struct AppError {
    pub message: String,
    pub report: Option<Box<RunReport>>,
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
/// including on failure. Escape closes the window.
pub fn run<G: Game>(config: Config) -> Result<RunReport, AppError> {
    let started = Instant::now();
    let event_loop = EventLoop::new().map_err(|err| AppError {
        message: format!(
            "could not start the event loop: {err}. Is there a display? \
             (DISPLAY or WAYLAND_DISPLAY must be set)"
        ),
        report: None,
    })?;

    let mut runner = Runner::<G> {
        config,
        started,
        state: None,
        error: None,
    };
    if let Err(err) = event_loop.run_app(&mut runner) {
        runner
            .error
            .get_or_insert(format!("event loop failed: {err}"));
    }

    let report = runner.report();
    if runner.config.json {
        if let Some(report) = &report {
            println!("{}", report.to_json());
        } else if let Some(err) = &runner.error {
            let mut json = String::from("{\"error\":");
            crate::report::write_str(&mut json, err);
            json.push('}');
            println!("{json}");
        }
    }
    match runner.error {
        None => Ok(report.expect("a run without errors always has a report")),
        Some(message) => Err(AppError {
            message,
            report: report.map(Box::new),
        }),
    }
}

struct Runner<G> {
    config: Config,
    started: Instant,
    state: Option<Running<G>>,
    error: Option<String>,
}

struct Running<G> {
    window: Arc<Window>,
    gpu: Gpu,
    surface: WindowSurface,
    game: G,
    clock: FixedClock,
    frames: u64,
    skipped: u64,
    startup_ms: f64,
    last_frame: Option<Instant>,
    last_present: Option<Instant>,
    intervals_ms: Vec<f64>,
    cpu_ms: Vec<f64>,
    screenshot: Option<std::path::PathBuf>,
}

impl<G: Game> Runner<G> {
    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        self.error.get_or_insert(message);
        event_loop.exit();
    }

    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let attributes = Window::default_attributes()
            .with_title(self.config.title.clone())
            .with_inner_size(LogicalSize::new(self.config.width, self.config.height))
            .with_resizable(self.config.frames.is_none());
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|err| format!("could not create window: {err}"))?,
        );
        let size = window.inner_size();
        let (gpu, surface) = pollster::block_on(Gpu::with_window(
            window.clone(),
            Some(Box::new(event_loop.owned_display_handle())),
            size.width,
            size.height,
            SurfaceOptions {
                vsync: self.config.vsync,
            },
        ))
        .map_err(|err| err.to_string())?;

        if self.config.screenshot.is_some() && !surface.can_capture() {
            return Err(format!(
                "--screenshot is not supported here: the {:?} surface cannot be copied from",
                gpu.adapter_summary().backend
            ));
        }

        let game = G::new(&Context {
            gpu: &gpu,
            surface_format: surface.format(),
            size: surface.size(),
        });
        window.request_redraw();
        self.state = Some(Running {
            window,
            gpu,
            surface,
            game,
            clock: FixedClock::new(self.config.update_hz, 8),
            frames: 0,
            skipped: 0,
            startup_ms: 0.0,
            last_frame: None,
            last_present: None,
            intervals_ms: Vec::new(),
            cpu_ms: Vec::new(),
            screenshot: None,
        });
        Ok(())
    }

    fn frame(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let Some(state) = self.state.as_mut() else {
            return Ok(());
        };
        let now = Instant::now();
        let dt = state
            .last_frame
            .map_or(0.0, |last| now.duration_since(last).as_secs_f64());
        state.last_frame = Some(now);

        for _ in 0..state.clock.advance(dt) {
            state.game.update(state.clock.step());
        }

        let is_last = self.config.frames == Some(state.frames + 1);
        let capture = is_last && self.config.screenshot.is_some();
        let size = state.surface.size();
        if size.0 > 0 && size.1 > 0 {
            state.game.prepare(&Context {
                gpu: &state.gpu,
                surface_format: state.surface.format(),
                size,
            });
        }
        let clear = state.game.clear_color();
        state.window.pre_present_notify();
        let game = &mut state.game;
        let outcome = state
            .surface
            .render(&state.gpu, clear, capture, |pass| game.render(pass))
            .map_err(|err| err.to_string())?;
        let presented_at = Instant::now();

        match outcome {
            FrameOutcome::Skipped(reason) => {
                state.skipped += 1;
                if reason == SkipReason::ZeroSize {
                    // Wait for a Resized event instead of spinning.
                    return Ok(());
                }
            }
            FrameOutcome::Presented | FrameOutcome::Captured(_) => {
                state.frames += 1;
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
                }
                state.last_present = Some(presented_at);

                if let FrameOutcome::Captured(image) = outcome {
                    let path = self
                        .config
                        .screenshot
                        .clone()
                        .expect("capture is only requested with a screenshot path");
                    image
                        .save_png(&path)
                        .map_err(|err| format!("could not save screenshot: {err}"))?;
                    state.screenshot = Some(path);
                }
            }
        }

        if self.config.frames.is_some_and(|n| state.frames >= n) {
            event_loop.exit();
        } else {
            state.window.request_redraw();
        }
        Ok(())
    }

    fn report(&self) -> Option<RunReport> {
        let state = self.state.as_ref()?;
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
            scale_factor: state.window.scale_factor(),
            frames: state.frames,
            skipped: state.skipped,
            ticks: state.clock.tick(),
            startup_ms: state.startup_ms,
            elapsed_ms: self.started.elapsed().as_secs_f64() * 1000.0,
            frame_interval: FrameStats::from_samples(&state.intervals_ms),
            frame_cpu: FrameStats::from_samples(&state.cpu_ms),
            screenshot: state.screenshot.clone(),
            error: self.error.clone(),
        })
    }
}

impl<G: Game> ApplicationHandler for Runner<G> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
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
        match event {
            WindowEvent::CloseRequested
            | WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(state) = self.state.as_mut() {
                    state.surface.resize(&state.gpu, size.width, size.height);
                    state.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(message) = self.frame(event_loop) {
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
            self.fail(
                event_loop,
                format!(
                    "timed out after {:.1} s with {got}/{wanted} frames presented \
                     (window hidden or minimised?)",
                    timeout.as_secs_f64()
                ),
            );
        }
    }
}
