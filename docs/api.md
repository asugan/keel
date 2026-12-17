# Keel game API

What a game uses, for Keel at this revision. Every Rust block below is compiled and run as a test of `keel-app` (`cargo test -p keel-app --doc`), so it matches the code. Read this instead of the engine source; everything is imported from `keel_app`.

A game has two parts:

- a [`Simulation`](#simulation) in `src/sim.rs`: state and rules in fixed ticks, with no window, GPU or clock, so it runs headless in tests and scenarios;
- a [`Game`](#game) in `src/view.rs`: reads the simulation once per displayed frame, draws it with [`Draw`](#draw) and maps keys to actions. It changes no game state.

## Simulation

```rust
use keel_app::{Inspector, Setup, Simulation, Tick};

pub struct World {
    pub x: f32,
    pub previous: f32, // only for smooth drawing
    pub hits: u32,
    speed: f32,
}

impl Simulation for World {
    const ACTIONS: &'static [&'static str] = &["left", "right", "fire"];
    const SETTINGS: &'static [&'static str] = &["SPEED"]; // SPEED=90 cargo run

    fn new(setup: &mut Setup<'_>) -> Self {
        let speed = setup.setting("SPEED", 60.0);
        Self { x: 0.0, previous: 0.0, hits: 0, speed }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        self.previous = self.x;
        self.x += tick.input.axis("left", "right") * self.speed * tick.dt32();
        if tick.input.pressed("fire") && tick.rng.chance(0.5) {
            self.hits += 1;
        }
    }

    // Every field later ticks depend on, in a fixed order.
    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("player", |s| s.field("x", self.x)); // "player.x"
        s.field("hits", self.hits);
        s.field("speed", self.speed);
    }
}
```

- `Tick`: `index` (from 0), `dt` and `dt32()` (seconds per tick), `time()`, `input`, `rng`.
- `tick.input`: `held(a)`, `pressed(a)` and `released(a)` (this tick only), `axis(negative, positive)` (-1, 0 or 1). Unknown action names panic; declare them in `ACTIONS`.
- `tick.rng` (seeded, the only randomness allowed): `next_f32()` in `0..1`, `range_f32(lo, hi)`, `below(n)`, `chance(p)`, `next_u32()`, `next_u64()`.
- `Inspector`: `field(name, value)` for numbers, bools and strings, `group(name, |s| …)`, `list(name, items, |s, item| …)` (`enemy.0.x`, …).

Test with a `Session`: input at exact ticks, no window or GPU.

```rust
# use keel_app::{Inspector, Setup, Simulation, Tick};
# pub struct World { pub x: f32 }
# impl Simulation for World {
#     const ACTIONS: &'static [&'static str] = &["right"];
#     fn new(_: &mut Setup<'_>) -> Self { Self { x: 0.0 } }
#     fn step(&mut self, t: &mut Tick<'_>) { if t.input.held("right") { self.x += 1.0 } }
#     fn inspect(&self, s: &mut Inspector<'_>) { s.group("player", |s| s.field("x", self.x)) }
# }
use keel_app::{Edge, Session, SimConfig, Value};

let mut session = Session::<World>::new(SimConfig::new(7)).unwrap(); // seed 7
session.schedule(10, "right", Edge::Press).unwrap();
session.schedule(70, "right", Edge::Release).unwrap();
session.run(120); // ticks; also press(a), release(a), run_until(tick)
assert_eq!(session.state().get("player.x"), Some(&Value::F32(60.0)));
assert_eq!(session.sim().x, 60.0);
```

## Game

```rust,no_run
# use keel_app::{Setup, Simulation, Tick};
# pub struct World { pub player: [f32; 2], pub previous: [f32; 2], pub lives: u32 }
# impl Simulation for World {
#     const ACTIONS: &'static [&'static str] = &["left", "right"];
#     fn new(_: &mut Setup<'_>) -> Self { Self { player: [20.0; 2], previous: [20.0; 2], lives: 3 } }
#     fn step(&mut self, _: &mut Tick<'_>) {}
# }
use keel_app::{Color, Context, Draw, Frame, Game, KeyCode};

const FIELD: [f32; 2] = [320.0, 180.0];

pub struct View;

impl Game for View {
    type Sim = World;

    // Physical keys, so WASD stays in place on other layouts.
    const BINDINGS: &'static [(KeyCode, &'static str)] = &[
        (KeyCode::ArrowLeft, "left"),
        (KeyCode::KeyA, "left"),
        (KeyCode::ArrowRight, "right"),
        (KeyCode::KeyD, "right"),
    ];

    // Once, when the window exists: load textures here.
    fn new(_: &mut Context<'_>, _: &World) -> Self {
        View
    }

    // Once per displayed frame, back to front.
    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, World>) {
        let world = frame.sim;
        d.clear(Color::from_srgb8(24, 26, 34, 255));
        d.fit(FIELD);
        d.rect([0.0, 0.0], FIELD, Color::from_srgb8(40, 44, 58, 255));
        let p = frame.lerp(world.previous, world.player);
        d.rect([p[0] - 6.0, p[1] - 6.0], [12.0, 12.0], Color::WHITE);
        d.text([4.0, 4.0], format_args!("LIVES {}", world.lives), 8.0, Color::WHITE);
    }
}

fn main() {
    keel_app::launch::<View>(keel_app::Config::new("My game"));
}
```

`Frame`: `sim`, `tick` (ticks run so far), `alpha` (real time between the last tick and the next, `0..1`) and `lerp(previous, current)`, which uses `alpha` for smooth motion at any frame rate. `draw` runs once per displayed frame and must only draw: derive animation from `frame.tick`, not from a counter in the view.

## Draw

| Call | Does |
| --- | --- |
| `d.clear(color)` | Sets the frame's background colour (default black). It is the colour the frame starts with, so it never erases what was drawn; the last call wins. |
| `d.fit(area)` | Shows the world from `[0, 0]` to `area`, centred and as large as fits, for what is drawn after it. |
| `d.camera(Camera2d::new(center, viewport))` | Shows `viewport / zoom` world units around `center` (set `camera.zoom` to zoom). Same rule as `fit`. |
| `d.visible()` | The window's corners in world units with the current camera, `(top_left, bottom_right)`. |
| `d.rect(position, size, color)` | A solid rectangle; `position` is its top left corner. |
| `d.sprite(sprite)` | A textured quad; see [Sprites](#sprites-sheets-and-animation). |
| `d.text(position, text, height, color)` | Text with its top left corner at `position`; returns the size it covers, `[width, height]`. |
| `d.text_size(text, height)` | That size, without drawing. |

Later calls draw on top. Units are world units: `y` points down and `[0, 0]` is the top left of the area.

### Cameras and the HUD

- A frame starts with one unit per window pixel, `[0, 0]` at the top left. `fit` and `camera` apply to what is drawn after them; switch cameras freely within a frame.
- A camera keeps the aspect ratio. The whole requested area is visible and the window shows more world on the sides left over, so `fit([320.0, 180.0])` shows `320×180` at 1280×720 but `320×240` at 800×600 (`visible()` is `([0, -30], [320, 210])`). Nothing is clipped; draw a background rectangle to mark the field. Game rules never depend on the window: keep bounds in the simulation.
- For a HUD over a moving camera, switch to a fixed one after the world and anchor to `visible()`:

```rust
# use keel_app::{Camera2d, Color, Draw};
# fn hud(d: &mut Draw<'_>, player: [f32; 2], score: u32) {
d.camera(Camera2d::new(player, [320.0, 180.0])); // the world follows the player
// … draw the world …
d.fit([320.0, 180.0]); // the HUD stays put
let (min, max) = d.visible();
let width = d.text_size(score, 8.0)[0];
d.text([max[0] - width - 4.0, min[1] + 4.0], score, 8.0, Color::WHITE); // top right
# }
```

### Text

- `text` is anything printable: `"GAME OVER"`, a number (`world.score`), or `format_args!("HP {}/{}", hp, max)`, which does not allocate.
- The built-in 5×8 pixel font covers printable ASCII. Every other character shows as `�`. `\n` starts a new line; there is no wrapping.
- Each character is `height * 5 / 8` wide; lines are `height` tall. Text is sharpest when `height` is a multiple of 8 window pixels after the camera: 8 with `fit([320.0, 180.0])` in a 1280×720 window is 32 pixels.

## Sprites, sheets and animation

```rust
# use keel_app::{Setup, Simulation, Tick};
# pub struct World { pub player: [f32; 2], pub running: bool, pub facing_left: bool }
# impl Simulation for World {
#     fn new(_: &mut Setup<'_>) -> Self { Self { player: [0.0; 2], running: true, facing_left: false } }
#     fn step(&mut self, _: &mut Tick<'_>) {}
# }
use keel_app::{Context, Draw, Filter, Frame, Game, Image, Sprite, TextureId, frame_at};

pub struct View {
    sheet: TextureId, // 16×16 frames side by side: 4 idle, then 4 running
}

impl Game for View {
    type Sim = World;

    fn new(ctx: &mut Context<'_>, _: &World) -> Self {
        // In a game: ctx.add_png(include_bytes!("../assets/hero.png"), Filter::Nearest)
        let image = Image::from_rgba8(128, 16, vec![255; 128 * 16 * 4]);
        let sheet = ctx.add_texture(&image, Filter::Nearest).expect("hero sheet");
        View { sheet }
    }

    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, World>) {
        let world = frame.sim;
        d.fit([320.0, 180.0]);
        // 10 ticks per frame (6 fps at 60 ticks per second), 4 frames, looping.
        let first = if world.running { 4 } else { 0 };
        let index = first + frame_at(frame.tick, 10, 4);
        d.sprite(
            Sprite::new(self.sheet, world.player, [16.0, 16.0])
                .with_pivot([0.5, 1.0]) // position is the bottom centre
                .with_region(index * 16, 0, 16, 16)
                .flip_x(world.facing_left),
        );
    }
}
```

- `ctx.add_png(bytes, filter)` and `ctx.add_texture(&image, filter)` upload an image in `Game::new` and return a `TextureId`. Use `Filter::Nearest` for pixel art and `Filter::Linear` for smooth images. Images up to 2048×2048 load everywhere.
- `Sprite::new(texture, position, size)` draws the whole texture with its top left corner at `position`. Change it with:
  - `.with_region(x, y, width, height)`: a pixel area of the texture, e.g. one frame of a sheet;
  - `.flip_x(bool)`, `.flip_y(bool)`: mirroring (they set it, they don't toggle);
  - `.with_pivot([px, py])`: the point placed at `position` and rotated around, as a fraction of the size;
  - `.with_rotation(radians)`: positive turns clockwise;
  - `.with_color(color)`: multiplies the texture.
- `frame_at(ticks, ticks_per_frame, count)` is the frame to show `ticks` ticks after an animation started, looping: `0` for ticks `0..ticks_per_frame`, then `1`, … For an animation that starts at an event, pass `frame.tick - started_at`. `ticks_per_frame` 0 counts as 1; `count` 0 gives 0.
- Sprites with the same texture drawn one after another share one draw call; rectangles and text share another.

## Colours

`Color::from_srgb8(r, g, b, a)` takes 0–255 values as shown in image editors; `#FF893D` is `from_srgb8(0xFF, 0x89, 0x3D, 255)`. `Color::WHITE`, `BLACK` and `TRANSPARENT` are constants. `Color::rgb` and `rgba` take linear `0.0..=1.0` values, which differ from editor values except at 0 and 1.

## Advanced: custom rendering

For a wgpu pipeline of your own, implement `Game::prepare(&mut self, ctx, frame)` to upload (outside the render pass) and `Game::render(&mut self, pass)` to draw on top of what `draw` drew. `ctx.gpu()` and `ctx.surface_format()` give the device and the format to target. `render` may run twice for a captured frame, so it must only draw. The lower-level `SpriteBatch` stretches a `Camera2d` viewport to the target instead of keeping its aspect ratio. See the [triangle example](../crates/keel-app/examples/triangle.rs).
