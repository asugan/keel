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
- Visual features come with a headless check (rendered PNG or measurable output), not only "it compiles".
- Prefer small crates with few dependencies; check WASM size impact before adding a dependency to a runtime crate.
- Pin dependency versions; when a crate's API differs from what you remember, read its docs for the pinned version instead of guessing.
- Code, comments, docs and commit messages are in English.
- Never commit unless the user asks.
