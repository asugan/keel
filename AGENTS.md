# Keel — Agent Instructions

Keel is developed by AI agents. Keep every change checkable without a human looking at the screen.

## Before finishing any change

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

## Rules

- `keel-core` must never depend on a window, GPU, audio device or OS-specific API. It has to run in headless tests.
- Simulation code is deterministic: use the fixed-step clock, no wall-clock time, no unseeded randomness, no iteration over `HashMap` where order matters.
- Visual features come with a headless check (rendered PNG or measurable output), not only "it compiles". Render with `keel_render::OffscreenTarget` and assert on pixels; look at the saved PNG yourself when the result is not obvious from numbers.
- GPUs round differently: NVIDIA and llvmpipe differ by up to 1 per channel on interpolated pixels. Compare images with a tolerance, never byte for byte across adapters.
- GPU tests run on the default adapter. Also run them on the software driver before finishing render changes: `WGPU_ADAPTER_NAME=llvmpipe cargo test -p keel-render`.
- Check windowed behaviour with `--frames N --screenshot PATH` and read the JSON report; never leave a window open waiting for a human. `crates/keel-app/tests/window.rs` opens a real window (`harness = false`, because winit needs the main thread) and skips without a display.
- Stay inside WebGL2 limits (`Limits::downlevel_webgl2_defaults`): no storage buffers in vertex shaders, no `first_instance`/base vertex (offset the vertex buffer slice instead), at most 2048×2048 textures unless the adapter reports more.
- `keel-render` must also build for the web: `cargo clippy -p keel-render --target wasm32-unknown-unknown -- -D warnings`.
- Pinned: `wgpu` 31.0.1, `winit` 0.30. Their APIs changed a lot between versions (e.g. `Device::push_error_scope` returns a guard, `get_mapped_range` returns `Result`). Read the source under `~/.cargo/registry/src/*/wgpu-31.0.1` instead of relying on memory.
- Prefer small crates with few dependencies; check WASM size impact before adding a dependency to a runtime crate.
- Pin dependency versions; when a crate's API differs from what you remember, read its docs for the pinned version instead of guessing.
- Code, comments, docs and commit messages are in English.
- Never commit unless the user asks.
