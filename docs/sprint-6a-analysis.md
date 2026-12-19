# Sprint 6A retrospective — where Keel helps agents and where it gets in their way

2026-12-19 · [Pilot results](../bench/pilot/RESULTS.md) · [Raw measurements](../bench/pilot/results/report-18.json) · [Protocol](../bench/pilot/README.md)

**Keel made the animation task cheaper, but not the two simpler gameplay changes.** The pilot shows that agents can develop and verify changes in both engines. It does not establish an overall efficiency advantage for Keel. Before expanding the comparison, investigate how much work agents spend finding APIs, coordinating files and checking their changes.

## 1. What the pilot measured

Two engines, three independent incremental tasks, three fresh sessions per pair. All 18 scored attempts used `openai/gpt-6-luna` with `xhigh` reasoning. The results below are medians over attempts with measurements, not total cost divided by successful attempts.

| Metric | B01: enemy and lives | B02: sprite animation | B06: coin regression |
|---|---:|---:|---:|
| Keel tokens | 290,070 | 347,779 | 63,165¹ |
| Phaser tokens | 63,971 | 597,169 | 25,905 |
| Keel tool calls | 24 | 29 | 14 |
| Phaser tool calls | 13 | 41 | 9 |
| Keel agent seconds | 275 | 162 | 68 |
| Phaser agent seconds | 150 | 270 | 43 |
| Keel accepted | 3/3 | 3/3 | 2/3 |
| Phaser accepted | 3/3 | 3/3 | 3/3 |

¹ Keel B06 has two token measurements. Slot 05 failed during OAuth refresh before the agent used a tool. Its 1.3 seconds and zero tool calls are observed; its tokens are unknown. It was not retried. The [operational amendment](../bench/pilot/results/amendment-06.json) records the change before slot 06.

Keel used 4.53 times as many median tokens on B01 and 42% fewer on B02. The B06 ratio of 2.44 is descriptive only: the samples differ in size and acceptance. Three attempts per pair are too few for a general ranking. The [results](../bench/pilot/RESULTS.md) also report costs per verified change, including failures.

## 2. Coordination cost on simple changes

B01 asked for one patrolling enemy, three lives, a reset on contact and a stop at zero lives. Every Keel attempt changed `src/sim.rs`, `src/view.rs`, a scenario and `keel.verify`. The Phaser attempts changed `src/GameScene.ts` and one Playwright test.

The median number of lines changed was almost identical: **113 in Keel and 116 in Phaser**. The difference was in how agents worked. Keel agents had to coordinate simulation, inspection, drawing, scenario assertions and test registration. Phaser combined gameplay and presentation in one scene and discovered tests automatically. Keel agents made a median of 24 tool calls versus 13.

This is evidence of extra coordination, not proof that the simulation/view split caused the token gap. Retain the deterministic boundary while testing smaller changes first: automatic scenario discovery, less repetitive state registration and a shorter path from a new rule to a working test.

## 3. Context reuse matters more than generated code alone

| Keel B01 slot | Total tokens | Cache reads | Output tokens | Model requests |
|---|---:|---:|---:|---:|
| 01 | 290,070 | 256,506 | 12,302 | 18 |
| 08 | 166,982 | 140,278 | 8,769 | 13 |
| 13 | 502,113 | 449,899 | 13,115 | 17 |

In slot 13, one search for `Session` across dependency sources returned **51,329 characters**. The agent needed a small API detail. Large tool results can stay in context across later requests. Cache reads accounted for about 90% of the slot's total tokens. The trace does not identify exactly how many tokens that search caused.

The goal should be to reduce the information and model turns needed to finish a verified change, not just the length of the final code. Measure tool output, requests, cache reads, uncached input and output separately. Cache reads are already included in total tokens; a 4.53× token ratio is not necessarily a 4.53× bill.

## 4. API discovery still requires source searches

Keel agents inspected `keel-app/src/lib.rs`, `keel-app/src/sheet.rs`, `keel-core/src/sim.rs` and the `mage` example. Some guessed nonexistent paths such as `sprite.rs`, `tick.rs` and `sprite_sheet.rs`. Phaser agents also read implementation files including `AnimationManager.js`, `AnimationState.js`, `Animation.js` and `Systems.js`.

The lookup counters are candidates, not verified reads: they can include public documentation, failed searches and directory checks. Review the calls before drawing conclusions. In particular, the sandbox blocked some broad searches at the Keel dependency root.

Use the questions in the traces to improve `keel docs` and the generated `AGENTS.md`. Prioritize short, tested answers about `Session`, `Tick`, `Inspector`, animation timing and mirroring. Check whether agents actually use those answers rather than simply counting new documentation topics.

## 5. Separate build cost from agent cost

| Median stage | Keel | Phaser |
|---|---:|---:|
| Preparation and warm-up | 179 s | 10 s |
| Base hidden checks | 2 s | 41 s |
| Extra Chrome checks, where applicable | 176 s | 14 s |

