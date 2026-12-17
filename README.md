# Keel

A lightweight, cross-platform 2D game engine written in Rust, built to be developed and used entirely by AI agents.

Keel has no editor and no GUI tooling. Everything is code, plain-text data and command-line tools, so an agent can read, change, run and check every part of a game.

## Goals

- **Targets:** Linux, Windows, macOS, Web (WASM), Android and iOS.
- **Small web builds**, so games load fast on portals such as CrazyGames.
- **Headless by default:** every game can run without a window, render frames to PNG and exit.
- **Deterministic simulation:** fixed timestep and recorded input replay, so behaviour can be asserted in tests.
- **Text-only content:** scenes, maps and settings live in RON or JSON files.
- **Agent tooling:** structured JSON logs, frame-time metrics and an MCP server to query and drive a running game.

## Non-goals

- A visual editor.
- 3D, at least at first.

## Layout

| Path | Purpose |
|---|---|
| `crates/keel-core` | Platform-independent core: clock, simulation loop. No window, GPU or audio. |
| `crates/keel-render` | wgpu rendering: instanced sprite batch and 2D camera, offscreen targets read back as PNG, window surfaces with frame capture. |
| `crates/keel-app` | winit window or browser canvas, event loop and fixed-step game loop. Implement `Game`, call `launch`. |
| `crates/keel-cli` | The `keel` command: web builds, a dev server and headless browser runs. |

Planned crates: `keel-audio`, `keel-mcp`.

## Running a game

```sh
cargo run -p keel-app --example triangle
```

Every Keel game accepts the same options, so agents and CI can run it unattended:

```sh
cargo run -p keel-app --example triangle -- --frames 60 --size 480x270 --screenshot target/keel/window.png
```

| Option | Effect |
|---|---|
| `--frames N` | Exit after N presented frames. The window is not resizable, so tiling window managers keep the size. |
| `--screenshot PATH` | Save the last presented frame as PNG (implies `--frames 60`). |
| `--size WxH` | Window size in logical pixels. |
| `--no-vsync` | Present as fast as possible, for measuring frame cost. |
| `--timeout SECS` | Fail if the frames are not reached in time (default 30 with `--frames`). |
| `--json` | Print the report (implied by `--frames`). |
| `--backend NAMES` | Allowed GPU backends: `vulkan`, `metal`, `dx12`, `gl`, `webgpu`, `webgl2`. |

On exit the game prints one JSON line: adapter, surface format, present mode, size, frames, simulation ticks, startup time, frame interval and CPU time statistics, screenshot path and error. The exit code is non-zero on failure.

A game's `main` is one line, the same for native and web:

```rust
fn main() {
    keel_app::launch::<MyGame>(Config::new("My game"));
}
```

Game settings such as `KEEL_SPRITES` are read with `keel_app::setting`: an environment variable natively, a URL query parameter in the browser.

## Web builds

The same game runs in the browser on WebGPU, falling back to WebGL2 where WebGPU is missing. One-time setup:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked   # must match Cargo.lock
# optional but ~40% smaller: wasm-opt from https://github.com/WebAssembly/binaryen/releases
```

```sh
cargo run -p keel-cli -- web build --example sprites          # → target/keel-web/sprites/
cargo run -p keel-cli -- web serve target/keel-web/sprites    # http://127.0.0.1:8000/
cargo run -p keel-cli -- web run --example sprites --frames 120 --screenshot target/keel/web.png
cargo run -p keel-cli -- web run --example sprites --backend webgl2 --setting KEEL_SPRITES=100000
```

`web build` writes `index.html`, `game.js` and `game_bg.wasm` and prints their raw, gzip and brotli sizes as JSON. `web run` builds, opens the page in headless Chrome (`KEEL_CHROME` overrides the binary), and prints the game's report plus page timings: when the HTML arrived, how long the WASM took to download and compile, and when the first frame was shown. Browser console output goes to stderr. In the browser, game options come from the URL: `?frames=60&backend=webgl2`.

Size of the `sprites` example (wasm-opt, brotli):

| Build | WASM | Download (brotli) |
|---|---|---|
| WebGPU + WebGL2 fallback (default) | 2.1 MB | 705 KB |
| WebGPU only (`--no-default-features`) | 430 KB | 181 KB |

The WebGL2 fallback brings wgpu-core and naga into the build. Drop it with `--no-default-features` when every target browser has WebGPU.

## Drawing sprites

`SpriteBatch` draws textured, tinted, rotated quads with GPU instancing: one draw call per run of consecutive sprites that share a texture. Put frames in an atlas and push sprites grouped by texture where the draw order allows it.

```rust
// Once: create the batch and upload textures (any PNG colour type).
let mut batch = SpriteBatch::new(gpu, surface_format);
let hero = batch.add_texture(gpu, &Image::load_png("hero.png")?, Filter::Nearest)?;

// Every frame, in Game::prepare: queue back to front, then upload.
batch.clear();
batch.push(&Sprite::new(hero, [100.0, 80.0], [32.0, 32.0]).with_pivot([0.5, 0.5]).with_rotation(0.3));
batch.rect([0.0, 0.0], [320.0, 16.0], Color::rgba(0.0, 0.0, 0.0, 0.5));
batch.prepare(gpu, &Camera2d::screen(width, height));

// In Game::render:
batch.draw(pass);
```

World coordinates have `y` down; `Camera2d::screen` maps one unit to one pixel with `(0, 0)` at the top left, and `Camera2d::new(center, viewport)` with `zoom` shows any world area. Textures are premultiplied on upload, so linear filtering has no dark or coloured fringes.

Stress test (10 000 sprites by default):

```sh
KEEL_SPRITES=100000 cargo run --release -p keel-app --example sprites -- --frames 600 --no-vsync
```

On a GTX 1060, 10 000 sprites take about 0.6 ms per frame and 100 000 about 3.6 ms, simulation included.

## Headless rendering

```sh
cargo run -p keel-render --example offscreen -- target/keel/triangle.png 256
```

Renders a test triangle without a window, saves the PNG and prints one JSON line with the adapter and timings.

Adapter selection follows the wgpu environment variables `WGPU_BACKEND`, `WGPU_ADAPTER_NAME` and `WGPU_POWER_PREF`. On machines without a GPU, use the software Vulkan driver (Mesa lavapipe):

```sh
WGPU_ADAPTER_NAME=llvmpipe cargo test
```

## Stack

- **Rendering:** `wgpu` (WebGPU API over Vulkan, Metal, DX12, GLES; WebGPU or WebGL2 in browsers). Shaders in WGSL.
- **Windowing and input:** `winit` 0.30 (0.31 is still in beta).
- **Web:** `wasm-bindgen`, plus `wasm-opt` from binaryen when available.

## Open decisions

- Game logic in Rust only, or embedded Lua (`mlua`) for hot reload.

## Development

```sh
cargo test
cargo clippy --all-targets
cargo fmt
```
# keel
