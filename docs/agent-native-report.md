# Keel: agent-native game development

Assessment: 2026-12-17 · [Implementation roadmap](roadmap.md) · [Current commands and examples](../README.md)

Keel has three goals: let an agent build and verify a game without manual editor work, run the game efficiently, and spend substantially fewer tokens than other engines on the same development task. The first two goals constrain the third: a cheaper attempt that fails its acceptance tests is not a saving.

**Primary metric: tokens per successfully verified feature.** Count the cost of discovering the project, making changes, running tools, diagnosing failures and proving the result. The engine's job is to make that entire loop cheaper, not just to shorten the code an agent writes.

## 1. Where we stand

| Area | Assessment | Evidence and gaps |
| --- | --- | --- |
| Autonomous development | 7/10 | No editor dependency, bounded runs, screenshots and JSON reports. An agent still needs a way to drive gameplay and inspect state. |
| Runtime performance | 8/10 | Strong native sprite throughput. Full-game frame times and memory use still need benchmarks. |
| Token efficiency | 4/10 | CLI automation helps, and `keel bench` now traces an agent's cost per task. There is no comparative token baseline or task-specific context index yet. |
| Automated verification | 7/10 | Headless rendering and pixel tests already catch visual regressions. Gameplay needs equivalent scenario tests. |
| Game authoring | 3/10 | The examples expose useful low-level rendering primitives. Everyday game code should not have to manage them. |
| Platform coverage | 4/10 | Native and browser examples run on the reference setup. A cross-platform release matrix is not yet established. |

These are subjective ratings from the initial review, not benchmark scores. Commit `7077814` completed the web milestone with WebGPU, WebGL2 fallback and the `keel web build`, `serve` and `run` commands. See the [README](../README.md) for the current build instructions.

| Workload | Reported result |
| --- | ---: |
| GTX 1060, 10,000 bouncing sprites, simulation included | ~0.56 ms/frame |
| GTX 1060, 100,000 bouncing sprites, simulation included | ~3.6 ms/frame |
| `sprites`, WebGPU + WebGL2 fallback, wasm-opt | 2.1 MB WASM; 705 KB Brotli download |
| `sprites`, WebGPU only, wasm-opt | 430 KB WASM; 181 KB Brotli download |
| Headless Chrome, 10,000 sprites, CPU time per frame | WebGPU ~1.0 ms; WebGL2 ~1.5 ms |
| Headless Chrome, 100,000 sprites, CPU time per frame | WebGPU ~12 ms; WebGL2 ~9.3 ms |
| Localhost, navigation to first frame, including test adapter warm-up | ~300–580 ms |

Browser measurements used a GTX 1060 at 60 Hz. CPU time is not the presented frame interval, and localhost startup does not predict cold loads over a network. Keep the fallback where browser coverage matters. Measure the cost of new runtime dependencies before accepting them. The next investment should be reproducible gameplay, not another round of sprite optimization without a measured bottleneck.

## 2. Architecture

| Layer | Responsibilities | Boundary |
| --- | --- | --- |
| Agent tools | Project context, API lookup, commands, diagnostics, scenarios, reports, optional MCP | Use the same operations from CLI and MCP. Keep developer tooling out of production WASM. |
| Game | Scenes, prefabs, systems, rules, maps, animation, UI and content | Expose a small stable API. Register game-specific state explicitly. |
| Runtime | Fixed-step simulation, rendering, input, audio, memory and platform integration | Keep simulation independent of windows, GPU, audio devices and OS APIs. |

An agent implementing gameplay should not need to read `wgpu` internals. An agent optimizing rendering should still be able to use the lower-level interfaces. Human-readable names at authoring time can resolve to compact handles at load time instead of repeated string lookups per frame.

## 3. Ten ways to reduce token use

The commands, data formats and APIs below are **design proposals**, not a list of shipped features.

### 1. Make common gameplay operations short

```rust
game.spawn("player")
    .sprite("hero")
    .position(100, 200)
    .collider(24, 32)
    .animation("idle");
```

The engine should handle asset upload, atlas coordinates, batching and render passes. Keep the API small enough for an agent to learn from a few working examples. Measure how many corrections real Rust code requires, not just its line count.

### 2. Store content as readable, minimal differences

