<h1 align="center"><img src="docs/keel.svg" alt="Keel" width="100%"></h1>

<p align="center"><strong>An agent-native game engine written in Rust.</strong><br>
Built for autonomous game development, low token usage, and high runtime performance.</p>

<p align="center">
  <a href="#quickstart">Quickstart</a> ·
  <a href="#run-in-a-browser">Web builds</a> ·
  <a href="#performance">Performance</a> ·
  <a href="docs/roadmap.md">Roadmap</a> ·
  <a href="#contributing">Contributing</a>
</p>

## Why Keel?

An agent changes how a sprite is drawn. How does it know the fix worked? With Keel, it can run the game for 60 frames, save the last frame, check pixels against an expectation and read a timing report. Nobody needs to open an editor, click through a scene or close a window.

Keel is designed for agents that **build games**, not for running a language model inside a game. The interface is Rust, files and command-line tools. You can use it from a terminal, a coding agent or CI.

| Design goal | What that means in practice |
| --- | --- |
| Autonomous development | Every change should have a check an agent can run without a human watching. |
| Fewer tokens | Return a short answer first. Make detailed logs and images available when the agent needs them. Count retries and failed attempts, too. |
| Fast games | Keep the simulation independent of the GPU, batch sprites and measure frame times and web download sizes. |

**Early development.** Keel starts with 2D rendering. The runtime, native and browser examples, offscreen rendering and capture tools work today. So do headless simulation ticks, tick-indexed input, plain-text input replays, named state fields, state checkpoints, scenario tests that report the first failing tick, stable error codes, a single `keel verify` command for a project's required checks, `keel bench`, which measures what a fresh agent spends on a task, and `keel new`, which creates a game project that passes its own checks. Next on the [roadmap](docs/roadmap.md#phase-3--minimal-game-authoring-api): a minimal game authoring API. A high-level game API and MCP integration are not available yet.

## Quickstart

