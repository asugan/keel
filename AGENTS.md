# Keel — Agent Instructions

Keel is developed by AI agents. Keep every change checkable without a human looking at the screen.

## Before finishing any change

```sh
cargo fmt --all
./dev verify  # cargo run -q -p keel-cli -- verify, including a bounded CLI build on systemd Linux
```

Use `./dev cargo ...` for other heavy builds on systemd Linux. Do not retry a failed service unbounded. `./dev size` reports the two development caches in MiB; never delete caches or reports automatically.

`keel verify` runs the checks in [keel.verify](keel.verify) (fmt, clippy, tests, the wasm32 lints and the `mover` scenario) and prints one JSON line. On failure, read `failed[].excerpt` first and open `failed[].log` only if the excerpt is not enough. Rerun just the failed checks by name (`verify test`). A new required check gets a line in `keel.verify`, not a paragraph here.

## Rules

- `keel-core` must never depend on a window, GPU, audio device or OS-specific API. It has to run in headless tests.
- Simulation code is deterministic: use the fixed-step clock, no wall-clock time, no unseeded randomness, no iteration over `HashMap` where order matters.
- Gameplay state and rules go in a `keel_core::Simulation` (declared `ACTIONS` and `SETTINGS`, randomness only from the `Rng` in `Setup`/`Tick`); a `keel_app::Game` only reads it, draws it and maps keys to actions. Test gameplay with `keel_core::Session` (schedule input at exact ticks, assert on state, no GPU) and smoke-test with `--ticks N`. To reproduce a run, use a replay: `session.replay()` / `Replay::run` in tests, `--record PATH` / `--replay PATH` on the command line. Replay files are plain text (`keel-replay 1`, header lines, then `TICK +action -action` lines, where mouse and touch are `+pointer@X,Y`, `pointer@X,Y` and `-pointer`, and optional `check TICK HASH` lines) and may be written by hand; leave out `check` lines when writing one.
- Register every field later ticks depend on in `Simulation::inspect`, in a fixed order; leave out what only drawing uses. Assert on `session.state()` / `get("player.hp")` in tests and read fields with `--fields NAME,GROUP` on the command line instead of adding prints. A replay that stops matching its checkpoints fails with the tick range to examine; if the change is intended, re-record it with `--replay A --record B`, and in tests use `replay.without_checkpoints()` for an edited input.
- Check gameplay behaviour with a scenario: a `keel-scenario 1` file with input lines and `expect TICKS FIELD OP VALUE` lines (`expect 60 player.hp = 3`, `expect 0..=end player.y >= 0`), run with `--scenario PATH` or `scenario.run::<Sim>()` in tests. A failure names the line, the first failing tick and the value. To find where a change first matters, run the changed input with `--compare ORIGINAL` (a replay or scenario): it reports the first tick and the fields that differ.
- Failures are `keel_core::Diagnostic`s with a stable `Code` (`E402`), not bare strings: stderr gets `error[E402]: path:line: message`, the report gets `"error_code"` and `"error"`, and the exit status comes from the code (1 check failed, 2 usage, 3 bad game or input file, 4 environment). A new kind of failure gets a new code in `Code::ALL` and a row in `docs/diagnostics.md` (a test checks both); never reuse or renumber a code. Name the file and line, and suggest the closest name for typos (`keel_core::diag::suggest`). Keep success output on stderr empty; extra detail goes behind `--verbose`.
- Visual features come with a headless check (rendered PNG or measurable output), not only "it compiles". Render with `keel_render::OffscreenTarget` and assert on pixels; look at the saved PNG yourself when the result is not obvious from numbers.
- GPUs round differently: NVIDIA and llvmpipe differ by up to 1 per channel on interpolated pixels. Compare images with a tolerance, never byte for byte across adapters. Compare captures made on the same machine with `keel image compare ACTUAL EXPECTED [--region X,Y,W,H] [--diff PATH]` (tolerance 1 by default) instead of reading pixels yourself.
- GPU tests run on the default adapter. Also run them on the software driver before finishing render changes: `WGPU_ADAPTER_NAME=llvmpipe cargo test -p keel-render`.
- Look at what a game draws at an exact tick with `--ticks N --screenshot PATH` (or `--scenario PATH --screenshot PATH`): offscreen, no display, same pixels as a window. Check windowed behaviour with `--frames N --screenshot PATH` and read the JSON report; never leave a window open waiting for a human. `crates/keel-app/tests/window.rs` and `replay_window.rs` open real windows (`harness = false`, because winit needs the main thread) and skip without a display. winit allows one event loop per process, so each windowed test needs its own test binary.
- Stay inside WebGL2 limits (`Limits::downlevel_webgl2_defaults`): no storage buffers in vertex shaders, no `first_instance`/base vertex (offset the vertex buffer slice instead), at most 2048×2048 textures unless the adapter reports more.
- Everything except tools must also build for the web; `keel verify` lints `keel-render` and `keel-app` (with examples) for `wasm32-unknown-unknown`.
- Check web behaviour in a real browser with `cargo run -p keel-cli -- web run --example NAME --screenshot PATH`, once with `--backend webgpu` and once with `--backend webgl2`, and read the JSON. Needs `wasm-bindgen-cli` at the version in `Cargo.lock`, Chrome and ideally `wasm-opt`.
- Browsers cannot block: no `pollster::block_on`, `std::time::Instant` (use `web_time::Instant`) or `std::process::exit` in code that runs on wasm32. GPU readback on the web is polled (`PendingImage::is_ready`), never waited on.
- WebGPU canvases have no sRGB format; `WindowSurface::format()` is the sRGB view format to build pipelines for, not the canvas format.
- `Game::render` may run twice for a captured frame (WebGL2 canvases cannot be copied from), so it must only draw.
- `keel new` copies `crates/keel-cli/template` (placeholders `{{name}}`, `{{keel}}`, `{{keel_app}}`). The template is not part of the workspace, so only the `new-project` check (`keel verify new-project`) builds it. Run that check after any change to the template or to the public API that games use. Keep its `AGENTS.md` short: every line costs tokens in every project.
- Agent benchmarks live in `bench/` ([bench/README.md](bench/README.md)); `keel bench run` hides that directory from the agent it runs. A new task needs a `reference.patch` and at least one plausible `wrong-*.patch`; `keel bench check TASK` must pass (acceptance rejects the start and the wrong fixes, accepts the reference) before you trust or rerun it. Changes to `keel bench` itself need a real run, not just the fake-agent tests.
- Watch the web build size (`keel web build` prints it) when adding dependencies to runtime crates.
- Pinned: `wgpu` 31.0.1, `winit` 0.30. Their APIs changed a lot between versions (e.g. `Device::push_error_scope` returns a guard, `get_mapped_range` returns `Result`). Read the source under `~/.cargo/registry/src/*/wgpu-31.0.1` instead of relying on memory.
- Prefer small crates with few dependencies; check WASM size impact before adding a dependency to a runtime crate. Tool crates (`keel-cli`) are native only and may use larger dependencies.
- Pin dependency versions; when a crate's API differs from what you remember, read its docs for the pinned version instead of guessing.
- Code, comments, docs and commit messages are in English.
- Never commit unless the user asks.