```ron
(
    entities: [
        (prefab: "player", pos: (100, 200)),
        (prefab: "enemy", pos: (300, 200)),
        (prefab: "enemy", pos: (400, 200)),
    ],
)
```

Omit defaults, avoid generated metadata in source files, use meaningful IDs where references need them and split large worlds by logical region. Compare RON and JSON on real edits before designing a new language. A balance adjustment should change a value, not rewrite a scene.

### 3. Give a fresh session the right context

```text
$ keel context combat --budget 500
System: combat   File: src/combat.rs
Depends: army, terrain, morale
Used by: battle, AI
Tests: tests/combat.rs   Data: data/units.ron
```

Build a deterministic index from manifests, registered systems and declared dependencies. Return relevant locations first, mark omissions and allow expansion. No embedded language model is necessary. Document the tokenizer or estimate used for budgets.

### 4. Inspect meaning before images

```text
$ keel inspect player --fields hp,pos
hp=75 pos=320,180
$ keel inspect province.bursa --fields owner,income,neighbors
owner=ottomans income=12 neighbors=iznik,balikesir,kutahya
```

Games register fields such as `hp` or `income`; the engine supplies stable queries, filtering and bounded output. For a large world, summarize counts first and return individual records only on request.

### 5. Replay gameplay by simulation tick

```ron
(
    scene: "level_1", seed: 42,
    steps: [
        Hold("right", 60), Press("jump"), Wait(30),
        Expect("player.grounded", false),
        Wait(120), Expect("player.alive", true),
    ],
)
```

```text
FAIL jump tick=90 player.grounded expected=false actual=true
```

`--frames` counts presented frames. A proposed `--ticks` must advance exactly the requested simulation steps without waiting for a display. Record inputs, seed, content version and stable state checkpoints. Report the first divergence. Do not assume a fixed clock alone guarantees identical floating-point results across targets.

### 6. Return actionable diagnostics

```text
E101 scenes/forest.ron:24 unknown sprite "knigth"; did you mean "knight"?
```

Offer compact summaries for interactive use, versioned JSON for automation and verbose output for investigation. Group duplicate errors, surface the root location, retain raw logs and preserve non-zero exit codes. Do not break existing JSON consumers. JSON alone does not guarantee brevity.

### 7. Escalate visual checks only as needed

1. Inspect layout, visibility, clipping, overlap and viewport bounds.
2. Render offscreen and compare pixels with adapter tolerance. Report changed bounds and unexpected changes outside the intended region.
3. Capture a crop or scaled image for visual review. Use the full frame when composition or surrounding context matters.

Proposed operations: `keel validate ui`, `keel visual diff`, `keel capture --entity player`. Numeric checks can detect clipping but cannot establish that the art direction works.

### 8. Ship version-matched API knowledge

`keel docs camera --example` should return the relevant signatures and one tested example. `keel new` should produce an immediately runnable project with short agent instructions, entry points and verification commands. Keep the full manual opt-in.

### 9. Reload content without recompiling gameplay

Start with balance tables, then scenes, UI, animation, maps, localization and textures as games require them. Validate changes before replacing live data. Preserve the last valid state on failure and make active content revisions explicit in replays.

Keep Rust for the runtime and initially for custom logic. Compare a small Rust API plus data with embedded Lua only if measured compile delays, ownership errors or repeated edits justify the VM, new tooling and WASM cost.

### 10. Use a small optional MCP interface

Start with the CLI. If a client benefits from MCP, expose context, inspect, run, input, capture, test, diagnose and profile through the same implementation. Do not duplicate the agent's file tools or load hundreds of schemas into every session. Include tool descriptions in the token comparison.

## 4. Performance and development budgets

These are proposed targets, not guarantees. Pin hardware, browser, resolution, workload, build profile, cache state and network conditions before treating a result as a regression.

| Runtime metric | Initial target |
| --- | ---: |
| 100,000 native sprites | < 5 ms/frame |
| 10,000 browser sprites | < 8 ms/frame |
| Representative web game, p95 frame interval | < 16.67 ms |
| Empty web build, Brotli | < 1 MB preferred; < 2 MB acceptable |
| Browser navigation to first visible frame | < 1 s under defined conditions |
| Steady-state core loop | No avoidable heap allocations |
| Replay on the same supported configuration | Matching state checkpoints |

