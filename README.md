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

Planned crates: `keel-render`, `keel-audio`, `keel-cli`, `keel-mcp`.

## Open decisions

- Render layer: `miniquad` (small, simple, small WASM) or `wgpu` + `winit` (modern, compute shaders, heavier).
- Game logic in Rust only, or embedded Lua (`mlua`) for hot reload.

## Development

```sh
cargo test
cargo clippy --all-targets
cargo fmt
```
# keel
