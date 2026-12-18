//! `--ticks N --screenshot PATH` (`run_headless`): the game draws the state
//! after the last tick offscreen, without a window.
//!
//! Without a GPU: `WGPU_ADAPTER_NAME=llvmpipe cargo test -p keel-app --test screenshot`.

use std::path::{Path, PathBuf};

use keel_app::{
    Code, Color, Config, Context, Diagnostic, Draw, Frame, Game, Image, Inspector, Setup,
    Simulation, Tick, run_headless, sheet,
};

/// A square that moves one unit right per tick from x 0.
struct Slide {
    x: f32,
    previous: f32,
}

impl Simulation for Slide {
    fn new(_: &mut Setup<'_>) -> Self {
        Slide {
            x: 0.0,
            previous: 0.0,
        }
    }
    fn step(&mut self, _: &mut Tick<'_>) {
        self.previous = self.x;
        self.x += 1.0;
    }
    fn inspect(&self, s: &mut Inspector<'_>) {
        s.field("x", self.x);
    }
}

struct View;

impl Game for View {
    type Sim = Slide;
    fn new(_: &mut Context<'_>, _: &Slide) -> Result<Self, Diagnostic> {
        Ok(View)
    }
    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, Slide>) {
        d.clear(Color::rgb(0.0, 0.0, 1.0));
        let x = frame.lerp([frame.sim.previous, 0.0], [frame.sim.x, 0.0])[0];
        d.rect([x, 0.0], [2.0, 2.0], Color::WHITE);
        d.ui_bounds("moving", [x, 0.0], [2.0, 2.0]);
        d.fit([8.0, 2.0]);
        d.ui_bounds("fixed", [3.5, 0.0], [1.0, 1.0]); // pixels 7..9
    }
}

/// Asks the mage sheet for a clip it does not have.
struct BadClip;

impl Game for BadClip {
    type Sim = Slide;
    fn new(ctx: &mut Context<'_>, _: &Slide) -> Result<Self, Diagnostic> {
        ctx.add_sheet(sheet!("mage", "examples/assets/sprites"))?
            .clip("running")?;
        Ok(BadClip)
    }
    fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, Slide>) {}
}

fn shot_path(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("screenshot-test");
    let _ = std::fs::remove_dir_all(dir.join(name));
    dir.join(name).join("shot.png")
}

fn config(ticks: u64, path: &Path) -> Config {
    let mut config = Config::new("test");
    config.ticks = Some(ticks);
    config.screenshot = Some(path.to_path_buf());
    config.width = 16;
    config.height = 4;
    config
}

#[test]
fn draws_the_state_after_the_last_tick() {
    let path = shot_path("slide");
    let report = run_headless::<View>(&config(5, &path));
    assert_eq!(report.error, None);
    assert_eq!(report.ticks, 5);
    assert_eq!(report.screenshot.as_ref(), Some(&path));
    assert!(report.adapter.is_some());
    let json = report.to_json();
    assert!(json.contains(r#""screenshot":""#), "{json}");

    // One unit per pixel: the square covers x 5..7, the current state
    // rather than the one before the last tick.
    let image = Image::load_png(&path).unwrap();
    assert_eq!((image.width(), image.height()), (16, 4));
    for x in 0..16 {
        let expected = if (5..7).contains(&x) {
            [255, 255, 255, 255]
        } else {
            [0, 0, 255, 255]
        };
        assert_eq!(image.pixel(x, 0), expected, "pixel ({x}, 0)");
    }
}

#[test]
fn ui_checks_use_screen_pixels_and_keep_the_full_frame_on_failure() {
    for (tick, reason) in [(6, "overlaps"), (15, "viewport")] {
        let path = shot_path(reason);
        let report = run_headless::<View>(&config(tick, &path));
        let error = report.error.unwrap();
        assert_eq!(error.code, Code::UI_BOUNDS);
        assert!(error.message.contains(reason) && error.message.contains("moving"));
        assert_eq!(report.screenshot.as_ref(), Some(&path));
        let image = Image::load_png(&path).unwrap();
        assert_eq!((image.width(), image.height()), (16, 4));
        assert_eq!(image.pixel(tick as u32, 0), [255; 4]);
    }
}

#[test]
fn a_view_that_fails_to_load_fails_the_run_without_a_file() {
    let path = shot_path("bad-clip");
    let report = run_headless::<BadClip>(&config(3, &path));
    let err = report.error.expect("an unknown clip fails the run");
    assert_eq!(err.code, Code::UNKNOWN_ASSET);
    assert_eq!(report.ticks, 3, "the ticks still ran");
    assert_eq!(report.screenshot, None);
    assert!(!path.exists());
}

#[test]
fn without_a_screenshot_no_gpu_is_needed() {
    let mut config = Config::new("test");
    config.ticks = Some(3);
    // BadClip would fail if the view were created.
    let report = run_headless::<BadClip>(&config);
    assert_eq!(report.error, None);
    assert_eq!(report.adapter, None);
}