| Development metric | Initial target |
| --- | ---: |
| Data reload | < 100 ms |
| Warm incremental build for a small change | < 2 s |
| Basic headless scenario | < 500 ms |
| Project context | < 500 tokens |
| Successful test summary | < 50 tokens |
| Simple diagnostic | < 150 tokens |
| Entity query | < 100 tokens |
| API lookup | < 300 tokens |

### Phase 3.8 measurements

2026-12-18, `df858f6`, Linux, Ryzen 5 1500X, GTX 1060, Rust 1.100.1. These are local measurements of `mover`, not CI thresholds or predictions for Last Ember.

| Operation | Samples | Median | p95 (nearest rank) | Max | Target |
| --- | ---: | ---: | ---: | ---: | ---: |
| Warm edit and build | 10 | 0.739 s | 0.784 s | 0.784 s | < 2 s |
| Balance save to reload notice | 31 | 27.62 ms | 52.52 ms | 52.66 ms | < 100 ms |
| Of that, read, validate and replay | 31 | 0.22 ms | 0.27 ms | 0.29 ms | — |

**Build.** Copy `crates/keel-app/examples/mover.rs` to `probe38.rs` beside it. Warm up with `./dev cargo build -q -p keel-app --example probe38` (2.59 s with dependencies cached, excluded). Change `90.0_f32` to 91 through 100 in turn. Time each command through exit, including systemd startup and linking, then check `target/debug/examples/probe38 --ticks 1 --fields speed` outside the timer. All ten binaries reported the new speed. This measures a game edit, not a library rebuild or an unchanged Cargo invocation.

**Reload.** Run the debug `mover --frames 1000 --balance target/keel/probe.balance --verbose` with `KEEL_SPEED=90` at 960×540, Vulkan, FIFO. After one second, atomically replace the file with speeds 91 through 121. Wait for each `reloaded` stderr line before the next random delay (Python `Random(38).uniform(0.01, 0.09)` seconds). Measure from just before rename until the line arrives, not until presentation. The 50 ms polling interval accounts for most of the wait. Edits landed at ticks 48–188; replay cost later in a long run remains unmeasured.

**Diagnostics.** Count each stream separately, including its trailing newline, with `tiktoken` `o200k_base`. The < 150 token target applies to the human-readable diagnostic, not the full JSON report.

| Debug `mover` input | Code / exit | stderr tokens | stdout JSON tokens |
| --- | --- | ---: | ---: |
| `--ticks 1 --fields speeed` (suggests `speed`) | E307 / 3 | 27 | 115 |
| `--ticks 1 --balance target/keel/probe.balance` (`KEEL_SPEED=NaN`, line 1) | E206 / 3 | 31 | 107 |
| `--scenario target/keel/probe.scenario` (`keel-scenario 1` then `expect 1 speed = 91`, actual 90) | E402 / 1 | 29 | 162 |

**Web size.** `./dev cargo run -q -p keel-cli -- web build --example mover`, then repeat with `--no-default-features` (wasm-bindgen 0.2.130, wasm-opt 134). The audio change added `libloading` to `keel-app` on Linux only. Both builds of this small game, which loads no sounds or sheets, fit even the preferred 1 MB empty-build budget.

| Backend | Optimized WASM bytes | Brotli WASM bytes | Brotli total incl. JS and HTML |
| --- | ---: | ---: | ---: |
| WebGPU + WebGL2 fallback | 2,194,696 | 718,648 | 738,449 B |
| WebGPU only | 530,221 | 204,874 | 218,974 B |

### Phase 3 exit test

On 2026-12-18 a fresh Pi session (`openai/gpt-6-luna`, `xhigh`) started with `keel new last-light --no-git` outside the workspace at `df858f6`. This was one headless feasibility test, not a repeated benchmark. The agent turned the starter into a timed coin rush with a countdown, a win or loss result and R to restart. Its tool calls showed no engine source reads. It used `keel docs` and the public API and diagnostics pages. Two commands failed: `git status` outside a repository and `keel docs scenario` (no such topic).

