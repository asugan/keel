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
| `crates/keel-render` | wgpu rendering. Offscreen targets read back as images and saved as PNG. |

Planned crates: `keel-audio`, `keel-cli`, `keel-mcp`.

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

## Open decisions

- Game logic in Rust only, or embedded Lua (`mlua`) for hot reload.

## Development

```sh
cargo test
cargo clippy --all-targets
cargo fmt
```
# keel
