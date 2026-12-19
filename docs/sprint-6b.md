# Sprint 6B — Four-engine comparison

Blocked until [6A v3 replication](sprint-6a.md#v3--required-replication) passes its release gate. · Next: [6C — sustained development](sprint-6c.md)

**Question:** For which changes does Keel reduce the cost of verified work, and what does the resulting game cost to run? Start only after the pilot protocol and budget are accepted.

## Arena Survival fixtures

Prepare equivalent Keel/Rust, Phaser/TypeScript, Defold/Lua and Godot/GDScript projects. Use a 1280×720 reference arena, the same assets, world coordinates, movement speeds, hitboxes, cooldowns, scoring and input timelines. Specify spawn sequences explicitly rather than assuming that identical seeds produce identical random numbers across engines.

Freeze the [6A run manifest and calibration procedure](sprint-6a.md) for all four engines. Allow normal public tools and documentation under one access policy. Validate each fixture with a reference and plausible wrong patches. Keep original checks outside the writable workspace. Require browser evidence for visible behavior and equivalent state assertions for rules. Record capture times, regions and tolerances before scoring.

## Agent workload

T01 starts in an empty project directory with the toolchain installed. T02–T11 each start from their own prepared, versioned snapshot with the prerequisites already working. No task inherits an agent's earlier changes.

| ID | Change | Acceptance examples |
| --- | --- | --- |
| T01 | Create a project | Chrome opens the game and shows the player. |
| T02 | Add movement | Verify speed, direction, release and arena boundaries. |
| T03 | Animate the player | Sample idle, timed running frames and facing changes. |
| T04 | Add pursuit | Enemy closes distance and responds to a player turn. |
| T05 | Handle contact damage | Check near miss, first hit, invulnerability and renewed damage. |
| T06 | Add automatic fire | Check nearest target, cooldown, misses and one hit per shot. |
| T07 | Display health and score | Values follow state and stay visible at two aspect ratios. |
| T08 | Add game over and restart | Death stops play; restart clears stale enemies, timers and score. |
| T09 | Repair a seeded bug | Both the reported and hidden reproductions pass; preserve unrelated behavior. |
| T10 | Support mobile play | Touch moves and releases correctly at 844×390 and 1280×720, DPR 1/2/3. |
| T11 | Deliver a web build | Serve a clean export and play a scripted interaction in real Chrome. |

- [ ] Calibrate all 44 engine/task combinations before running agents.
- [ ] Run three fresh sessions per combination, serially with balanced engine order: **132 attempts** (12 fresh-project, 120 incremental). Freeze the order and retain every outcome.
- [ ] Keep any additional repetitions in a separately declared follow-up. Three trials are a development signal, not proof of a general advantage.

## Runtime workload

Use matched, verified reference builds, not a selection of the fastest successful agent submissions. Keep runtime data separate from agent costs. Pin release flags, compression, hosting, browser, adapter, viewport, DPR and measurement intervals. Record actual backends, not just requested ones.

| Workload | Measurements |
| --- | --- |
| Empty project and full arena | Brotli transfer bytes including required runtime and assets; list files separately. |
| Cold and warm startup | Navigation to first playable frame; specify cache reset and readiness signal. |
| 1,000 / 5,000 / 10,000 visible sprites | Frame-time p50/p95/p99 for identical motion, texture and draw coverage. |
| Dense combat | Frame-time distribution, mean and peak memory with the same process scope. |
| Mobile viewport | Check layout and input at DPR 1/2/3 with screenshots. |
| WebGPU unavailable | Disable WebGPU in Chrome, verify it is unavailable, launch the default build and confirm playability and the selected backend. Forced WebGL2 alone does not demonstrate automatic fallback. |

- [ ] Predeclare warm-up, sample count and duration. Keep raw samples and report unsupported paths separately from failures. For Keel also exercise explicit WebGPU and WebGL2.
- [ ] Automate repeatable workloads, retain baseline artifacts and set regression thresholds from measured noise. Add required repository checks to `keel.verify`; keep expensive agent campaigns separately budgeted.

## Reporting

Publish an engine × task table and separate fresh-project and incremental summaries. Include accepted/attempted, failure reasons, timeouts, total tokens, cache reads/writes, tool calls, retries, failed commands, engine source lookups, build and wall time, changed files and lines. Report source volume where measurable. Include estimated API cost only with a dated pricing basis. Keep raw rows and medians over attempts with data; flag missing samples.

```text
cost per verified feature = sum of cost across all attempts / accepted attempts
reduction vs rival = 1 - (Keel cost per verified feature / rival cost per verified feature)
```

Apply the formula separately to tokens, tool calls and agent wall time. Include rejected attempts and timeouts. Do not add cache reads twice. Report zero acceptances as no verified result, not zero cost. With incomplete cost data or a zero denominator, withhold the reduction claim.

**Exit:** publish reproducible results and missed targets. For each rival separately, check whether Keel uses at least 50% fewer tokens, calls and seconds with equal or higher success on the same workload. Show each metric independently. No pooled competitor average and no savings claim if success fell. Carry open questions, not optimized baselines, into 6C.