- The game passed all nine `keel verify` checks twice, including the original coin scenario. The win screenshot showed the score, remaining time, result and restart key.
- With seed 1 and `0 +right` for 80 ticks, changing `ROUND_TICKS` from 100 to 50 changed a win to a timeout. The executable's SHA-256 stayed the same. Independent scenarios with seed 0 confirmed a loss at a 75-tick limit and a win at 77, then checked restart after each outcome. These were separate launches, not a live window reload.
- 404 s, 28 requests, 38 tool calls, 37,806 uncached input + 747,444 cached input + 17,802 output tokens. The bounded systemd service used a warm dependency cache, peaked at 408 MiB and used no swap.

### Phase 4.7: Last Ember

2026-12-18, Keel `3b4e401`, standalone Last Ember `ca7ad3e`, same Linux desktop as 3.8. No gameplay changes for this measurement. The game's README contains the per-step development log.

**Balance and replay.** The first level in `level` (seed 0) came at tick 1,040 (17.33 s). `loss` (seed 0) ended at tick 8,662 with 165 kills; `dawn` (seed 3) survived 18,000 combat ticks plus 16 upgrade steps with 75 HP and 446 kills. These are scripted routes, not a player win rate. Keep the defaults until there is evidence from more routes.

| Debug scenario | Peak enemies (first tick) | Matching replay checks | Median / max wall ms |
| --- | ---: | ---: | ---: |
| combat | 1 (1) | 5 | 7.81 / 9.47 |
| loss | 13 (8,389) | 148 | 207.37 / 252.14 |
| dawn | 14 (14,022) | 303 | 341.35 / 345.07 |

Run `last-ember --scenario scenarios/NAME.scenario --record NAME.replay`, then `last-ember --replay NAME.replay`. Time ten more scenario launches without recording, including process startup, not Cargo. Even the full win and restart fit the 500 ms basic scenario budget. To reproduce each peak, append `expect 0..=end enemies <= N` to a copy of the scenario: the peak passes and one less gives E402 at the tick shown.

**Web.** Chrome 148.0.7778.178, headed, fresh browser per backend, GTX 1060, 1280×720 DPR 1, optimized dual-backend build, uncompressed files over localhost without throttling. Use `?backend=webgpu&size=1280x720&frames=720&KEEL_REPORT=1` or `webgl2`, with Vulkan and unsafe WebGPU enabled. Poll screenshots for the title pixel from `tests/browser.cjs`, press Enter, confirm the arena pixel and collect `/__keel/report`. One run each, including title and about four seconds of combat, **not** the peak wave or a mobile benchmark.

| Backend | First frame reported / title confirmed by (ms) | Interval p95 / max (ms) | CPU p95 (ms) | Skipped |
| --- | ---: | ---: | ---: | ---: |
| WebGPU | 328.1 / 460.6 | 6.9 / 19.4 | 0.4 | 0 |
| WebGL2 | 485.0 / 702.2 | 7.2 / 23.8 | 0.9 | 1 |

Both passed the 1 s visibility and 16.67 ms p95 targets in this sample, though individual intervals exceeded 16.67 ms. The 4.6 build with embedded art and audio was 877,633 B Brotli (+139,184 B vs dual-backend `mover`), below even the preferred empty-build ceiling. Synthetic sprite throughput and steady-state allocations were not measured here.

**Development.** In a disposable game copy with warm dependencies, change the initial `speed: 88` to 89 through 98. Time `./dev cargo build -q --manifest-path PATH/Cargo.toml --target-dir target` through exit, then verify `--ticks 1 --fields speed` separately. Ten foreground builds: median 0.777 s, max 0.796 s (< 2 s). An earlier background probe stalled for 17.228 s on the last build and its peak-count script failed; the table and build figures use the complete foreground rerun. No data reload measurement: the game declares no settings.

| Complete output (`o200k_base`, including newline) | Tokens | Target |
| --- | ---: | ---: |
| Game `AGENTS.md` alone | 723 | < 500 |
| `keel verify`, 10/10 JSON | 59 | < 50 |
| `--ticks 1 --fields enemis`, E307 stderr | 71 | < 150 |
| `--ticks 1 --fields enemies`, JSON | 92 | < 100 |
| `keel docs camera` / `scenario`, JSON | 92 / 216 | < 300 |

Use the checkout's `target/debug/keel`: the older installed CLI returned E101 for both docs queries. Project instructions and success summaries miss their targets. A single field barely fits; the typo's JSON alone was 158 tokens.

