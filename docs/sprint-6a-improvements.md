# After 6A v3 — Scenario authoring, API discovery and build time

**Status: items 1–4 implemented; item 5 measured, fresh targets retained for scoring.** [Pilot findings](../bench/pilot/results-v3/RESULTS.md) · [Phase 6](roadmap.md#phase-6--comparative-benchmarks) · [6B](sprint-6b.md)

Goal: help a fresh agent write and verify a change without guessing state or searching the entire engine. Items 1–4 improve the game developer experience. Item 5 is a separate benchmark infrastructure experiment. Neither replaces independent proxy usage verification or authorizes a paid campaign.

## 1. P0 — Observe state at an exact tick

Evidence: six of eight Keel retries involved scenario authoring (slots 05, 08, 13, 17). In 08, the agent eventually dropped its own game-over assertion.

- [x] Start with `--fields`, `keel inspect`, `keel docs scenario` and E303/E402. Document which can show final state and which can show intermediate state. Do not require editing the original scenario to query it.
- [x] Prototype a bounded, headless query for selected fields at one or more ticks. Use the same inputs, seed, settings and fixed-step execution as normal scenario playback. Return ordered JSON with tick, field and observed value. Preserve assertion failures and exit codes; never rewrite expectations to match observations.
- [x] Explain the boundary with a worked example: `ticks N` permits input at 0 through N−1; state can be inspected at 0 through N. When input at N is rejected, suggest increasing the run length if that input is intentional.
- [x] **Accept when:** tests compare tick 0, a transition, N−1 and N with `Session` state, cover invalid fields and out-of-range input, and prove a failed assertion remains a failure. A new fixture must retain a late-state check, not just the first transition.

Try `cargo run -q -p keel-app --example mover -- --scenario crates/keel-app/examples/mover.scenario --fields box.x --at 0,60,119,120`. See [scenario usage](api.md#scenarios) and `crates/keel-app/tests/ticks.rs`.

## 2. P0 — Make the project map visible

Evidence: four sessions looked for `keel.toml` despite the existing `keel context` command.

- [x] Inspect `crates/keel-cli/src/context.rs` and the generated template. Surface `keel context` in the shortest useful place. Identify `Cargo.toml`, `keel.verify`, simulation, view and scenario files by role. Avoid duplicating a full file list in every prompt.
- [x] Derive paths from the project, not one benchmark layout. Distinguish the generated game from the engine dependency. Do not add a dummy configuration file.
- [x] **Accept when:** a generated project and a renamed fixture both resolve real files and verification commands, including from a nested directory or with a clear root diagnostic. Run `./dev verify new-project`. Record initial context size and failed discovery calls in the follow-up.

Local baseline vs candidate (`keel new coin-game --no-git`, same checkout path, bytes including final newline): generated `AGENTS.md` 2,859 → 2,793; on-demand `keel context` 383 → 664. Both fixture probes resolved the map on the first call. These are not agent measurements. In the fresh-session follow-up, record full initial context size and failed discovery calls per session; v3 had five failed `keel.toml` lookups across four sessions (05, 12, 13, 17).

## 3. P1 — Keep API lookups focused

Evidence: slots 10 and 15 read broad API material. More cache reads are a symptom, not proof that docs caused the gap.

- [x] Measure the current `keel docs animation --example`, `sheet`, `clip`, `sprite` and `flip_x` responses before changing `docs/api.md` or `crates/keel-cli/src/docs.rs`. Reuse existing topic search and aliases.
- [x] Split unrelated material only where needed. Return the relevant signature, a minimal tested example and a pointer to related topics. Keep the full reference available on demand.
- [x] **Accept when:** offline lookup tests cover aliases, unknown topics and example compilation. Compare response sizes on identical queries and report both improvements and regressions. No full-reference dump for a single operation.

`target/debug/keel docs TOPIC [--example]` stdout bytes including newline, before (a29bd70) → after, same checkout and CLI version:

| Topic | Summary | With `--example` |
| --- | ---: | ---: |
| `animation` | 280 → 248 | 1,344 → 362 |
| `sheet` | 280 → 271 | 1,344 → 357 |
| `clip` | 280 → 268 | 1,344 → 353 |
| `sprite` | 290 → 232 | 1,341 → 302 |
| `flip_x` | 290 → 206 | 1,341 → 256 |

None of these responses grew. The trade-off is less surrounding setup: see the [complete animated view](api.md#complete-animated-view) or `keel docs image --example` for loading and drawing a texture. The topic index now lists more entries. These are byte counts, not measured token savings.

## 4. P1 — Provide an executable simulation-to-view animation example

Evidence: B02 had one private-field error and one numeric type mismatch plus an unused import.

- [x] Link one small example from the animation topic. Show a simulation updating direction and clip start on a transition, a typed movement comparison, and the view reading an accessor or `pub(crate)` field. Keep gameplay in `Simulation`; rendering must not advance animation state.
- [x] **Accept when:** the example compiles natively and on wasm32. A `Session` test covers idle, direction change, stop and restart. Check representative frames offscreen with pixel tolerance, including repeated draws at the same tick. Follow the repository's render and browser checks for visual changes.

The [mage example](../crates/keel-app/examples/mage.rs) is linked from `keel docs animation`. [Session and offscreen tests](../crates/keel-app/src/offscreen/mage_tests.rs) turn mid-run without resetting the clip, stop and restart. At six ticks, both draws on the same view must match the expected 24×24 sheet region within one level per channel. Checked on the default GPU and llvmpipe; Chrome rendered 60 frames each on WebGPU and WebGL2.

## 5. Separate experiment — Reuse dependency builds without sharing sessions

Evidence: Keel spent 1,578 s warming up and 1,585 s in extra Chrome checks. Neither number is pure compilation time. This experiment targets elapsed time, not model cache tokens.

- [x] First measure native compilation, wasm compilation, browser execution and acceptance separately. Keep mixed or overlapping time explicit. Use reference patches without model calls.
- [x] Compare fresh targets against a trusted, dependency-only seed copied into private per-run targets. Key by dependency inputs, lockfile, compiler, target, profile, features and flags. No shared writable target, game code, incremental game state, agent logs, hidden tests or prior outputs. Do not promote agent-produced artifacts into the seed.
- [x] Alternate cold/warm order for at least three paired repetitions per target. Keep hardware, limits and download caches fixed. Report seed creation time, disk use, warm-up, agent-visible build latency and end-to-end medians and ranges separately.
- **Adopt only if:** changed dependencies invalidate the seed, a sentinel from one workspace is inaccessible in the next, all positive and negative controls agree, captures match within tolerance and net time improves after seed preparation. Otherwise retain fresh targets. Recalibrate every affected engine before scoring.

[B01 experiment and decision](../bench/pilot/BUILD-PROBE.md): three fresh runs took 1,143.64 s vs 689.96 s including seed preparation (39.7% less). The seed paid back on run two. Median post-edit verification regressed from 3.53 to 4.14 s. The offline probe passed its controls; it does not change the campaign runner. Keep fresh targets until broader calibration.

## Validation and handoff

1. Keep the v3 archive immutable. Use the pilot cases for regression checks, never as the only evidence of improvement. Do not add task-specific hints to prompts, templates or API docs.
2. Land and test 1–2 before 3–4. Keep the build experiment off during developer-experience comparisons. Run `cargo fmt --all` and `./dev verify` for each change.
3. Before a paid comparison, freeze baseline and candidate versions, previously unseen tasks, hidden checks, balanced order, model route, budget and repetition count. Use fresh sessions. Compare acceptance and retained test coverage first, then retries, discovery failures, model requests, input/output, cache reads and time per task. Report regressions and missing data; do not infer price from total tokens.
4. Publish the comparison and cache decision separately. Keep provider accounting and 6B budget approval as explicit decisions. No automatic 6B launch.