Install [Rust with rustup](https://rustup.rs/) and Git. Run these commands from a machine with a supported graphics driver. No editor, model credentials or external game assets are required.

```sh
git clone https://github.com/asugan/keel.git
cd keel
cargo run -q -p keel-render --example offscreen -- target/keel/triangle.png 256
```

This renders a 256 × 256 triangle **without opening a window**, writes `target/keel/triangle.png` and prints one JSON line. Here's a real run:

```json
{"adapter":"NVIDIA GeForce GTX 1060 6GB","backend":"Vulkan","device_type":"DiscreteGpu","width":256,"height":256,"init_ms":116.5,"render_ms":20.1,"path":"target/keel/triangle.png"}
```

Offscreen rendering still needs a graphics adapter. On Linux without a hardware GPU, install Mesa's software Vulkan driver (lavapipe) and prefix the command with `WGPU_ADAPTER_NAME=llvmpipe`.

### Run a game and capture a frame

With a desktop display available, run the self-contained [sprites example](crates/keel-app/examples/sprites.rs):

```sh
cargo run -q -p keel-app --example sprites -- \
  --frames 60 --size 960x540 --screenshot target/keel/sprites.png
```

The window closes automatically. The report includes the adapter, backend, presented frames, simulation ticks, startup time, frame intervals, CPU times and screenshot path. A failed run prints one `error[CODE]: message` line on stderr, adds `"error_code"` and `"error"` to the report and exits with 1 when a check failed, 2 for a bad option, 3 for a bad game or input file and 4 when the environment failed. Codes are stable and listed in [docs/diagnostics.md](docs/diagnostics.md).

**A screenshot records what happened. A test decides whether it was correct.** Run the [sprite tests](crates/keel-render/tests/sprites.rs) to see how Keel verifies rendering without a display:

```sh
cargo test -p keel-render --test sprites
```

Mark peer UI boxes with `Draw::ui_bounds` (`keel docs ui --example`). Native headless screenshots check the marked boxes against the viewport and one another, retaining the full frame on E408. Repeat at desktop and phone `--size` values. This checks declared geometry, not actual visibility.

For a smaller review image add `--review PATH` to a regional comparison. It saves the actual crop unless pixels outside the region differ beyond tolerance, in which case it saves the full actual frame. `outside_differing` counts those pixels and `review.region` gives the area saved. Only the requested region decides E407; omit `--region` to check the entire frame.

To check what changed between two captures, compare them with `keel image compare` (installed with `cargo install --locked --path crates/keel-cli`, see [Start a game](#start-a-game)). Here the `mage` example at ticks 57 and 70:

```sh
cargo run -q -p keel-app --example mage -- --ticks 57 --screenshot target/keel/a.png
cargo run -q -p keel-app --example mage -- --ticks 70 --screenshot target/keel/b.png
keel image compare target/keel/b.png target/keel/a.png --region 400,200,160,140 --diff target/keel/diff.png
```

It reads both PNGs as RGBA8 and fails with `E407` (exit 1) when a pixel in the region differs by more than `--tolerance` on any channel, alpha included. The default tolerance is 1 because GPUs round interpolated pixels differently. The JSON line reports how many pixels differ, the largest difference, the first differing pixel (row by row) with both values and the `bounds` of all of them; here x 426, y 228, 108 × 96 pixels: the sprite. `--region X,Y,W,H` (pixels from the top left) defaults to the whole image. `--diff` writes an image with differing pixels in magenta over a pale grey of the expected image, darkened outside the region. Images of different sizes or a region outside them fail with `E312`.

<details>
<summary><strong>Native runner options</strong></summary>

| Option | Effect |
| --- | --- |
| `--ticks N` | Run exactly N simulation ticks headless (no window, no GPU), print a report and exit. |
| `--control --ticks N` | [Step a live headless session](#stepping-a-development-build) over stdin up to N ticks (native debug builds only). |
| `--seed N` | Seed the simulation's generator. Defaults to 0. |
| `--balance PATH` | Load [balance settings](#tune-balance-without-rebuilding) from a native file. Watch it during live play. |
| `--record PATH` | Write the run's seed, tick rate, settings, content revision, input and state checkpoints to a replay file when it ends, windowed or headless. |
| `--replay PATH` | Play a replay file back headless and check its checkpoints. Add `--frames N` or `--screenshot` to watch it in a window, or `--ticks N` to stop early or continue past the end. Cannot be combined with `--seed`. |
| `--scenario PATH` | Run a scenario file headless and check its expectations. Exits with status 1 if one fails. `--seed N` overrides the scenario's seed. Cannot be combined with `--replay`, `--ticks` or `--frames`. |
| `--compare PATH` | Run a replay or scenario file alongside a headless run (`--ticks`, `--replay` or `--scenario`) and report the first tick where the state differs, with the changed fields. A difference is reported, not an error. |
| `--fields LIST` | Report these state fields after the last tick: comma-separated names or groups, `*` for all. |
| `--frames N` | Exit after N presented frames and keep the window size fixed. This is not a simulation tick count. |
| `--screenshot PATH` | Save the final frame as a PNG. Defaults to 60 frames if no count is given. |
| `--size WxH` | Set the window size in logical pixels. |
| `--timeout SECS` | Fail if the frame or tick limit is not reached in time. Defaults to 30 seconds for `--frames` runs. |
| `--no-vsync` | Request unsynchronized presentation for benchmarks. |
| `--json` | Print the run report. Implied by `--frames` and `--ticks`. |
| `-v`, `--verbose` | Describe the run on stderr (`keel:` lines: what was loaded, failures, GPU, skipped frames) and show wgpu's warnings. `KEEL_LOG=debug` shows more of wgpu's log. |
| `--backend NAMES` | Restrict the graphics backends, e.g. `vulkan`, `metal`, `dx12` or `gl`, subject to platform support. |

For adapter selection, Keel also follows `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` and `WGPU_POWER_PREF`. For an interactive run, omit the frame and screenshot options. Press Esc to exit a native window unless the game binds Esc to an action. During replay, Esc always exits.

</details>

### Stepping a development build

Start one paused simulation and choose the next input after reading each result. No window, network listener or second build is needed. For a scripted example:

```sh
printf 'step 60 +right\nstep 30 -right\n' | cargo run -q -p keel-app --example mover -- \
  --control --ticks 90 --fields box --record target/keel/walk.replay
```

Read one JSON line at a time. A report with `"awaiting_input":true` (first at tick 0) invites one line on stdin. `step N` runs N positive ticks, applying optional scenario inputs like `+right`, `-right` or `+pointer@20,30` before the first step. Held inputs persist. `quit`, EOF, reaching the tick budget or completing 256 commands ends the session. The final standard report has no `awaiting_input`; `--record` and `--screenshot` apply at the end. Invalid commands end the run with a diagnostic.

Use a fresh session, not `--replay`, `--scenario`, `--compare` or `--frames`. Limits: 100,000 total ticks, 1,024 bytes per command including newline, `--timeout` 30 seconds by default (maximum 300, including input waits). Drain stdout while driving the game. Only native builds with debug assertions accept `--control`.

## Run in a browser

The same `Game` implementation runs on a browser canvas. Keel uses WebGPU when available and falls back to WebGL2 by default.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

The CLI version must match `wasm-bindgen` in [Cargo.lock](Cargo.lock). Install [`wasm-opt` from Binaryen](https://github.com/WebAssembly/binaryen/releases) for smaller builds. For unattended runs, install Chrome or set `KEEL_CHROME` to its executable path.

```sh
cargo run -p keel-cli -- web run --example sprites \
  --frames 120 --screenshot target/keel/web.png
```

`web run` builds the game, launches headless Chrome and saves the capture. The JSON report adds page load, WASM initialization and first-frame timings. Browser console messages go to stderr.

<details>
<summary><strong>Build, serve or test a specific backend</strong></summary>

```sh
# Build a static site and print raw, gzip and Brotli sizes.
cargo run -p keel-cli -- web build --example sprites

# Serve it at http://127.0.0.1:8000/ until stopped with Ctrl+C.
cargo run -p keel-cli -- web serve target/keel-web/sprites
```

The output directory contains `index.html`, `game.js` and `game_bg.wasm`. Browser options come from the URL, for example `?frames=60&backend=webgl2`. Game-specific settings read with `keel_app::setting` come from environment variables on desktop and query parameters on the web.

```sh
cargo run -p keel-cli -- web run --example sprites --backend webgpu
cargo run -p keel-cli -- web run --example sprites --backend webgl2 --setting KEEL_SPRITES=100000
cargo run -p keel-cli -- web run --example mover --fields box
```

For a WebGPU-only deployment, add `--no-default-features` to `web build`. This removes the fallback, so check your target browsers first.

</details>

## Start a game

`keel new` creates a game project outside this repository. It depends on this checkout by path and starts from its `Cargo.lock` and `rust-toolchain.toml`, so it builds with the versions Keel is tested with:

```sh
cargo install --locked --path crates/keel-cli    # puts `keel` on PATH
keel new ~/games/coin-game
cd ~/games/coin-game && keel verify
```

The project has one scene, a player that walks into a coin. `src/sim.rs` holds the state and rules, `src/view.rs` draws them, and `scenarios/coin.scenario` checks the score and position at exact ticks. A short `AGENTS.md` lists the commands and rules an agent needs, and `keel.verify` runs fmt, clippy, the tests and the scenario. The first `keel verify` builds the engine, which takes about 1.5 minutes. Like `cargo new`, it runs `git init` unless the project is already inside a git repository or you pass `--no-git`; `"git"` in the output says which. `--name` sets the package name (the directory's name by default) and `--keel PATH` sets another checkout. The dependency is an absolute path, so the project builds only where that checkout exists. `keel new` never writes into a directory that is not empty (`E104`).

## How a Keel game works

A game has two parts. The [`Simulation`](crates/keel-core/src/sim.rs) holds state and rules. It advances in fixed ticks, reads named input actions such as `"left"` or `"jump"`, and uses only the seeded generator it is given. It never touches a window or GPU, so it runs headless in tests. The [`Game`](crates/keel-app/src/lib.rs) draws the simulation once per displayed frame and maps keys to actions. Call `keel_app::launch` from the same entry point on native and web.

Start with [mover](crates/keel-app/examples/mover.rs) for input and interpolation, [mage](crates/keel-app/examples/mage.rs) for an animated sprite sheet exported from Aseprite, [warning](crates/keel-app/examples/warning.rs) for rings and sounds played by the simulation (checked in a scenario with `@sound.hit`), [sprites](crates/keel-app/examples/sprites.rs) for a stress test with cameras, an atlas and text, or [triangle](crates/keel-app/examples/triangle.rs) for a custom wgpu pipeline.

| Item | Responsibility |
| --- | --- |
| `Simulation::ACTIONS`, `SETTINGS` | Declare the input actions and settings the simulation reads. Undeclared names are errors. |
| `Simulation::new`, `step` | Build the initial state from the seed and settings. Advance one tick from that tick's input. |
| `Simulation::inspect` | Register the state fields by name, in a fixed order: everything later ticks depend on. Tests, reports and checkpoints read them. |
| `Game::BINDINGS` | Map physical keys to actions, e.g. `(KeyCode::KeyA, "left")`. |
| `Game::new` | Load textures (`ctx.add_png`). |
| `Game::draw` | Read the simulation (`frame.sim`, `frame.lerp` for interpolation) and draw it: `d.clear`, a camera (`d.fit`), then `d.rect`, `d.sprite` and `d.text`. No GPU code. |
| `Game::prepare`, `render` | Optional, for wgpu pipelines of your own. `render` may run twice for a captured frame, so it must only draw. |

Run `keel context` in a game or a subdirectory. `root` points to the nearest `Cargo.toml` (up to 40 parents); paths are relative to that root. The map shows dependency declarations, `keel.verify` check names and commands, file sizes in lines and roles inferred from `.scenario` and single-line `impl Simulation for` / `impl Game for` declarations. Run `keel verify NAME` to repeat a check. The engine is a dependency, not part of the game map. Use `keel context score` to replace the file lists with `path:line: text` matches. This is an ASCII case-insensitive substring search, not Rust name resolution. It scans Rust, scenario and JS/TS files under `src`, `scenarios` and `tests`, without running Cargo. Dependency lines come from `[...dependencies]` sections in `Cargo.toml`, not the resolved tree. Success JSON stays under 4 KiB: each section has its own budget and `omitted` row count. Rows over 180 bytes end in `…`; narrow the term or open the file for more.

Look up a topic or symbol offline. `keel docs` embeds [docs/api.md](docs/api.md) from the checkout that built the CLI, not the latest online manual. Use the CLI built from your game's Keel checkout. The JSON includes the workspace version and a short summary; `--example` adds a tested Rust snippet (with rustdoc setup hidden) or a complete scenario file for the starter game.

```sh
keel diagnose E402            # meaning, next step and related example
keel diagnose failure.json    # failed run's stdout, or - for stdin
keel docs replay --example    # record and check a session
keel docs                     # list topics
keel docs Draw::ring          # short reference
keel docs camera --example    # camera and HUD
keel docs scenario --example | jq -rj .example > scenarios/walk.scenario
```

```sh
# Exactly 600 ticks (10 simulated seconds) without a window or GPU, then the box's fields:
cargo run -q -p keel-app --example mover -- --ticks 600 --seed 7 --fields box
```

```json
{"schema":1,"seed":7,"tick_hz":60,"content":null,"settings":{},"ticks":600,"inputs":0,"sim_seconds":10.000,"elapsed_ms":0.076,"checkpoint":"e3078d78a0bcbac4","checks":0,"diverged_at":null,"state":{"box.x":159.71283,"box.y":89.30365},"replay":null,"record":null,"error_code":null,"error":null}
```

Add `--screenshot PATH` to `--ticks` or `--scenario` and the game draws the state after the last tick once, offscreen at `--size` pixels, and saves it: no window or display, only a GPU (llvmpipe works). The report gains `"screenshot"` and `"adapter"`. The image matches a window's and a browser's capture of the same state.

`checkpoint` hashes the state after the last tick. A browser build reports the same checkpoint as a native one after the same number of ticks. This was checked with `mover` at 28, 58 and 60 ticks on WebGPU and WebGL2.

In tests, drive a [`Session`](crates/keel-core/src/sim.rs) directly. Schedule input at exact ticks, run and assert on the state, by field or by name. Same seed and same input give identical state ([example](crates/keel-core/tests/session.rs)).

```rust
let mut session = Session::<Mover>::new(SimConfig::new(7))?;
session.schedule(10, "right", Edge::Press)?;
session.schedule(70, "right", Edge::Release)?;
session.run(120);
assert!(session.sim().position[0] > 200.0);
assert_eq!(session.state().get("speed"), Some(&Value::F32(90.0)));
```

### State fields and checkpoints

`Simulation::inspect` lists the state, one named field at a time. `group` and `list` build dotted names such as `player.hp` or `enemy.3.x`:

```rust
fn inspect(&self, s: &mut Inspector<'_>) {
    s.group("box", |s| {
        s.field("x", self.position[0]);
        s.field("y", self.position[1]);
    });
    s.field("speed", self.speed);
}
```

`session.state()` returns the fields in that order (`name=value` lines when printed); `select(&["box"])` keeps a group, and `diff` lists what changed between two states. A [`Checkpoint`](crates/keel-core/src/state.rs) hashes the fields, the generator and the held actions. Leave out what is only kept for drawing; what is left out is not compared. A session takes a checkpoint at tick 0 and then once per simulated second. Each costs about 13 ns per field (9 ms for the 700,000 fields of 100,000 sprites).

Inspect saved game reports without rerunning the game. Capture **all** fields in both reports: a checkpoint hash alone cannot recover their values.

```sh
cargo run -q -p keel-app --example mover -- --ticks 60 --fields '*' > before.json
cargo run -q -p keel-app --example mover -- --ticks 90 --fields '*' > after.json
keel inspect after.json                              # scalars, group field counts and list lengths
keel inspect after.json --fields box.x,box.y         # exact fields or dotted groups
keel inspect after.json --since before.json --fields box
```

Use `-` for the current report on stdin. `changes` maps each changed name to `[before, after]`; `null` means absent from that report, including fields excluded at capture. Lists compare by index. Use the same input history: the CLI checks seed, tick rate, content, settings and tick order, not replay ancestry. Success output is under 4 KiB; `omitted` counts rows that didn't fit. Narrow `--fields` or read the original report for large values.

### Record and replay

Every session records the inputs that changed something. A [`Replay`](crates/keel-core/src/replay.rs) holds the seed, tick rate, settings, content revision, length, those inputs and the checkpoints. Its text form is short enough to read, diff and write by hand. `check` lines are optional, so a hand-written replay can leave them out:

```text
keel-replay 1
seed 7
tick_hz 60
setting KEEL_SPEED 120
ticks 180
# tick, then +action (press) or -action (release); check TICK HASH = state after TICK ticks
check 0 dc64e0544d585401
0 +right
check 60 1eed88570d875f3e
check 120 cb9bfaf4295942ac
120 -right +down
check 180 a1090c6397664d45
```

```sh
# Play it back headless and write it out again (or record a live session with --record):
cargo run -q -p keel-app --example mover -- --replay mover.replay --record again.replay
# Watch it in a window:
cargo run -q -p keel-app --example mover -- --replay mover.replay --frames 300
```

Playback checks each checkpoint it reaches and reports the first mismatch. After moving the release in the replay above from tick 120 to tick 90:

```text
error[E401]: mover.replay: state diverged from the replay at checkpoint 120: one of ticks 60..=119 ran differently (checkpoint 60 matched). If the change is intended, record the replay again: --replay mover.replay --record PATH
```

The run still goes to the end and exits with status 1. Its report has `"checks":2,"diverged_at":120`. In tests, `session.replay()` captures a run and `replay.run::<Mover>()?` plays it back. A mismatch returns `SimError::Diverged`. Use `replay.without_checkpoints()` to play an edited input anyway. Playback gives bit-identical state on the same build and target ([example](crates/keel-core/tests/replay.rs)). Settings come from the replay, not the environment. Set `Config::content` to the revision of your game data. Keel refuses to play a replay recorded with another revision. Browsers cannot read or write replay files yet.

### Scenarios

A [`Scenario`](crates/keel-core/src/scenario.rs) is a replay you write by hand plus `expect` lines that check state fields. Seed, tick rate and length are optional: without them, the seed comes from `--seed` (default 0), the tick rate from the game and the length from the last tick a line names ([example](crates/keel-app/examples/mover.scenario)):

```text
keel-scenario 1
seed 7
ticks 120
0 +right
60 -right +down
90 -down
expect 60 box.x > 240
expect 60..=end box.x = 250 within 5
expect 0..=end box.y >= 8
expect end speed = 90
```

An expectation reads a field after that many ticks, before that tick's input, like a checkpoint. `TICKS` is a tick, `end`, or a range checked at every tick (`A..B` excludes `B`, `A..=B` includes it). Operators are `=`, `!=`, `<`, `<=`, `>` and `>=`. Values are numbers, `true`, `false` or `"strings"`. Numbers are read at the field's precision, and `within T` allows a difference of up to `T`.

```sh
cargo run -q -p keel-app --example mover -- --scenario crates/keel-app/examples/mover.scenario
# Try it across seeds or with other balance values:
cargo run -q -p keel-app --example mover -- --scenario crates/keel-app/examples/mover.scenario --seed 3
KEEL_SPEED=60 cargo run -q -p keel-app --example mover -- --scenario crates/keel-app/examples/mover.scenario
```

The report gains `"scenario":{"path":…,"expects":4,"passed":4,"failed_at":null,"failures":[]}`. A failure names the line, the first failing tick and the value there, and the run exits with status 1. After moving the release of `right` from tick 60 to tick 40 in `edited.scenario`:

```text
error[E402]: edited.scenario:7: expected box.x > 240 at tick 60, got 220.24231 (1 more failed expectation)
```

`--compare` finds where that change starts. It runs the original alongside and stops at the first tick with a different checkpoint. It lists what changed from the compared run to this one: held actions (`@held`), the generator (`@rng`) and fields:

```sh
cargo run -q -p keel-app --example mover -- --scenario edited.scenario --compare walk.scenario
```

```json
"compare":{"path":"walk.scenario","first_difference":{"tick":41,"changes":["@held: \"right\" -> \"down\"","box.x: 221.6027 -> 220.1027","box.y: 89.94431 -> 91.44431"]}}
```

In tests, `scenario.run::<Mover>()?` plays a scenario and returns `SimError::ExpectFailed` with the same message. Build scenarios in code with `Scenario::new(ticks).press(0, "right").expect(60, "box.x > 240")`, or read them with `include_str!(…).parse()`. `session.compare(&mut baseline, ticks)` gives the first [`Difference`](crates/keel-core/src/state.rs) between two sessions ([example](crates/keel-core/tests/scenario.rs)). `--scenario` runs headless only. To watch one, add `--record PATH`, then run `--replay PATH --frames N`.

### Tune balance without rebuilding

```sh
cargo build -p keel-app --example mover
printf 'KEEL_SPEED=90\n' > /tmp/mover.balance
target/debug/examples/mover --balance /tmp/mover.balance --scenario crates/keel-app/examples/mover.scenario
target/debug/examples/mover --balance /tmp/mover.balance --verbose --record /tmp/play.replay
# In another terminal while the window is open:
printf 'KEEL_SPEED=130\n' > /tmp/mover.balance
```

Use one `NAME=VALUE` per line, with names from `Simulation::SETTINGS`. Blank lines and `#` comment lines are ignored. A comment alone resets all overrides. Empty files, duplicates and unknown names are errors. `setup.setting` checks the type; use `setup.setting_checked` for game rules such as finite, non-negative speeds (see `mover.rs`). Edit the file atomically to avoid loading a partial save.

Native runs apply environment settings, then the file, then explicit scenario settings. Headless runs read at startup; `--compare` scenarios also use the file. To compare with old balance, record a baseline first and pass that replay to `--compare`. Replays contain the resolved settings and cannot be overridden with `--balance`.

Live windows poll every 50 ms. Invalid edits report an error once per change and leave play running; invalid startup settings fail the run. A valid edit rebuilds the simulation from tick zero with the same seed and inputs up to the current tick. Positions can jump, and long runs can pause during recomputation. `--verbose` reports the tick and rebuild time. Recordings reproduce the **final** balance for the whole run, not the history of edits.

### Verify a project

`keel verify` runs a project's required checks from one plain-text file, `keel.verify`, found in the current directory or its parents. Each line names a check and the command it runs. Checks run in order from the file's directory, without a shell, so they work the same everywhere. Keel's own [keel.verify](keel.verify), without its comments:

```text
keel-verify 1
fmt: cargo fmt --all --check
clippy: cargo clippy --all-targets -- -D warnings
test: cargo test
wasm-render: cargo clippy -p keel-render --target wasm32-unknown-unknown -- -D warnings
wasm-app: cargo clippy -p keel-app --target wasm32-unknown-unknown --lib --examples -- -D warnings
scenario: cargo run -q -p keel-app --example mover -- --scenario crates/keel-app/examples/mover.scenario
touch: cargo run -q -p keel-app --example mover -- --scenario crates/keel-app/examples/mover-touch.scenario
mage: cargo run -q -p keel-app --example mage -- --scenario crates/keel-app/examples/mage.scenario
warning: cargo run -q -p keel-app --example warning -- --scenario crates/keel-app/examples/warning.scenario
new-project: cargo test -q -p keel-cli --test new -- --ignored
```

```sh
cargo run -q -p keel-cli -- verify          # every check
cargo run -q -p keel-cli -- verify test     # only some, by name
```

Output from each check goes to `target/keel/verify/NAME.log`. If every check passes, stderr is empty and stdout gets one short line:

```json
{"error":null,"error_code":null,"failed":[],"file":"keel.verify","ms":10791.5,"passed":["fmt","clippy","test","wasm-render","wasm-app","scenario","new-project"],"schema":1,"skipped":[]}
```

A failure lists the log lines that explain it, such as compiler errors with their location, panics with their message, failed tests and rustfmt diffs, so the agent rarely needs to open the log:

```text
error[E404]: keel.verify:7: check "test": cargo exited with status 101
```

```json
"failed":[{"check":"test","error_code":"E404","error":"cargo exited with status 101","line":7,"log":"target/keel/verify/test.log","ms":10062.4,"excerpt":["test every_code_is_documented ... FAILED","thread 'every_code_is_documented' panicked at crates/keel-core/tests/diagnostics.rs:21:5:","assertion `left == right` failed: docs/diagnostics.md must list every code in order","…","error: test failed, to rerun pass `-p keel-core --test diagnostics`"]}]
```

A check that prints a Keel report, such as a `--scenario` run, fails with that report's own code and message (`E402` and the scenario line). By default every check runs, so one run shows every failure. The run's exit status comes from the first failure about the project. An environment failure, such as a missing tool (`E507`), sets status 4 only if nothing else failed.

| Line or option | Effect |
| --- | --- |
| `NAME: [KEY=VALUE ...] PROGRAM ARGS...` | A check. Names use letters, digits, `-` and `_`. `'single'` and `"double"` quotes group words. For pipes or globs, write `sh -c '...'`. |
| `timeout SECS` | Time limit for each check, default 600 s. A check that runs longer is stopped with the processes it started (`E505`). |
| `NAME...` | Run only these checks, in file order. |
| `--fail-fast` | Stop after the first failed check. Checks that did not run are listed under `"skipped"`. |
| `--list` | Print the checks without running them. |
| `--file PATH`, `--timeout SECS`, `-v` | Use another file, override `timeout`, or print each check and its time on stderr. |

<details>
<summary><strong>Drawing example</strong></summary>

```rust
// In Game::new:
let hero = ctx.add_png(include_bytes!("../assets/hero.png"), Filter::Nearest)?;

// In Game::draw:
d.fit([320.0, 180.0]); // the whole area, as large as fits
d.sprite(Sprite::new(hero, [100.0, 80.0], [32.0, 32.0])
    .with_pivot([0.5, 0.5])
    .with_rotation(0.3));
d.ring(boss_target, 28.0, 1.0, Color::WHITE); // a circle outline; d.circle fills
d.text([4.0, 4.0], format_args!("SCORE {}", score), 8.0, Color::WHITE);
```

Positive Y points down. A camera keeps the aspect ratio and shows more world where the window has room to spare. Everything is drawn in call order with GPU instancing: consecutive sprites sharing a texture take one draw call, and rectangles, circles and text share one. Keel premultiplies alpha on upload to avoid fringes with linear filtering. See [docs/api.md](docs/api.md).

</details>

## Performance

The `sprites` example moves and rotates textured quads. These are **workload-specific measurements**, not predictions for a complete game.

| Sprites | Native frame time | Browser CPU time · WebGPU | Browser CPU time · WebGL2 |
| ---: | ---: | ---: | ---: |
| 10,000 | ~0.56 ms | ~1.0 ms | ~1.5 ms |
| 100,000 | ~3.6 ms | ~12 ms | ~9.3 ms |

Reference hardware: GTX 1060. Native timings include simulation. Browser measurements are CPU time per frame in headless Chrome at 60 Hz, **not** the interval between presented frames. Reproduce the native workload with:

```sh
KEEL_SPRITES=100000 cargo run --release -p keel-app --example sprites -- --frames 600 --no-vsync
```

| Web build with `wasm-opt` | WASM | Total Brotli download |
| --- | ---: | ---: |
| WebGPU + WebGL2 fallback | 2.1 MB | 712 KB |
| WebGPU only | 430 KB | 181 KB |

### How we'll measure token efficiency

The unit we care about is **tokens per verified feature**. Divide the tokens spent across all attempts, including failures and retries, by the number of tasks that pass independent acceptance tests. Report success rate alongside cost. A shorter interaction that leaves a broken game is not a win.

We haven't established comparative savings yet. The [benchmark plan](docs/agent-native-report.md#5-prove-savings-against-other-engines) describes how we'll compare equivalent tasks across Keel, Defold, Phaser and Godot.

`keel bench run` measures one task: a fresh agent session works in a clean copy of the project without a display, then acceptance checks it never saw decide the result. The trace records the prompt, starting context, tokens, time, every tool call, retries and the outcome ([how it works](bench/README.md)).

```sh
cargo run -q -p keel-cli -- bench run bench/tasks/mover-dt  # cliproxy-openai/gpt-6-luna, xhigh
```

| Task | Runs accepted | Tool calls | Retries | Tokens (cache reads) | Peak context | Time |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [mover-dt](bench/tasks/mover-dt): fix "the box barely moves" | 2 / 2 | 6 | 0 | 39–50 k (85–88%) | ~9.7 k | 23–42 s |

Claude Opus 5.5, medium thinking, through pi 1.10.0 with four tools, hardware GPU hidden. Two runs are an example, not a benchmark. [Traces](bench/results/).

## Contributing

Start with the [roadmap](docs/roadmap.md) for priorities and the [contribution guide](CONTRIBUTING.md) for submission and licensing requirements. Bug reports are most useful with a minimal command, expected result, actual JSON report and, for rendering problems, a capture.

| Crate | Where to work |
| --- | --- |
| [`keel-core`](crates/keel-core) | Simulation interface, headless sessions, input actions, state fields and checkpoints, replays, scenarios, seeded RNG and fixed-step clock. No window, GPU, audio device or OS dependency. |
| [`keel-render`](crates/keel-render) | `wgpu` rendering, WGSL shaders, cameras, sprite batching and PNG readback. |
| [`keel-app`](crates/keel-app) | `winit` window, browser canvas, game loop and run reports. |
| [`keel-cli`](crates/keel-cli) | `keel new` and its [project template](crates/keel-cli/template), web builds, local server, headless Chrome automation, `keel verify`, `keel bench` and `keel image compare`. |

```sh
cargo fmt --all
./dev verify   # cargo run -q -p keel-cli -- verify, with build limits
```

Include a check that fails without your fix. For visual changes, render offscreen and compare pixels with a tolerance: different GPUs can round interpolated colors differently. See [AGENTS.md](AGENTS.md) for software rendering and browser checks.

### Local build size

On systemd Linux, `./dev verify` runs the CLI build and checks in one user service (`keel-dev`) with 3 GiB memory high, 5 GiB maximum, 256 MiB swap and 150% CPU. Only one such service can run at a time. `./dev verify test` runs just the test check. For other builds use `./dev cargo build --example mover`. The service uses the user manager's environment plus the caller's PATH, not arbitrary shell overrides. On non-systemd hosts the script only limits Cargo jobs, test threads and llvmpipe threads to one. Direct Cargo commands do not use this wrapper.

`./dev size` prints UTC time and combined disk use in MiB for `target/debug` and `target/tmp/new-target/debug`. Successful `./dev verify` runs append a sample to `target/keel/cache-size.tsv` and warn at 8 GiB. This is a warning, not a quota; nothing is deleted automatically.

Keel and new games keep file and line information for workspace code in development and tests, but omit dependency debug information. Incremental compilation stays on. Release and web release profiles are unchanged. For a debugger session with local variables, use `CARGO_PROFILE_DEV_DEBUG=2 cargo build` (workspace code only).

Changing profiles does not remove old builds. If you need space, stop builds first and preview a targeted cleanup from the repository root:

```sh
cargo clean --profile dev --dry-run
cargo clean --profile dev --target-dir target/tmp/new-target --dry-run  # generated game tests
```

Remove `--dry-run` only to discard those development builds, including cached tests and examples. The next build is cold. Avoid a bare `cargo clean` if you need the reports, traces or captures under `target/keel/`.

## License

Use Keel under the [MIT License](LICENSE-MIT) **or** the [Apache License 2.0](LICENSE-APACHE), at your option (`MIT OR Apache-2.0`). You can sell a closed-source game without paying Keel royalties or displaying a splash screen. Keep the required license notices when you distribute it.

See [Licensing a game](docs/licensing.md) for a release checklist and [Third-party notices](THIRD_PARTY_NOTICES.md) for dependency review.
