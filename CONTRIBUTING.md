# Contributing to Keel

Start with the [roadmap](docs/roadmap.md) and [engineering rules](AGENTS.md). For a new dependency, public API or large feature, open an issue first with a use case and a way to verify it without a human watching.

## Pull requests

1. Keep the change focused. Explain the previous behavior, the new behavior and how to reproduce it.
2. Include an automated check. Prefer a headless test for gameplay and an offscreen pixel test with a tolerance for rendering.
3. Run `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` and `cargo test`. Follow [AGENTS.md](AGENTS.md) for browser and graphics checks. Report skipped checks explicitly.
4. For dependency changes, pin versions, include the lockfile, run the [license checks](THIRD_PARTY_NOTICES.md) and report the impact on web build size for runtime dependencies.

For bugs, include a minimal reproduction and the relevant JSON report. For sensitive issues, follow [SECURITY.md](SECURITY.md) instead.

## Contribution terms

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Keel by you, as defined in the [Apache License, Version 2.0](LICENSE-APACHE), shall be dual licensed under the [MIT License](LICENSE-MIT) and the [Apache License, Version 2.0](LICENSE-APACHE), without any additional terms or conditions. Recipients may choose either license.

Only submit material you have the right to contribute. This includes changes made with coding agents. Identify third-party code and assets, link their sources, and preserve their terms and notices. Do not relicense third-party material as Keel code. Discuss exceptions before opening a pull request.
