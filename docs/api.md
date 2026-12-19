# Keel game API

What a game uses, for Keel at this revision. Every Rust block below is compiled and run as a test of `keel-app` (`cargo test -p keel-app --doc`), so it matches the code. Read this instead of the engine source; everything is imported from `keel_app`.

A game has two parts:

- a [`Simulation`](#simulation) in `src/sim.rs`: state and rules in fixed ticks, with no window, GPU or clock, so it runs headless in tests and scenarios;
- a [`Game`](#game) in `src/view.rs`: reads the simulation once per displayed frame, draws it with [`Draw`](#draw) and maps keys to actions. It changes no game state.

## Simulation

<!-- docs: simulation sim tick setup settings setting_checked balance rng inspector inspect -->

Implement `Simulation::new(setup)`, `step(&mut self, tick)` and `inspect(&self, s)`. Declare `ACTIONS` and `SETTINGS`; use `tick.input`, `tick.dt32()` and `tick.rng` in `step`.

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
        let speed = setup.setting_checked("SPEED", 60.0_f32, "finite positive speed", |v| {
            v.is_finite() && *v > 0.0
        });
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

- `setup.setting(name, default)` parses a declared `SETTINGS` value; `setting_checked` also checks a predicate. Native `--balance game.balance` loads `SPEED=90` and [watches edits during live play](../README.md#tune-balance-without-rebuilding). Use a scenario to check new values without rebuilding.
- `Tick`: `index` (from 0), `dt` and `dt32()` (seconds per tick), `time()`, `input`, `rng`, and `play(name)` for a [sound](#sound).
- `tick.input`: `held(a)`, `pressed(a)` and `released(a)` (this tick only), `axis(negative, positive)` (-1, 0 or 1). Unknown action names panic; declare them in `ACTIONS`. Mouse and touch: see [Pointers](#pointers-mouse-and-touch).
- `tick.rng` (seeded, the only randomness allowed): `next_f32()` in `0..1`, `range_f32(lo, hi)`, `below(n)`, `chance(p)`, `next_u32()`, `next_u64()`.
- `Inspector`: `field(name, value)` for numbers, bools and strings, `group(name, |s| …)`, `list(name, items, |s, item| …)` (`enemy.0.x`, …).

<!-- docs: input actions axis held pressed released -->

Declare action names in `Simulation::ACTIONS` and map keys in `Game::BINDINGS`. `tick.input.held(name)` stays true while down; `pressed(name)` and `released(name)` report edges. `axis(negative, positive)` combines opposite directions.

```rust
# use keel_app::Tick;
# fn control(tick: &Tick<'_>, x: &mut f32, shots: &mut u32) {
*x += tick.input.axis("left", "right") * 90.0 * tick.dt32();
if tick.input.pressed("fire") {
    *shots += 1;
}
# }
```

<!-- docs: session simconfig schedule test tests state edge -->

Test with a `Session`: input at exact ticks, no window or GPU. `session.schedule(tick, action, edge)?` queues input; `session.run(ticks)` advances time; `session.state().get(name)` reads an inspected field.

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

## Replays

<!-- docs: replay replays record checkpoints without_checkpoints -->

`Session::replay()` records the inputs and checkpoints. `Replay::run` checks them against the current simulation. For an intentional input edit, call `without_checkpoints()` first; don't discard checks when investigating divergence.

```rust
# use keel_app::{Inspector, Setup, Simulation, Tick};
# struct World(u64);
# impl Simulation for World {
#     const ACTIONS: &'static [&'static str] = &["right"];
#     fn new(_: &mut Setup<'_>) -> Self { Self(0) }
#     fn step(&mut self, t: &mut Tick<'_>) { if t.input.held("right") { self.0 += 1 } }
#     fn inspect(&self, s: &mut Inspector<'_>) { s.field("x", self.0) }
# }
use keel_app::{Replay, Session, SimConfig};

let mut session = Session::<World>::new(SimConfig::new(7)).unwrap();
session.press("right").unwrap();
session.run(120);
let text = session.replay().to_string();
let replay: Replay = text.parse().unwrap();
let again = replay.run::<World>().unwrap();
assert_eq!(again.state(), session.state());
```

## Scenarios

<!-- docs: scenario scenarios expect -->

Save the example as `scenarios/walk.scenario` in a `keel new` game. Run `cargo run -q -- --scenario scenarios/walk.scenario`. Start with `keel-scenario 1`; optional `seed N` fixes randomness and `ticks N` sets the run length. `0 +right` presses before the first step; `120 -right` releases after 120 steps. `expect TICKS FIELD OP VALUE` reads state before that tick's input (0 = initial, `end` = final). Check every tick in `A..=B` (inclusive) or `A..B` (excludes B). Use `= != < <= > >=` with numbers, booleans or quoted strings. Append `within T` for absolute tolerance on numeric `=` or `!=`. `--fields '*'` shows final state; add `--fields score --at 0,75,76,150` to the scenario command for selected ticks in `scenario.samples`. With `ticks N`, input must precede N; state includes N.

```text
keel-scenario 1
# Walk right into the coin, then on to the wall.
seed 1
ticks 150
0 +right
120 -right
expect 60 player.x = 200
expect 0..=75 score = 0
expect 76 score = 1
expect end player.x = 314
```

To inspect the transition without editing the file, run `cargo run -q -- --scenario scenarios/walk.scenario --fields player.x,score --at 0,75,76,149,150`. The report keeps final `state` and adds `scenario.samples` in ascending tick order (up to 64 requested ticks, duplicates merged). With `--fields score` the tick 76 entry is `{"tick":76,"state":{"score":1}}`. Without `--at`, `--fields` only shows final state. `keel inspect REPORT` reads a successful report's final state offline; it cannot replay intermediate ticks. `keel docs scenario` explains the format without running the game.

`ticks 150` runs inputs 0 through 149 and exposes states 0 through 150. Input `150 -right` would fail with E303; use at least `ticks 151` if intentional. A failed expectation still returns E402 (exit 1) with the observed value and first failing tick. Query nearby ticks to investigate, keeping the late `expect end` check.

## Scenes, prefabs and content references

<!-- docs: scene scenes prefab prefabs waves content -->

Use an enum for scenes and typed Rust data for prefabs. Replace the run on restart; keep it intact on pause. See `crates/keel-app/examples/waves` for the complete game loop.

```rust
struct Prefab { name: &'static str, hp: u32 }
const BAT: Prefab = Prefab { name: "bat", hp: 2 };
struct Run { enemy: &'static Prefab, hp: u32 }
enum Scene { Arena(Run), Paused(Run) }
let arena = Scene::Arena(Run { enemy: &BAT, hp: BAT.hp });
let Scene::Arena(mut run) = arena else { unreachable!() };
run.hp -= 1;
let paused = Scene::Paused(run);
let Scene::Paused(saved) = paused else { unreachable!() };
assert_eq!((saved.enemy.name, saved.hp), ("bat", 1));
```

Run the [wave preview](../crates/keel-app/examples/waves/main.rs) with `cargo run -p keel-app --example waves`. Enter or a tap starts, pauses or resumes; R restarts. This exercises Last Ember's five-minute spawn schedule without combat.

- Keep a `Scene` enum and a replaceable `Run` in one simulation. Handle transitions on `pressed`, then advance only the arena. Use a run-local tick counter: `tick.index` keeps increasing during pause and across restarts. Keep the final run for the results screen. Restart replaces the run, not the session, input history or RNG stream.
- Define immutable prefabs and a schedule in a [Rust data module](../crates/keel-app/examples/waves/content.rs). Each wave references prefabs directly (`&[&S, &S, &B]`); a misspelled reference fails compilation. Each spawn copies mutable values like HP and shares immutable attributes like speed. No registry, scene loader or separate file format is required. Changing these tables requires a rebuild; use settings for live tuning.
- Inspect the scene, clock and instances in spawn order. Use unique stable prefab names, never addresses, in state. Bump `Config::content` when changing the tables and update the [scenario](../crates/keel-app/examples/waves.scenario) to match. Replaying an old content revision fails with `E304`.

## Collision and geometry

<!-- docs: collision circle::new rect::new nearest direction overlaps contains keep_inside -->

Points and vectors are `[f32; 2]`. `Circle::new(center, radius).overlaps(&other)` excludes touching; `contains(point)` includes the edge. `Rect::new(position, size).keep_inside(circle)` returns the corrected center. `geom::nearest(from, items, position)` breaks ties by iteration order.

`Circle` and `Rect` do hit tests; `geom` has the rest. Use them in simulation code instead of `f32::hypot`, `sin`, `cos` or `atan2`: those come from the platform's maths library and can differ in the last bit between desktop and browser, which breaks replays. Everything here gives the same bits everywhere.

```rust
use keel_app::{Circle, Rect, geom};

struct Enemy { position: [f32; 2], hp: i32 }

let arena = Rect::new([0.0, 30.0], [480.0, 240.0]);
let mut player = [478.0, 100.0];
let mut enemies = vec![
    Enemy { position: [400.0, 100.0], hp: 10 },
    Enemy { position: [476.0, 22.0], hp: 0 },
];

// Keep the player's 6-unit circle inside the arena.
player = arena.keep_inside(Circle::new(player, 6.0));
assert_eq!(player, [474.0, 100.0]);

// The nearest living enemy; on a tie, the first in the list.
let target = geom::nearest(
    player,
    enemies.iter().enumerate().filter(|(_, e)| e.hp > 0),
    |(_, e)| e.position,
);
let (index, enemy) = target.unwrap();
assert_eq!(index, 0);

// A fireball 3 units across flies at it, 220 units per second.
let velocity = geom::direction(player, enemy.position).map(|v| v * 220.0);
assert_eq!(velocity, [-220.0, 0.0]);

// Hit: overlapping circles (touching does not count).
let fireball = Circle::new([407.0, 100.0], 3.0);
if let Some(hit) = enemies.iter_mut().find(|e| Circle::new(e.position, 5.0).overlaps(&fireball)) {
    hit.hp -= 10;
}
assert_eq!(enemies[0].hp, 0);

// Pickup within 18 units, edge included.
assert!(Circle::new(player, 18.0).contains([474.0, 118.0]));
```

- `Circle::new(center, radius)`: `overlaps(&other)` (distance less than the sum of the radii), `contains(point)` (edge included).
- `Rect::new(position, size)`, `position` the top left corner like `Draw::rect`: `contains(point)` (top and left edges included, so neighbouring rectangles never share a point), `keep_inside(circle)` (the circle's centre moved inside), `center()`, `max()`.
- `geom::nearest(from, items, |item| position)`: the nearest item, the first on a tie. Keep lists in spawn order to break ties by spawn order; `enumerate()` first to get the index back.

<!-- docs: geometry geom normalize rotate sin_cos clamp_length move_towards distance distance_squared length -->

Use `geom::normalize(v)` for input, `geom::clamp_length(v, max)` for speed limits and `geom::rotate(v, radians)` for clockwise rotation on screen. `geom::move_towards(from, to, step)` stops at the target.

```rust
use keel_app::geom;

let heading = geom::normalize([3.0, 4.0]);
assert_eq!(heading, [0.6, 0.8]);
assert_eq!(geom::move_towards([0.0, 0.0], [2.0, 0.0], 3.0), [2.0, 0.0]);
```

- `geom::length(v)`, `distance(a, b)`, `distance_squared(a, b)`, `normalize(v)` (`[0, 0]` stays), `direction(from, to)` (a unit vector), `clamp_length(v, max)` (diagonal input at most 1), `move_towards(from, to, step)` (a chaser that stops on its target).
- `geom::rotate(v, radians)` (clockwise on screen, e.g. a fan of shots `12f32.to_radians()` apart) and `geom::sin_cos(radians)`.

## Pointers: mouse and touch

<!-- docs: pointer pointers pointer_area pressed_in mouse touch button -->

Read `tick.input.pointers()` for drags and `tick.input.pressed_in(rect)` for taps. Set `Game::POINTER_AREA` to the world size passed to `d.fit` to enable both.

The mouse (while its left button is down) and each finger are pointers, numbered from 0, at most `MAX_POINTERS` (4) at once. The simulation gets them in its own units: the `Game` declares `const POINTER_AREA: Option<[f32; 2]> = Some([480.0, 270.0]);` and the window maps its pixels the way `d.fit([480.0, 270.0])` draws, bars included, on any screen size and pixel density. Without `POINTER_AREA` the mouse and touches are ignored.

```rust
use keel_app::{Inspector, Rect, Session, Setup, SimConfig, Simulation, Tick, geom};

const PAUSE: Rect = Rect { position: [440.0, 0.0], size: [40.0, 30.0] };

pub struct World { pub player: [f32; 2], pub paused: bool }

impl Simulation for World {
    fn new(_: &mut Setup<'_>) -> Self {
        Self { player: [240.0, 150.0], paused: false }
    }

    fn step(&mut self, tick: &mut Tick<'_>) {
        // A button: only a new press inside counts, not a finger sliding in.
        if tick.input.pressed_in(PAUSE) {
            self.paused = !self.paused;
        }
        if self.paused {
            return;
        }
        // A floating joystick: drag from where the finger went down in the
        // left half; 24 units of drag is full speed.
        if let Some(p) = tick.input.pointers().find(|p| p.held && p.start[0] < 240.0) {
            let drag = [p.position[0] - p.start[0], p.position[1] - p.start[1]];
            let stick = geom::clamp_length(drag.map(|v| v / 24.0), 1.0);
            for (x, v) in self.player.iter_mut().zip(stick) {
                *x += v * 60.0 * tick.dt32();
            }
        }
    }

    fn inspect(&self, s: &mut Inspector<'_>) {
        s.group("player", |s| s.field("x", self.player[0]));
        s.field("paused", self.paused);
    }
}

let mut session = Session::<World>::new(SimConfig::new(0)).unwrap();
session.pointer_down(0, [100.0, 200.0]).unwrap(); // at the next tick
session.run(1);
session.pointer_move(0, [112.0, 200.0]).unwrap(); // half a stick right
session.run(60);
assert_eq!(session.sim().player[0], 270.0);
session.pointer_down(1, [450.0, 10.0]).unwrap(); // a second finger taps pause
session.pointer_up(1).unwrap();
session.run(1);
assert!(session.sim().paused);
```

- `tick.input.pointers()`: the pointers held this tick or released at its start, by `id`. Each `Pointer` has `id`, `position` (this tick), `start` (where it went down), `held`, `pressed` and `released` (this tick only). `tick.input.pointer(id)` gives one.
- `tick.input.pressed_in(rect)`: a pointer went down inside `rect` this tick; use it for buttons and cards. A tap (down and up within one tick) is pressed and released but never held.
- Positions outside `0..area` are in the bars beside the area. They are rounded to 1/100 of a unit.
- `Session`: `pointer_down(id, position)`, `pointer_move(id, position)`, `pointer_up(id)` at the next tick, or `schedule_pointer(tick, id, PointerEvent::Down(position))`. An `id` of 4 or more, or a position that is not finite, is `E211`.
- In replays and scenarios: `60 +pointer@100,200` goes down, `61 pointer@112,200` moves, `90 -pointer` goes up where it last was; `pointer1` … `pointer3` are other fingers (`120 +pointer1@450,10 -pointer1` is a tap). `Scenario::tap_at(tick, position)` in code.
- Losing window focus lifts every pointer, as it releases every action.

## Game

<!-- docs: game view bindings keycode frame context check_game -->

Implement `Game` with `type Sim`, `BINDINGS`, `new(ctx, sim)` and `draw(&mut self, d, frame)`. Load assets in `new`; read `frame.sim` in `draw`. Test loading with `keel_app::check_game::<View>()`.

```rust,no_run
# use keel_app::{Setup, Simulation, Tick};
# pub struct World { pub player: [f32; 2], pub previous: [f32; 2], pub lives: u32 }
# impl Simulation for World {
#     const ACTIONS: &'static [&'static str] = &["left", "right"];
#     fn new(_: &mut Setup<'_>) -> Self { Self { player: [20.0; 2], previous: [20.0; 2], lives: 3 } }
#     fn step(&mut self, _: &mut Tick<'_>) {}
# }
use keel_app::{Color, Context, Diagnostic, Draw, Frame, Game, KeyCode};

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

    // Mouse and touch arrive in FIELD units (see Pointers).
    const POINTER_AREA: Option<[f32; 2]> = Some(FIELD);

    // Once, when the window exists: load images and sprite sheets here.
    // An error fails the run at start with its code.
    fn new(_: &mut Context<'_>, _: &World) -> Result<Self, Diagnostic> {
        Ok(View)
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

`Frame`: `sim`, `tick` (ticks run so far), `alpha` (real time between the last tick and the next, `0..1`) and `lerp(previous, current)`, which uses `alpha` for smooth motion at any frame rate. `ms()` is simulation time in whole milliseconds and `ms_since(tick)` the milliseconds since a tick, for [animation](#sprite-sheets-and-animation). `draw` runs once per displayed frame and must only draw: derive animation from simulation time, not from a counter in the view.

Check that the view loads (images, sprite sheets, clip names, key bindings) without a window or GPU with a test; `keel new` projects have it in `src/view.rs`:

```rust,ignore
#[test]
fn view_loads() {
    keel_app::check_game::<View>().unwrap(); // Game::new with seed 0, no GPU
}
```

## Draw

| Call | Does |
| --- | --- |
| `d.clear(color)` | Sets the frame's background colour (default black). It is the colour the frame starts with, so it never erases what was drawn; the last call wins. |
| `d.fit(area)` | Shows the world from `[0, 0]` to `area`, centred and as large as fits, for what is drawn after it. |
| `d.camera(Camera2d::new(center, viewport))` | Shows `viewport / zoom` world units around `center` (set `camera.zoom` to zoom). Same rule as `fit`. |
| `d.visible()` | The window's corners in world units with the current camera, `(top_left, bottom_right)`. |
| `d.rect(position, size, color)` | A solid rectangle; `position` is its top left corner. |
| `d.circle(center, radius, color)` | A solid circle. |
| `d.ring(center, radius, width, color)` | A circle outline `width` thick, drawn inwards from `radius`; a `width` of `radius` or more is a solid circle. |
| `d.sprite(sprite)` | A textured quad; see [Sprite sheets](#sprite-sheets-and-animation) and [Images](#images). |
| `d.text(position, text, height, color)` | Text with its top left corner at `position`; returns the size it covers, `[width, height]`. |
| `d.text_size(text, height)` | That size, without drawing. |

Later calls draw on top. Units are world units: `y` points down and `[0, 0]` is the top left of the area. Circle and ring edges are smoothed over one window pixel, so keep a ring at least a window pixel wide; nothing is drawn for a radius or width of 0 or less. Rectangles, circles and text share one draw call.

<!-- docs: draw clear rect circle ring color colour from_srgb8 -->

`d.clear(color)`, `d.rect(top_left, size, color)`, `d.circle(center, radius, color)` and `d.ring(center, radius, width, color)` draw in order. Rings extend inward. Use `Color::from_srgb8(r, g, b, a)` with channels from 0 to 255.

A warning that closes in on a fixed outline reads without colour. Store the tick it started in the simulation and derive the rest from simulation time:

```rust
# use keel_app::{Color, Draw, Frame};
# pub struct World { pub warning: Option<([f32; 2], u64)> }
# fn draw(d: &mut Draw<'_>, frame: &Frame<'_, World>) {
if let Some((center, marked)) = frame.sim.warning {
    let t = (frame.ms_since(marked) as f32 / 1000.0).min(1.0); // 0 → 1 over a second
    let red = Color::from_srgb8(0xFF, 0x50, 0x64, 255);
    d.circle(center, 28.0, Color { a: 0.15, ..red }); // faint fill
    d.ring(center, 28.0, 1.0, red); // where it strikes
    d.ring(center, 28.0 + 40.0 * (1.0 - t), 2.0, red); // closes in
}
# }
```

### Cameras and the HUD

<!-- docs: camera cameras camera2d hud fit visible -->

`d.camera(Camera2d::new(center, viewport))` follows the world; `d.fit(area)` switches back for the HUD. `d.visible()` returns world corners. `d.text(pos, text, height, color)` draws from the top left; `d.text_size(text, height)` measures it.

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

### UI bounds

<!-- docs: ui_bounds layout ui -->

Mark peer boxes with `d.ui_bounds(name, top_left, size)` in the current camera. Native headless `--screenshot` checks positive size, viewport containment and overlap in pixels. Touching edges pass. E408 keeps the full PNG. Mark each element once, not both a panel and its children. Unmarked elements, missing draws, transparency and occlusion are not checked.

```rust
# use keel_app::{Color, Draw};
# fn hud(d: &mut Draw<'_>, score: u32) {
d.fit([320.0, 180.0]);
let at = [4.0, 4.0];
let size = d.text(at, score, 8.0, Color::WHITE);
d.ui_bounds("score", at, size);
# }
```

### Text

<!-- docs: text text_size font -->

`d.text(position, text, height, color)` returns the drawn size. `d.text_size(text, height)` measures without drawing. Both take any `Display` value.

```rust
# use keel_app::{Color, Draw};
# fn score_label(d: &mut Draw<'_>, score: u32) {
let [width, _] = d.text_size(score, 8.0);
d.text([160.0 - width / 2.0, 4.0], score, 8.0, Color::WHITE);
# }
```

- `text` is anything printable: `"GAME OVER"`, a number (`world.score`), or `format_args!("HP {}/{}", hp, max)`, which does not allocate.
- The built-in 5×8 pixel font covers printable ASCII. Every other character shows as `�`. `\n` starts a new line; there is no wrapping.
- Each character is `height * 5 / 8` wide; lines are `height` tall. Text is sharpest when `height` is a multiple of 8 window pixels after the camera: 8 with `fit([320.0, 180.0])` in a 1280×720 window is 32 pixels.

## Sprite sheets and animation

<!-- docs: animation ms_since -->

`Frame::ms_since(&self, start: u64) -> u64` counts simulation ms. See `sheet`, `clip`, `flip_x`, [mage](../crates/keel-app/examples/mage.rs).

```rust
# use keel_app::{Clip, Draw, Frame, Simulation};
# fn draw<S: Simulation>(d: &mut Draw<'_>, frame: &Frame<'_, S>, run: &Clip, start_tick: u64, center: [f32; 2], facing_left: bool) {
let elapsed = frame.ms_since(start_tick);
d.sprite(run.sprite(elapsed, center).flip_x(facing_left));
# }
```

Run `cargo run -p keel-app --example mage` from the Keel checkout. Move with the arrow keys or WASD. Turning mirrors the sprite without restarting the run; releasing the keys returns to idle. The next run starts at frame zero. For a headless check, append `-- --scenario crates/keel-app/examples/mage.scenario --fields mage --at 10,11,41,61`.

### Load a sheet

<!-- docs: sheet sheets add_sheet aseprite -->

`Context::add_sheet(&mut self, file: SheetFile) -> Result<Sheet, Diagnostic>` loads a PNG and Aseprite JSON in `Game::new`. Use `sheet!("mage")` for `assets/sprites`. See `clip`.

```rust
# use keel_app::{Context, Diagnostic, sheet};
# fn load(ctx: &mut Context<'_>) -> Result<(), Diagnostic> {
let mage = ctx.add_sheet(sheet!("mage", "examples/assets/sprites"))?;
# Ok(())
# }
```

### Select a clip

<!-- docs: clip sheet::clip clip::sprite clip.sprite -->

`Sheet::clip(&self, name: &str) -> Result<Clip, Diagnostic>` looks up a tag once. `Clip::sprite(&self, ms: u64, position: [f32; 2]) -> Sprite` centres the frame. See `animation`.

```rust
# use keel_app::{Diagnostic, Sheet};
# fn sample(mage: &Sheet) -> Result<(), Diagnostic> {
let run = mage.clip("run")?;
let first = run.sprite(0, [80.0, 45.0]);
# Ok(())
# }
```

### Complete animated view

A sprite sheet is two files in `assets/sprites/`: `mage.png` and `mage.json`, exported together from Aseprite as **JSON Array** with tags (see [asset-pipeline.md](asset-pipeline.md); any tool that writes the same fields works). Each frame has a pixel rectangle and a duration in milliseconds; each tag is a named clip of consecutive frames, played forward and looped.

```rust
# use keel_app::{Setup, Simulation, Tick};
# pub struct World { pub player: [f32; 2], pub running_since: Option<u64>, pub facing_left: bool }
# impl Simulation for World {
#     fn new(_: &mut Setup<'_>) -> Self { Self { player: [0.0; 2], running_since: None, facing_left: false } }
#     fn step(&mut self, _: &mut Tick<'_>) {}
# }
use keel_app::{Clip, Context, Diagnostic, Draw, Frame, Game, sheet};

pub struct View {
    idle: Clip,
    run: Clip,
}

impl Game for View {
    type Sim = World;

    fn new(ctx: &mut Context<'_>, _: &World) -> Result<Self, Diagnostic> {
        // In a game: ctx.add_sheet(sheet!("mage"))?, from assets/sprites/mage.png and mage.json.
        let mage = ctx.add_sheet(sheet!("mage", "examples/assets/sprites"))?;
        Ok(View {
            idle: mage.clip("idle")?,
            run: mage.clip("run")?,
        })
    }

    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, World>) {
        let world = frame.sim;
        d.fit([160.0, 90.0]);
        let sprite = match world.running_since {
            // From the run's first frame at the tick running started.
            Some(tick) => self.run.sprite(frame.ms_since(tick), world.player),
            None => self.idle.sprite(frame.ms(), world.player),
        };
        d.sprite(sprite.flip_x(world.facing_left)); // drawn facing right
    }
}
```

- `sheet!("mage")` embeds `assets/sprites/mage.png` and `mage.json` from the package (a missing file is a compile error); `sheet!("mage", "dir")` takes another directory. The name is the file stem.
- `ctx.add_sheet(file)?` checks both files and uploads the image (`Filter::Nearest`). Bad metadata fails with `E311`, naming the file, line and field: a rectangle outside the image, a zero duration, a tag range past the last frame, … Sheets up to 2048×2048 load everywhere.
- `sheet.clip("run")?` looks a clip up by its tag name. Do it in `new`: an unknown name fails the run at start with `E210`, the closest name and the list of clips. Also `sheet.name()`, `sheet.sprite(index, position)` for one frame by index, `sheet.data()` for frames and clips.
- `clip.sprite(ms, position)` is the frame showing `ms` milliseconds into the clip, **centred** on `position`, one world unit per pixel. It is a `Sprite`, so `.flip_x(facing_left)` mirrors it in place, `.with_pivot([0.5, 1.0])` puts the bottom centre at `position`, and `.with_color` tints it.
- Pass simulation time: `frame.ms()` (since the start) for a loop that never restarts, `frame.ms_since(tick)` to start a clip at an event. Store the tick in the simulation (`tick.index`); the view keeps no clocks. Drawing the same tick twice shows the same frame.
- `clip.frame_at(ms)` is the index within the clip (from 0), `clip.sheet_frame_at(ms)` within the sheet, `clip.duration_ms()` one loop, `clip.len()` the frames.
- Art timing is for drawing only; game rules never depend on it.

### Images

<!-- docs: sprite sprites sprite::new -->

`Sprite::new(texture: TextureId, position: [f32; 2], size: [f32; 2]) -> Sprite` uses the top left by default. See `image`, `flip_x`, `clip`.

```rust
# use keel_app::{Draw, Sprite, TextureId};
# fn draw(d: &mut Draw<'_>, texture: TextureId) {
d.sprite(Sprite::new(texture, [8.0, 4.0], [16.0, 16.0]));
# }
```

### Mirror a sprite

<!-- docs: flip_x -->

`Sprite::flip_x(self, mirrored: bool) -> Self` sets horizontal mirroring, not a toggle. See `sprite`, `animation`.

```rust
# use keel_app::{Draw, Sprite};
# fn draw(d: &mut Draw<'_>, sprite: Sprite, facing_left: bool) {
d.sprite(sprite.flip_x(facing_left));
# }
```

### Load and draw an image

<!-- docs: image images png add_png add_texture texture frame_at with_region -->

Load `ctx.add_png(bytes, Filter::Nearest)?` in `Game::new`. Draw `d.sprite(Sprite::new(texture, top_left, size))`. Use `with_region` for a source rectangle in pixels and `flip_x(true)` to mirror it.

```rust
# use keel_app::{Setup, Simulation, Tick};
# pub struct World { pub player: [f32; 2] }
# impl Simulation for World {
#     fn new(_: &mut Setup<'_>) -> Self { Self { player: [0.0; 2] } }
#     fn step(&mut self, _: &mut Tick<'_>) {}
# }
use keel_app::{Context, Diagnostic, Draw, Filter, Frame, Game, Image, Sprite, TextureId, frame_at};

pub struct View {
    sheet: TextureId, // 16×16 frames side by side: 4 idle, then 4 running
}

impl Game for View {
    type Sim = World;

    fn new(ctx: &mut Context<'_>, _: &World) -> Result<Self, Diagnostic> {
        // In a game: ctx.add_png(include_bytes!("../assets/hero.png"), Filter::Nearest)?
        let image = Image::from_rgba8(128, 16, vec![255; 128 * 16 * 4]);
        let sheet = ctx.add_texture(&image, Filter::Nearest)?;
        Ok(View { sheet })
    }

    fn draw(&mut self, d: &mut Draw<'_>, frame: &Frame<'_, World>) {
        d.fit([320.0, 180.0]);
        // 10 ticks per frame, 4 frames, looping.
        let index = 4 + frame_at(frame.tick, 10, 4);
        d.sprite(
            Sprite::new(self.sheet, frame.sim.player, [16.0, 16.0])
                .with_pivot([0.5, 1.0]) // position is the bottom centre
                .with_region(index * 16, 0, 16, 16),
        );
    }
}
```

- `ctx.add_png(bytes, filter)?` and `ctx.add_texture(&image, filter)?` upload an image in `Game::new` and return a `TextureId`. Use `Filter::Nearest` for pixel art and `Filter::Linear` for smooth images. Images up to 2048×2048 load everywhere. A PNG that does not decode is `E311`.
- `Sprite::new(texture, position, size)` draws the whole texture with its top left corner at `position`. Change it with:
  - `.with_region(x, y, width, height)`: a pixel area of the texture, e.g. one frame of a sheet;
  - `.flip_x(bool)`, `.flip_y(bool)`: mirroring (they set it, they don't toggle);
  - `.with_pivot([px, py])`: the point placed at `position` and rotated around, as a fraction of the size;
  - `.with_rotation(radians)`: positive turns clockwise;
  - `.with_color(color)`: multiplies the texture.
- `frame_at(ticks, ticks_per_frame, count)` is the frame to show `ticks` ticks after an animation started, looping, for frames of equal length without a JSON file. `ticks_per_frame` 0 counts as 1; `count` 0 gives 0.
- Sprites with the same texture drawn one after another share one draw call; rectangles and text share another.

## Sound

<!-- docs: sound sounds audio play add_sound wav played -->

Declare `Simulation::SOUNDS`, load each file with `ctx.add_sound(sound!("hit").volume(0.4))?`, then call `tick.play("hit")`. Check counts with `session.played("hit")` or `expect 120 @sound.hit = 1`.

The simulation plays sounds by name; the view loads one WAV file per name. Plays are events, not state: they never change checkpoints, and the session counts them, so tests check sounds without speakers.

```rust
use keel_app::{Context, Diagnostic, Draw, Frame, Game, Setup, Simulation, Tick, sound};

pub struct World { hp: i32 }

impl Simulation for World {
    const SOUNDS: &'static [&'static str] = &["mark", "hit"];

    fn new(_: &mut Setup<'_>) -> Self { Self { hp: 100 } }

    fn step(&mut self, tick: &mut Tick<'_>) {
        if tick.index == 59 {
            tick.play("mark"); // each call plays it once, on top of what is playing
        }
        if tick.index == 119 {
            self.hp -= 25;
            tick.play("hit");
        }
    }
}

pub struct View;

impl Game for View {
    type Sim = World;

    fn new(ctx: &mut Context<'_>, _: &World) -> Result<Self, Diagnostic> {
        // In a game: sound!("mark"), from assets/sounds/mark.wav.
        ctx.add_sound(sound!("mark", "examples/assets/sounds").volume(0.4))?; // repeats: quieter
        ctx.add_sound(sound!("hit", "examples/assets/sounds"))?;
        Ok(View)
    }

    fn draw(&mut self, _: &mut Draw<'_>, _: &Frame<'_, World>) {}
}

# use keel_app::{Session, SimConfig};
# keel_app::check_game::<View>().unwrap();
let mut session = Session::<World>::new(SimConfig::new(0)).unwrap();
session.run(120);
assert_eq!(session.played("hit"), Ok(1)); // plays so far; session.sounds() is the last tick's
```

- Declare every sound in `SOUNDS` (names without whitespace, `@` or `.`). `tick.play("hti")` panics with the closest name, like an unknown action.
- `sound!("hit")` embeds `assets/sounds/hit.wav` (a missing file is a compile error); `sound!("hit", "dir")` takes another directory. `.volume(v)` scales it, 1 as recorded. The file's stem is the name it plays by.
- `ctx.add_sound(file)?` in `Game::new` checks the file. Every declared name needs a file and every file a declared name, or the run fails at start (and `check_game` in `cargo test`) with `E213`. A file Keel cannot play is `E311`; loading a name twice is `E212`.
- Files: uncompressed WAV, 8, 16, 24 or 32-bit PCM or 32-bit float, mono or stereo, 8–192 kHz. sfxr, jsfxr, Audacity and `sox` export it; so does Python's `wave` module.
- Scenarios check counts: `expect 120 @sound.hit = 1` reads how often `hit` played in ticks 0–119. Tests use `session.played(name)` and `session.sounds()`.
- In a window each tick's sounds play as it runs; a replay plays them again. `--mute` keeps the device closed. The JSON report gives `audio` (what played them, or why nothing did, e.g. `off: could not load ALSA …`) and `sounds_played`. Headless runs (`--ticks`, `--scenario`) open no device.
- Output: Linux (ALSA, which PipeWire and PulseAudio also serve) and browsers (Web Audio). Browsers start audio at the player's first key press, click or touch; sounds played before that are skipped. macOS and Windows run silently for now (`audio` says so).

## Colours

`Color::from_srgb8(r, g, b, a)` takes 0–255 values as shown in image editors; `#FF893D` is `from_srgb8(0xFF, 0x89, 0x3D, 255)`. `Color::WHITE`, `BLACK` and `TRANSPARENT` are constants. `Color::rgb` and `rgba` take linear `0.0..=1.0` values, which differ from editor values except at 0 and 1.

## Advanced: custom rendering

For a wgpu pipeline of your own, implement `Game::prepare(&mut self, ctx, frame)` to upload (outside the render pass) and `Game::render(&mut self, pass)` to draw on top of what `draw` drew. `ctx.gpu()` and `ctx.surface_format()` give the device and the format to target. `render` may run twice for a captured frame, so it must only draw. The lower-level `SpriteBatch` stretches a `Camera2d` viewport to the target instead of keeping its aspect ratio. See the [triangle example](../crates/keel-app/examples/triangle.rs).