**Agent work, ranked by tool text.** Six interactive Pi sessions, first user request through its answer only, excluding later commit requests. Sum `o200k_base` over each tool result's concatenated text blocks, excluding images and wrappers. Failures count `isError` results, not every failed subcommand. These are different tasks, not repeated trials.

| Step | Tool text tokens | Failed / total calls | Main friction |
| --- | ---: | ---: | --- |
| 4.6 browser controls | 25,808 | 5 / 65 | Two dependency probes, three browser failures; DPR mapping and Escape needed engine fixes. |
| 4.5 art and audio | 18,889 | 2 / 38 | Search and environment probes; missing sheet metadata (E311) and incomplete replay headers (E302). |
| 4.1 combat | 17,624 | 1 / 37 | Cache path; non-const `Rect::new` (E0015 twice), extra reference in nearest-target closure (E0308). |
| 4.4 menus | 17,225 | 0 / 36 | Broad searches and view reads. |
| 4.3 waves | 14,847 | 0 / 43 | Whole simulation read; conditional `mark` field absent outside warning (E307). |
| 4.2 upgrades | 13,419 | 1 / 30 | Test touch steered before pickup (E303). |

Total: 107,812 tool-text tokens, 9/249 calls flagged, 16 image blocks excluded. Independently, provider usage summed to 259,798 uncached input + 7,070,425 cached input + 48,375 output tokens. Do not add tool text to those totals. All responses ≥3,000 text tokens were game reads or searches: 4.5 symbol search (4,135), 4.3 `sim.rs` (3,471), 4.4 `view.rs` (3,236) and menu search (3,123).

4.1 used the template, public examples and assets; setup changed the generated dependency to a sibling path and shared the build cache. No engine implementation reads through 4.5. In 4.6 the agent searched `keel-app/src` and read the runner, window test and manifest, checked `keel-core/src/input.rs`, CLI web launch code and flags, and winit canvas sizing. It switched to headed Chrome for blank WebGPU input captures. No manual gameplay; the compiler errors did not recur.

Prioritize reproducible browser probes and bounded symbol context over a scripting runtime. Rust plus scenarios covered this game and the independent change below.

### Phase 4 exit test

**Passed, 2026-12-18.** A fresh Pi session (`openai/gpt-6-luna`, `xhigh`, no extensions, skills or MCP) worked on an isolated archive of Last Ember `ca7ad3e` with Keel `3b4e401`, the matching CLI and a shared dependency cache. It built and ran `combat` before editing. The trace shows game files, `keel docs` and the public API and diagnostics pages, no engine source reads. This was a single headless maintenance task, not a comparison between engines.

The agent added `KILL_BONUS` (default 0, range 0–1000), awarded once every ten kills, exposed the cumulative bonus, displayed it on results and cleared it on restart. It added two checks without changing the original scenarios. All 12 checks passed twice, including an independent rerun. The change stayed in the test copy, not the shipped game.

- Independent acceptance used the same modified binary at default, 0, 37 and 1000 with the original `level`, `loss` and `dawn` inputs. At 12 sampled ticks per configuration, every original inspected field except score matched the baseline. Score increased by exactly `floor(kills / 10) * KILL_BONUS`. At 1000, scores at ticks 649/650/651 were 90/1100/1100. Loss and Dawn held at 17,800 and 50,810, then reset. Both 844×390 captures showed the bonus above Restart. Values −1, 1001 and `NaN` failed with E206.
- `keel bench trace`: 473 s, 26 requests, 39 calls, 4 tool errors, 2 retries. Tokens: 34,912 uncached input + 584,663 cached input + 14,246 output. The bounded service peaked at 1,149 MiB with no swap. Failures: reading a directory, a Rust borrow conflict in `retain_mut`, incomplete loss inputs (E402) and an ambiguous text replacement.
- For Phase 5, replay this task against the original game with the same acceptance checks. Keep Rust and balance data for now; one corrected borrow error does not justify adding a scripting runtime.

### Phase 5 exit test

**Passed for the Phase 4 maintenance task, 2026-12-18.** Two fresh Pi sessions on `cccef79` started from separate archives of Last Ember `ca7ad3e`. Same model, thinking, disabled integrations, 5 GiB memory limit and 150% CPU quota as Phase 4. A used the original prompt. B appended only this hint:

> Phase 5 CLI: start with keel context score for source and scenario locations. Use keel inspect REPORT [--fields LIST] [--since EARLIER] on saved --fields '*' JSON, keel diagnose CODE for errors, and keel docs replay --example if useful.

| Run | Accepted | Requests / calls | Tool errors / retries | Uncached input | Cache reads | Output | Total | Peak context | Seconds |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Phase 4 | yes | 26 / 39 | 4 / 2 | 34,912 | 584,663 | 14,246 | 633,821 | 34,837 | 473 |
| A, unchanged prompt | yes | 25 / 40 | 2 / 2 | 49,770 | 839,826 | 13,273 | 902,869 | 49,698 | 353 |
| B, CLI hint | yes | 23 / 36 | 1 / 1 | 32,276 | 499,651 | 11,096 | 543,023 | 32,210 | 331 |

Both ran `combat` before editing, read no engine source, kept all original checks and scenarios, added one bonus check and passed 11/11 both in-session and independently. The Phase 4 acceptance script passed unchanged for each: 48 state comparisons against the original binary, three invalid balances rejected with E206 and two 844×390 captures with the correct bonus above Restart. No game changes were applied to Last Ember.

- A did not discover the new commands. Total tokens rose 42.4% vs Phase 4. The API page and a broad follow-up search alone returned 14,521 text tokens. B used 14.3% fewer total tokens than Phase 4 and retried once instead of twice. Most of the difference was cache reads. **Pooling both Phase 5 attempts gives 722,946 tokens per accepted change, not a saving.** Runs overlapped with separate warm caches and web builds. One observation per prompt cannot isolate the hint's effect or establish a speedup.
- B's `keel inspect` returned six requested fields in 67 tokens vs 5,378 for the whole saved report. On the unchanged `level` replay, comparing `level,xp` across ticks 1039 and 1040 took 72 tokens vs 1,576 for both reports. This measures reply size, not a claim that an agent would otherwise read both in full.
- `keel context score` cost 396 vs 296 for `rg -in --no-heading score src scenarios`, but included checks and dependencies. B still searched again. `keel diagnose E404` returned 114 tokens after a failed verify; the next verify passed, but the trace cannot attribute that to diagnosis. Tool-result text totals were 18,492 / 33,885 / 19,613 (`o200k_base`, no images; do not add to provider usage). No conclusion about the other Phase 5 commands or the original six game-building steps.
- Production check: rebuilt the unchanged game with `3b4e401` and `cccef79` in the same directory, using the same `keel web build --bin last-ember` CLI, dual backends and `wasm-opt`. Optimized WASM 2,438,435 → 2,438,279 bytes; Brotli total including JS and HTML 877,437 → 877,336 bytes. No growth. Use the paired builds, not the earlier 4.6 capture from another path.

### Drawing API cost

Phase 3.2 moved camera transforms to the CPU: `Draw` turns each quad into window pixels as it is queued, so a camera change never adds a draw call. Measured with the `sprites` example: 100,000 sprites, 960×540, GTX 1060, release, `--frames 600 --no-vsync`, `frame_cpu` (simulation included), median of three runs, alternating cases. `batch` is the same frame through the example's own `SpriteBatch` (`KEEL_PATH=batch`).

| Case | Mean ms | p95 ms |
| --- | ---: | ---: |
| Before 3.2 (`1e0116a`), batch, whole world | 3.36 | 3.74 |
| batch, whole world | 3.41 | 3.87 |
| `Draw`, `fit` | 3.49 | 3.88 |
| batch, pixel camera | 3.40 | 3.82 |
| `Draw`, no camera | 3.43 | 3.87 |
| batch, moving camera | 3.36 | 3.69 |
| `Draw`, moving camera | 3.44 | 3.79 |
| `Draw`, `fit`, then a HUD camera, panel and two lines of text | 3.42 | 3.84 |
| `Draw`, `fit`, plus 200 lines of 40 characters (~7,000 glyphs) | 3.62 | 4.00 |
| batch, no rotation | 2.39 | 2.69 |
| `Draw`, no rotation | 2.46 | 2.77 |

