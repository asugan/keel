# Keel roadmap

[Strategy and measurement targets](agent-native-report.md) · [Current usage](../README.md)

**Next milestone (Phase 4):** build [Last Ember](games/last-ember.md) outside the engine workspace using Keel's public API. Keep measuring agent costs with [`keel bench`](../bench/README.md) as the tooling grows.

Checked items describe capabilities present in the reviewed working tree. Unchecked items are proposed work or verification still to record. Phase numbers indicate dependencies, not release dates. Close a phase with reproducible evidence, not a demo that needs someone watching it.

## Phase 1 — Runtime foundation (complete, `7077814`)

- [x] Separate the fixed-step core from GPU and window code.
- [x] Render offscreen, capture PNGs and test pixels with adapter tolerance.
- [x] Run a bounded native window session with a screenshot, timeout and JSON report.
- [x] Add sprite batching, texture handling, Camera2d and a seeded stress example.
- [x] Add web builds, WebGPU with WebGL2 fallback and a headless Chrome runner.
- [x] Report compressed build sizes and page timings.
- [x] Compare native and browser captures and record [startup, size and sprite measurements](agent-native-report.md#1-where-we-stand) for both browser backends.

**Exit:** one example runs unattended on all three paths. Reports identify the actual backend and artifacts; visual checks tolerate normal GPU rounding. Use the [README commands](../README.md) as the starting point.

## Phase 2 — Agent-driven gameplay (complete)

Build the smallest complete loop first: **input → tick → inspect → assert → replay**.

- [x] Define tick-indexed input actions, a seed and a minimal simulation interface independent of rendering. `Simulation`, `Session`, `Actions` and `Rng` in `keel-core`; `Game` draws a `Simulation` and maps keys to actions.
- [x] Add exact tick execution without sleeping or creating a window. Keep presented frames separate. `Session::run`/`run_until` in tests; `--ticks N --seed N` for every game. Windowed runs still count presented frames separately.
- [x] Record and replay inputs with seed, content revision and simulation configuration. `Session::replay`, `Replay::run` and a plain-text replay format in `keel-core`; `--record`/`--replay` for every native game, headless or windowed. Replays of another content revision are refused. Not yet in browsers.
- [x] Register named state fields and compute stable state checkpoints in a defined order. `Simulation::inspect` with `Inspector` (`field`, `group`, `list`); `State` for lookup, selection and diffs; `Checkpoint` hashes fields, generator and held actions. Sessions take one per simulated second; replays carry them as `check` lines, and playback reports the first mismatch with the tick range to examine. `--fields` puts fields in run reports. Native and browser builds give equal checkpoints for `mover`.
- [x] Add a scenario runner with timed actions, assertions and first-divergence reporting. `Scenario` in `keel-core`: a plain-text replay with optional seed, tick rate and length, plus `expect` lines checked at a tick or every tick of a range. Failures name the line, the first failing tick and the value. `Session::compare` steps two runs side by side and reports the first tick and the fields that differ. `--scenario` and `--compare` for every native game, headless. Not yet in browsers.
- [x] Standardize short diagnostics, stable error codes, JSON, verbose logs and exit status. Preserve existing report compatibility. Every failure has a stable [code](diagnostics.md) (`E101`–`E508`) whose category sets the exit status: 1 check failed, 2 usage, 3 bad game or input file, 4 environment. Stderr gets one `error[E402]: path:line: message` line with a suggestion for likely typos; reports keep their fields and gain `"schema":1` and `"error_code"`. Simulation panics in headless runs are caught as `E403` with the tick, and `--record` then writes a replay that reproduces them. `--verbose` adds `keel:` notes and wgpu's warnings.
- [x] Add a `keel verify` entry point for the project's required checks. A plain-text `keel.verify` (found upward from the current directory) lists `NAME: COMMAND` lines, run in order without a shell, each with a timeout that also stops the processes it started. Output goes to per-check logs; stdout gets one short JSON line: passed, failed and skipped checks. A failure carries its code and the log lines that explain it (compiler errors with locations, panics, failed tests, rustfmt diffs); a check that prints a Keel report keeps that report's code. New codes `E308` (bad `keel.verify`) and `E404` (a check failed). Keel's own required checks are in [keel.verify](../keel.verify).
- [x] Capture an initial agent trace: prompt, tool usage, tokens, elapsed time, retries and acceptance result. [`keel bench run TASK`](../bench/README.md) gives a fresh pi session (no extensions, skills or MCP) a task in a clean copy of the project, without a display, then runs acceptance checks the agent never saw and writes `trace.json`: prompt, model, starting context, tokens, time, every tool call, checks and failures, retries, changed files and the result. `keel bench trace` reads any pi session. First task, [mover-dt](../bench/tasks/mover-dt): two runs, both [accepted](../bench/results/), 6 tool calls, no retries, 39–50 k tokens (85–88% cache reads), 23–42 s.

**Exit:** replay the same movement scenario twice and compare checkpoints. Change one input and demonstrate a failing assertion at the expected tick. An agent can reproduce, fix and verify the failure without a GPU or human intervention.

**Met:** `the_same_scenario_twice_gives_equal_checkpoints` and `a_changed_input_fails_at_the_expected_tick` in [scenario tests](../crates/keel-core/tests/scenario.rs). With the hardware GPU hidden (Vulkan limited to lavapipe) and no display, a fresh agent given only "the box barely moves when I hold an arrow key" ran the scenario (`E402` at tick 60), fixed the doubled `dt`, passed `keel verify` and the hidden acceptance checks in both [traced runs](../bench/results/).

## Phase 3 — Minimal game authoring API

- [x] Generate a runnable project with a short `AGENTS.md`, one scene and one passing scenario. `keel new PATH` writes a project from the [template](../crates/keel-cli/template): a player that walks into a coin (`src/sim.rs` state and rules, `src/view.rs` drawing), `scenarios/coin.scenario`, a `Session` test, a 40-line `AGENTS.md` and a `keel.verify` with fmt, clippy, tests and the scenario. It depends on the Keel checkout by path, copies its `Cargo.lock` and `rust-toolchain.toml` and runs `git init` (not inside another repository, nor with `--no-git`). A git dependency for projects built elsewhere, such as CI, is still to do. The `new-project` check builds a fresh project and runs its `keel verify`. The project also builds for the web, where the WebGPU and WebGL2 builds are 731 KB brotli. The [B01 baseline](../bench/RESULTS.md#b01-v1-before-32) on a generated project, before the gameplay API: 3/3 accepted, median 127 k tokens, 9 tool calls, 0 retries, 149 s; every run searched the engine source for a way to draw text (1–2 lookups). [After 3.2](../bench/RESULTS.md#b01-v1-after-32), with the template and API changed together: 3/3 accepted, median 49 k tokens (−61%), 4 tool calls, no engine lookups; every run drew the lives as text. `keel bench` tasks can start from a `keel new` game (`project` file), and `keel bench check` confirms acceptance rejects the starting state and known wrong fixes but passes a reference.
- [x] Expose a small gameplay API over assets, sprites, animation, input and cameras. Hide GPU setup from normal game code. A `Game` is `new` (load textures with `ctx.add_png`) and `draw(d, frame)`; the runner owns the GPU, the sprite batch and the render pass, and `prepare`/`render` remain only for pipelines of a game's own. `Draw` queues `rect`, `sprite` and `text` in call order through `fit`/`camera`, which apply to what is drawn after them, always keep the aspect ratio (the window shows more world instead of stretching) and reset every frame; `visible()` gives the window's corners for a HUD. Text uses a built-in public-domain 5×8 font (printable ASCII, `�` for the rest), takes any `Display` without allocating and is measured by `text_size`. `Sprite::with_region` picks a sheet frame in pixels, `flip_x(bool)` sets mirroring and `frame_at(ticks, ticks_per_frame, count)` derives the frame from the tick. Input stays actions plus `BINDINGS`; named assets and clips come with the next item. [docs/api.md](api.md) is the reference; its examples run as doctests. 18 pixel tests (NVIDIA and llvmpipe), identical WebGPU and WebGL2 captures, +1.1 KB Brotli for `mover` and [1–3% CPU at 100,000 sprites](agent-native-report.md#drawing-api-cost).
- [x] Load named sprite sheets with validated clip references, starting with the [mage export contract](asset-pipeline.md). `sheet!("mage")` embeds `assets/sprites/mage.png` and the Aseprite JSON Array export beside it; `ctx.add_sheet` checks the pair (rectangles, durations, tags, image name and size, the 2048×2048 limit) and `sheet.clip("run")` resolves a tag once, in `Game::new`, which now returns `Result<Self, Diagnostic>`. `clip.sprite(ms, position)` picks the frame from simulation milliseconds (`frame.ms()`, `frame.ms_since(tick)`), centred, so mirroring keeps the anchor. New codes `E210` (unknown clip, with the closest name and the list) and `E311` (bad image or sheet, with file, line and field); `Code` now debugs as `E311`. `check_game::<View>()` runs `Game::new` and checks key bindings without a GPU; `keel new` projects call it in a `view_loads` test, so `cargo test` checks a game's assets. Keel's own JSON reader keeps line numbers and adds no dependency. Tested on a real Aseprite export (the [mage example](../crates/keel-app/examples/mage.rs) and its scenario): every rejection in the contract, `run` timing, and offscreen pixels of every frame in place and mirrored (NVIDIA and llvmpipe); identical WebGPU and WebGL2 captures. Web size: `mover` +0.1 KB; a game that loads sheets pays for the PNG decoder (mage 756 KB vs 731 KB Brotli). [B02](../bench/RESULTS.md#b02-v1-after-33), animating a `keel new` game's player from a supplied sheet with pixel-checked acceptance: 3/3 accepted, median 210 k tokens, 14 tool calls, 0 retries, 0 engine lookups (1 in one run, for `ms_since`); most tokens went to the agents' own screenshot checks.
- [x] Capture what a game draws at an exact tick without a window: `--ticks N --screenshot PATH` (also after `--scenario` or a headless `--replay ... --ticks N`) runs the simulation headless, then creates the view and draws the last state once offscreen (`alpha` 1) at `--size`. Only a GPU is needed, no display; the report adds `screenshot` and `adapter`. The `mage` example at tick 57 matches the WebGPU and WebGL2 browser captures pixel for pixel; tested on NVIDIA and llvmpipe without `DISPLAY`. A view that fails to load fails the run with its code, and an unmatched `WGPU_ADAPTER_NAME` is `E503` instead of a panic. Not in browsers.
- [x] Cover Last Ember's [scenes, prefabs and content references](api.md#scenes-prefabs-and-content-references) with `waves`: a simulation enum, replaceable run state and typed Rust data tables, not a separate scene system. `keel verify waves` checks title, arena, pause, dawn, restart and the five-minute schedule (456 spawns including one Ash King). Atlas packing of several sheets waits for a measured draw-call problem.
- [x] Implement only the collision, text, UI and audio required by [Last Ember](#phase-4--first-complete-game). Collision is done: `Circle` (`overlaps`, touching does not count; `contains`, edge included), `Rect` (`contains`, `keep_inside`) and `geom` (`nearest` with ties to the first item, `direction`, `normalize`, `clamp_length`, `move_towards`, `rotate`, `sin_cos`), all `[f32; 2]` and only exactly rounded operations. Measured: `geom` gives the same bits natively and in wasm32 (Node), while `f32::sin`/`cos` and `hypot`/`atan2` differ, so the API reference and the `keel new` `AGENTS.md` steer simulation code to `geom`; the template and `mage` now normalise input with it. Pointers are done: the mouse (left button) and up to four fingers reach the simulation as `tick.input.pointers()` (`position`, `start`, `held`/`pressed`/`released`) in the units of the game's `POINTER_AREA`, mapped like `d.fit`, letterbox bars included; `pressed_in(rect)` is a button tap. They are input like actions: scheduled on a `Session`, recorded in replays and written in scenarios as `+pointer@X,Y`, `pointer@X,Y` and `-pointer` (`pointer1`… for more fingers), hashed into checkpoints only while held, so runs without pointers keep their old hashes. Losing focus lifts them. New code `E211`; `pointer`/`pointerN` and `@` are no longer valid action names. The `mover` example walks towards a held pointer, checked by the `touch` scenario in `keel verify`. Checked once in headless Chrome by driving trusted touch and mouse events over the DevTools protocol into a letterboxed 844×390 canvas at device pixel ratios 1, 2 and 3: the box walks to the same world point each time. Web size: `mover` +2.5 KB Brotli. Circles and rings are done: `d.circle(center, radius, color)` and `d.ring(center, radius, width, color)` (drawn inwards from the radius) are quads whose edge the sprite shader smooths over one window pixel, so they keep sharing the draw call with rectangles and text; pixel tests check the band, the edges and the covered area within 1% (NVIDIA and llvmpipe). Sound is done: a simulation declares `SOUNDS` and calls `tick.play("hit")`; plays are events, not state, so checkpoints and replays are unchanged, while `Session::played`, `session.sounds()` and `@sound.hit` in scenarios count them headless. The view loads one WAV per name with `ctx.add_sound(sound!("hit").volume(0.4))?`; a file without a declared name or a declared name without a file fails at start and in `check_game` (new codes `E212`, `E213`; bad files are `E311`). Keel's own WAV reader takes 8/16/24/32-bit PCM and 32-bit float, mono or stereo. Output: ALSA on Linux, loaded at run time so builds need no system packages, with a mixer thread (checked by recording PipeWire's monitor: the chirp and the hit at the expected times and levels); Web Audio in browsers, resumed on the first key or touch (`keel web run` allows autoplay and mutes Chrome). macOS and Windows run silently for now. Games that load no sounds open no device; `--mute` keeps it closed; the report gives `audio` and `sounds_played`. The `warning` example (in `keel verify`) marks a circle with a closing ring and plays `mark` and `hit`; its WebGPU and WebGL2 captures equal the native one pixel for pixel. Web size: `mover` +3.7 KB Brotli.
- [x] [Reload balance data without recompiling](../README.md#tune-balance-without-rebuilding). Reject invalid edits without losing the previous valid configuration.
- [x] Ship tested examples and version-matched API lookup. `keel docs` lists topics; `keel docs camera --example` returns a short reference and a doctested snippet from [api.md](api.md), embedded at CLI build time. Each `<!-- docs: topic aliases -->` marker indexes the next one-line summary and Rust block.
- [x] Measure incremental builds, reload latency, diagnostics and WASM size after dependency changes. [Phase 3.8 results](agent-native-report.md#phase-38-measurements): `mover` builds in 0.74 s after a small edit (median), applies balance changes in 53 ms or less across 31 saves, and reports three representative failures in 27–31 tokens each on stderr.

**Exit passed (2026-12-18):** a fresh agent turned a `keel new` game into a timed coin rush using only the public API and documentation, adjusted balance without rebuilding and verified both outcomes with scenarios. [Run details and independent checks](agent-native-report.md#phase-3-exit-test).

## Phase 4 — First complete game

**[Last Ember](games/last-ember.md)** is a single-screen, top-down pixel art survival game for desktop and web. As the last fire mage, survive five minutes in one fixed arena. Losing all health ends the run.

- [ ] Build the game outside the engine workspace using only Keel's public interface.
- [ ] Move with WASD, arrow keys or a virtual joystick. The mage's single weapon automatically fires at the nearest enemy.
- [ ] Spawn increasingly difficult waves at the arena edges. Include skeletons (standard), bats (fast but fragile), golems (slow but tough) and one boss.
- [ ] Drop XP crystals on enemy defeat. On each level-up, offer three distinct upgrades drawn using the simulation's seeded RNG from six options: damage, fire rate, movement speed, extra projectile, maximum health and pickup radius.
- [ ] Include movement, enemies, collisions, score, animation, sound, menu, pause, game over and restart.
- [ ] Support desktop and touch controls and verify layouts at multiple viewport sizes.
- [ ] Run deterministic scenarios for combat, leveling up, surviving five minutes, loss and restart; verify the browser build.
- [ ] Record each engine source lookup, recurring compiler issue, manual intervention and expensive tool response.
- [ ] Compare the game against the runtime and development budgets in the [report](agent-native-report.md).

**Out of scope:** extra characters, persistent upgrades, shops, inventory, procedural maps, multiplayer, complex pathfinding and ads.

**Exit:** a fresh session can build, play, modify and verify the game without private engine knowledge. Rank remaining friction by measured token cost and failure frequency. Decide whether Rust plus data is sufficient before adding a scripting runtime.

## Phase 5 — Reduce agent context and debugging costs

Prioritize the most expensive tasks observed in Phase 4. Command names below are proposals.

- [ ] `keel context`: bounded summaries, relevant dependencies, files and tests.
- [ ] `keel inspect`: field selection, scene summaries and state differences since a checkpoint.
- [ ] `keel diagnose` and `keel docs`: actionable errors and focused, tested examples.
- [x] Tolerant, regional visual diffs, brought forward for B02's hidden acceptance checks: `keel image compare ACTUAL EXPECTED [--region X,Y,W,H] [--tolerance N] [--diff PATH]` compares two PNGs (any colour type, read as RGBA8) of the same size with a per-channel tolerance (default 1, alpha included). The JSON line gives the pixels compared and differing, the largest difference, the first difference row by row with both values, and the bounds of all of them; `--diff` writes them in magenta over a pale grey of the expected image, darkened outside the region. New codes `E312` (bad PNG, sizes or region) and `E407` (pixels differ). On the `mage` example, ticks 57 and 70 differ in the label and around the sprite (bounds 426,228,108,96 in a 400,200,160,140 region) and not to the right of it.
- [ ] Add UI bounds checks and full-frame escalation.
- [ ] Support bounded control of a running development build. Keep debug interfaces out of release builds.
- [ ] Compare a CLI-only workflow with a small optional MCP adapter and Pi skill. Include schema and instruction overhead.

**Exit:** replay the same tasks from Phase 4 in fresh sessions. Show which tools cut tokens or retries without lowering acceptance rates. Verify that development tooling does not inflate the production web bundle.

## Phase 6 — Comparative benchmarks

- [ ] Create equivalent fixtures and acceptance tests for Keel, Defold, Phaser and Godot.
- [ ] Cover project creation, movement, animation, enemies, collision, HUD, game over, bug repair, mobile layout and web delivery.
- [ ] Pin the model, task prompts, environment, budgets and repetition count. Separate fresh-project and incremental tasks.
- [ ] Publish per-task success rates, tokens per verified feature, cache usage, tool calls, retries, elapsed time, build size, memory and frame-time distributions.
- [ ] Automate regression checks for stable workloads and retain baseline artifacts. Include automatic fallback with WebGPU unavailable, not just forced WebGL2.

**Exit:** publish reproducible results, including failed attempts and missed targets. Evaluate the proposed 50% reductions in tokens, tool calls and time against each engine separately, with equal or better task success. Do not claim savings without evidence.

## Phase 7 — Production readiness

- [ ] Add save/load with migration tests, localization and accessible, responsive UI as needed.
- [ ] Validate tilemaps, larger worlds, culling, asset compression and streaming against realistic workloads.
- [ ] Verify portal delivery, including CrazyGames integration where applicable.
- [ ] Extend automated build and smoke-test coverage to Windows, macOS, Android and iOS alongside Linux and web.
- [x] Add a workspace license allowlist and generate a dependency review report in CI.
- [ ] Generate release notices for each game's actual target and enabled features. Check bundled native libraries, generated JS and WASM; flag unresolved notices before packaging.
- [ ] Track asset provenance, attribution and redistribution terms independently of Cargo dependencies.
- [ ] Review naming and logo guidelines for forks and third-party distributions.
- [ ] Package versioned releases, examples, documentation and reproducible CI checks.

**Exit:** every advertised platform has a repeatable build and a verified gameplay smoke test. Demonstrate a representative strategy workload before considering migration of an existing large game such as Eternal Conquest.

## Rules for every phase

- Keep simulation headless, deterministic and independent of platform APIs.
- Require an automated behavioral check for each feature and pixel evidence for rendering changes.
- Return a short result first; make details available without repeating the run.
- Keep source data readable and diffs local. Prefer stable interfaces over engine source exploration.
- Track runtime cost and agent cost separately. Do not trade correctness for fewer tokens.
- Follow the repository's [validation instructions](../AGENTS.md) before closing work.