These stages have different scopes. Keel's extra Chrome checks include a WASM build. Phaser B02 already runs in Chrome during base acceptance. Warm-up includes verification and is not pure compiler time. Every attempt used a fresh build directory, so this is not a measurement of repeated edits in a long-lived project.

Keel's fast native checks are promising for iteration. Its cold builds are expensive. Measure shared dependency caches, development WASM profiles and selective browser builds separately. Faster compilation alone is unlikely to close the B01 agent-time gap: the three Keel traces recorded about 268, 185 and 287 seconds of model time versus 6, 4 and 12 seconds of tool time.

## 6. Measurement problems to address before scaling

| Observation | Consequence | Next check |
|---|---|---|
| OAuth refresh failed in slot 05 | One lost attempt; unknown usage | Test refresh under the final isolation policy before launch. |
| Global Git configuration was inaccessible | Both engines incurred avoidable failed commands | Supply a neutral, readable Git configuration. |
| Broad dependency searches were restricted | Discovery cost may differ between engines | Test equivalent source and documentation access. |
| Chrome focus changed during calibration | Held keys could be released early | Retain focus emulation and test repeated input timelines. |
| Usage arrives after a model response | The token stop can overshoot | Agree on budget enforcement before launching 6B. |
| Keel B01 ranged from 166,982 to 502,113 tokens | Single runs are unreliable | Keep raw rows, ranges and failures; predeclare additional repetitions. |

The 8/9 versus 9/9 acceptance result does not establish a difference in engine reliability. All 17 agents that reached the game passed acceptance. Conversely, the infrastructure failure must remain in the operational record.

## 7. What to preserve

The strongest comparative signal was B02. Both engines passed all three attempts. Keel agents used fewer median tokens, calls and seconds. The sheet API is a useful design example:

```rust
let hero = ctx.add_sheet(sheet!("hero"))?;
let idle = hero.clip("idle")?;
let run = hero.clip("run")?;
```

```rust
d.sprite(run.sprite(frame.ms_since(start), player).flip_x(facing_left));
```

The API expresses a game-level operation without requiring a custom animation state machine. Look for similarly compact operations elsewhere, but do not assume this API alone explains B02's outcome.

Preserve fixed-step simulation, headless tests, replay, inspection and visual checks. The pilot exercised these capabilities but did not isolate the value of each one. In particular, it did not measure whether their maintenance benefits repay the initial work of registering state and writing scenarios.

## 8. What remains untested

An agent-friendly engine should help an agent maintain a game, not only add its first enemy. The pilot did not compare debugging a large regression, changing interacting systems, reproducing a failure from a replay, sweeping hundreds of balance configurations or handing a game to another agent.

A useful follow-up would measure how quickly a fresh agent can locate the first divergent tick and state field, repair the defect and verify that unrelated behavior stayed intact. This is a hypothesis for [6C](sprint-6c.md), not a result of 6A.

## 9. Proposed follow-up — not an approved roadmap change

### 6A.1: Agent efficiency

- **P0 — Reliability:** fix Git configuration, test OAuth refresh, equalize dependency discovery, agree on token enforcement and separate compiler, model and verification time.
- **P1 — Information access:** address the API questions seen in the traces, improve the starter guidance and measure large searches and repeated reads.
- **P2 — Gameplay authoring:** prototype automatic scenario discovery, less repetitive state registration and small helpers for common rules. Preserve determinism and test coverage.
- **P3 — Build performance:** benchmark shared dependency caches and a fast development WASM profile. Report cold and warm runs separately.

### 6A.2: Controlled rerun

Keep the original baseline. Repeat the three tasks with unchanged prompts and acceptance criteria, using the same model and comparable conditions. Version any contract change and repeat both affected sides. Avoid task-specific hints; test whether improvements transfer to unseen [6B](sprint-6b.md) tasks.

| Proposed Keel target | Pilot baseline | Target |
|---|---:|---:|
| B01 median tokens | 290,070 | <100,000 |
| B02 median tokens | 347,779 | <250,000 |
| B06 median tokens | 63,165 (n=2) | <40,000 |
| B01 median tool calls | 24 | ≤14 |
| Verified engine source lookups | Present, count needs review | 0 |
| Infrastructure failures | 1/18 | 0 |

These are proposed engineering targets, not sprint acceptance criteria. Do not count a cost reduction as a win if acceptance or verification coverage falls.

## 10. Recommendation

Keep developing Keel. First reduce avoidable coordination and information-search costs, then repeat the pilot before committing to 132 new attempts. The [6B budget estimate](../bench/pilot/RESULTS.md#6b-decision-budget-approval-pending) is based on two engines and incremental tasks only. Defold, Godot and fresh-project work remain unsampled. Budget approval is still required.

The decision after 6B and 6C should consider both **cost per verified change** and **the ability to sustain reliable development with little human intervention**. The pilot answers part of the first question and leaves the second open.
