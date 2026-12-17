//! Sprite sheets: loading and checking without a GPU (`check_game`), and
//! clip frames drawn offscreen, compared with the sheet's own pixels.
//!
//! The fixture is the `mage` example's sheet, exported by Aseprite.
//! Without a GPU: `WGPU_ADAPTER_NAME=llvmpipe cargo test -p keel-app --test sheet`.

use std::sync::OnceLock;

use keel_app::{
    Clip, Code, Color, Context, Diagnostic, Draw, Frame, Game, Gpu, Image, Inspector, Painter,
    Setup, Sheet, SheetFile, Simulation, Tick, check_game, sheet,
};
use keel_render::OffscreenTarget;

const MAGE: SheetFile = sheet!("mage", "examples/assets/sprites");

struct Still;

impl Simulation for Still {
    const ACTIONS: &'static [&'static str] = &["left"];
    fn new(_: &mut Setup<'_>) -> Self {
        Still
    }
    fn step(&mut self, _: &mut Tick<'_>) {}
    fn inspect(&self, _: &mut Inspector<'_>) {}
}

/// A view that loads `MAGE` (or a broken copy) and looks up `CLIP`.
struct View<const BROKEN: bool, const CLIP: char>;

impl<const BROKEN: bool, const CLIP: char> Game for View<BROKEN, CLIP> {
    type Sim = Still;
    const BINDINGS: &'static [(keel_app::KeyCode, &'static str)] =
        &[(keel_app::KeyCode::ArrowLeft, "left")];

    fn new(ctx: &mut Context<'_>, _: &Still) -> Result<Self, Diagnostic> {
        let file = if BROKEN {
            // The run tag's last frame is one past the end.
            let json = MAGE
                .json
                .replace("\"from\": 4, \"to\": 9", "\"from\": 4, \"to\": 10");
            SheetFile {
                json: Box::leak(json.into_boxed_str()),
                ..MAGE
            }
        } else {
            MAGE
        };
        let mage = ctx.add_sheet(file)?;
        mage.clip(if CLIP == 'r' { "run" } else { "running" })?;
        Ok(View)
    }

    fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, Still>) {}
}

#[test]
fn check_game_loads_the_sheet_and_its_clips() {
    check_game::<View<false, 'r'>>().unwrap();
}

#[test]
fn check_game_names_an_unknown_clip() {
    let err = check_game::<View<false, 'x'>>().unwrap_err();
    assert_eq!(err.code, Code::UNKNOWN_ASSET);
    assert_eq!(
        err.message,
        "examples/assets/sprites/mage.json: sprite sheet \"mage\" has no clip \"running\" \
         (clips: idle, run)"
    );
}

#[test]
fn check_game_names_the_bad_line() {
    let err = check_game::<View<true, 'r'>>().unwrap_err();
    assert_eq!(err.code, Code::BAD_ASSET);
    let line = MAGE
        .json
        .lines()
        .position(|l| l.contains("\"name\": \"run\""))
        .unwrap()
        + 1;
    assert!(
        err.message.starts_with(&format!(
            "examples/assets/sprites/mage.json:{line}: meta.frameTags[1] (\"run\"): to = 10"
        )),
        "{err}"
    );
}

#[test]
fn a_png_that_does_not_decode_is_a_bad_asset() {
    let file = SheetFile {
        png: b"not a png",
        ..MAGE
    };
    let err = file.load().unwrap_err();
    assert_eq!(err.code, Code::BAD_ASSET);
    assert!(
        err.message
            .starts_with("examples/assets/sprites/mage.png: "),
        "{err}"
    );
}

#[test]
fn clips_follow_the_frame_durations() {
    let (_, data) = MAGE.load().unwrap();
    let texture = keel_render::TextureId::unloaded(240, 24).unwrap();
    let sheet = Sheet::from_parts(texture, data);
    let run = sheet.clip("run").unwrap();
    assert_eq!(run.len(), 6);
    assert_eq!(run.duration_ms(), 600);
    let frames: Vec<usize> = [0, 99, 100, 250, 599, 600, 1450]
        .map(|ms| run.sheet_frame_at(ms))
        .into();
    assert_eq!(frames, [4, 4, 5, 6, 9, 4, 6]);
    let idle = sheet.clip("idle").unwrap();
    assert_eq!(idle.duration_ms(), 668);
    assert_eq!(idle.sheet_frame_at(166), 0);
    assert_eq!(idle.sheet_frame_at(167), 1);
}

fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| Gpu::new_blocking().unwrap_or_else(|err| panic!("{err}")))
}

/// Draws `clip` at `ms`, unmirrored centred on (12, 12) and mirrored centred
/// on (36, 12), in a 48×24 frame, one pixel per unit, on black.
fn render(painter: &mut Painter, clip: &Clip, ms: u64) -> Image {
    let gpu = gpu();
    {
        let mut d = painter.begin(48, 24);
        d.sprite(clip.sprite(ms, [12.0, 12.0]));
        d.sprite(clip.sprite(ms, [36.0, 12.0]).flip_x(true));
    }
    painter.prepare(gpu);
    let target = OffscreenTarget::new(gpu, 48, 24);
    target
        .render(gpu, Color::BLACK, |pass| painter.render(pass))
        .unwrap()
}

/// The sheet pixel at `(x, y)` over black (the art is opaque or clear).
fn over_black(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let p = image.pixel(x, y);
    match p[3] {
        0 => [0, 0, 0, 255],
        255 => p,
        a => panic!("fixture pixel ({x}, {y}) is partly transparent ({a})"),
    }
}

#[test]
fn every_run_frame_draws_its_own_pixels_in_place_and_mirrored() {
    let gpu = gpu();
    let (image, data) = MAGE.load().unwrap();
    let mut painter = Painter::new(gpu, OffscreenTarget::FORMAT);
    let texture = painter
        .add_texture(gpu, &image, keel_app::Filter::Nearest)
        .unwrap();
    let sheet = Sheet::from_parts(texture, data);
    let run = sheet.clip("run").unwrap();
    let mut distinct = Vec::new();
    for (i, ms) in [0, 100, 200, 300, 400, 500].into_iter().enumerate() {
        let shot = render(&mut painter, &run, ms);
        let index = 4 + i;
        assert_eq!(run.sheet_frame_at(ms), index);
        let frame = sheet.data().frames()[index];
        for y in 0..24 {
            for x in 0..24 {
                let expected = over_black(&image, frame.x + x, frame.y + y);
                let mirrored = over_black(&image, frame.x + 23 - x, frame.y + y);
                for (got, want, what) in [
                    (shot.pixel(x, y), expected, "in place"),
                    (shot.pixel(24 + x, y), mirrored, "mirrored"),
                ] {
                    let close = got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1);
                    assert!(
                        close,
                        "frame {index} {what}, pixel ({x}, {y}): {got:?} != {want:?}"
                    );
                }
            }
        }
        distinct.push(shot.pixels().to_vec());
    }
    distinct.dedup();
    assert_eq!(distinct.len(), 6, "every run frame looks different");
}