- `Draw` costs 0.03–0.08 ms per 100,000 sprites over a hand-written batch (1–3%); switching cameras costs nothing measurable. Rotation (`sin_cos` per sprite) costs about 1 ms either way.
- Two things first made it look worse. Building sprites through an iterator chain in the example cost ~0.25 ms, and a 12-byte `TextureId` (it now carries the texture size for `Sprite::with_region`) cost ~0.1 ms in `SpriteBatch::push`. The example now pushes from plain loops, and the id stores the size as `u16`, which every GPU texture limit fits.
- Web download for `mover`: 730,556 → 731,679 bytes Brotli (+1.1 KB) for the font table and `Draw`. The generated game is 732,211 bytes.
- Context for a fresh agent: the template's `view.rs` fell from 2,307 to 1,952 bytes, and `AGENTS.md` grew by 108 bytes for one line pointing to `docs/api.md` (11 KB, roughly 3 k tokens when read whole).

## 5. Prove savings against other engines

Compare Keel, Defold, Phaser and Godot on the same tasks: create a project, add movement, animate a character, add enemies, implement collision, display health and score, add game over, fix a seeded bug, adapt the UI to mobile and verify a web build.

Use equivalent starting states, assets, task prompts, model, tool access, time limits and independent acceptance tests. Run repeated fresh sessions. Record input, cached input, output, tool calls, file reads, correction rounds, elapsed time, pass rate, build size and runtime performance. Count tool results when they enter the model context, not twice. Separate setup costs from incremental changes.

```text
tokens per verified feature = total input and output tokens across all attempts
                              / number of independently accepted task instances
```

Include failed attempts and retries in the numerator. Count cached input once and report its share separately. Zero successes means no valid efficiency result. Publish per-task results as well as aggregates so easy tasks cannot hide failures.

### First measurement

[`keel bench`](../bench/README.md) implements the Keel side of this protocol for one agent harness (pi): a fresh session, a clean copy without the task files, no display, hidden acceptance checks, and a trace of input, cached input, output, tool calls, retries and time. The first task, [mover-dt](../bench/tasks/mover-dt), plants a doubled `dt` in the `mover` example and says only that the box barely moves.

| Run | Accepted | Requests | Tool calls | Retries | Tokens | Cache reads | Uncached input + cache writes + output | Agent time (model / tools) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [a](../bench/results/2026-12-17-mover-dt-claude-opus-5-5-a.json) | yes | 6 | 6 | 0 | 49,556 | 43,352 | 6,204 | 41.8 s (15.9 / 25.5) |
| [b](../bench/results/2026-12-17-mover-dt-claude-opus-5-5-b.json) | yes | 5 | 6 | 0 | 39,371 | 33,570 | 5,801 | 22.8 s (13.8 / 8.4) |

Claude Opus 5.5 with medium thinking, pi 1.10.0, hardware GPU hidden. Both runs took the same path: list files, read `mover.rs` and `mover.scenario`, run the scenario (`E402` at tick 60), make a one-line edit, run `keel verify` once. **Tokens per verified feature: about 44,000**, 87% of it cache reads of a prompt that peaked below 10,000 tokens. The fixed start is 9,328 characters of system prompt, 6,861 of them the two `AGENTS.md` files, plus 2,964 characters of tool schemas. Tool time is mostly `keel verify` (7.5–23 s, depending on how much the edit rebuilt).

This is a baseline for later Keel changes, not a comparison: one easy task, one model, two runs. Both agents also searched the git history for the cause, which `keel bench` hides by starting the copy from a single commit.

### Goal

Initial comparative goal: **50% fewer tokens, 50% fewer tool calls and 50% less elapsed development time at equal or better success rates**. Report against each baseline separately. A 70–80% token reduction is a stretch goal, not a claim.

## 6. What success looks like

For a request to increase forest enemy speed by 15%, an agent should locate the balance table, change the relevant values, replay scenarios, run a defined test bot across seeds, check mobile layouts and compare frame times with a baseline. It should return the observed differences and evidence, not pages of logs. Without a representative bot, report scenario outcomes rather than claiming a human win rate.

Allocate initial effort roughly across autonomy (35%), token efficiency (25%), runtime performance (20%) and game features (20%). Revisit the split after the first real game. The [roadmap](roadmap.md) turns these priorities into exit criteria.
