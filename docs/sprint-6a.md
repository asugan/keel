# Sprint 6A — Keel vs Phaser pilot

[Phase 6 roadmap](roadmap.md#phase-6--comparative-benchmarks) · Next: [6B — four-engine comparison](sprint-6b.md)

**v2 and v3 completed.** [Reviewed v3 results](../bench/pilot/results-v3/RESULTS.md) · [Improvement roadmap](sprint-6a-improvements.md). The following links describe v2: [Results and failure review](../bench/pilot/RESULTS.md) · [Protocol](../bench/pilot/README.md) · [18 scheduled outcomes](../bench/pilot/results/report-18.json). The only missing acceptance was an OAuth refresh failure. No retry.

**Question:** Can we measure the same verified change in two engines without giving either agent the answer? This is a pilot, not a ranking. Do not tune Keel during the baseline.

## v3 — Required replication

**Original protocol, retained for audit.** Run B01, B02 and B06 on Keel and Phaser, three fresh sessions per pair (18 new slots). Never reuse v2 slots, overwrite `scored-v2`, or pool providers. Use the [v3 calibration and launch protocol](../bench/pilot/README.md); the old `--run` command is disabled.

Before scoring:

- [ ] Give v3 a separate output root and immutable manifest. Freeze prompts, fixtures, acceptance, balanced order, tool versions, cache policy, proxy route and limits. Use only `cliproxy-openai/gpt-6-luna` with `xhigh`. Verify each request against the frozen configuration; record no credentials.
- [ ] Test neutral Git configuration, dependency discovery, isolation and immediate screenshot reads on both engines. Recalibrate all six pairs (start, wrong patches, reference and browser gates). Review failure reasons.
- [ ] Test trace accounting against known sessions: cache and completion usage, missing usage, provider changes, deliberate negative checks and shell edits. Separate model, compiler and verification timings; flag unknown or overlapping intervals rather than double-counting them.
- [ ] Inject proxy disconnects, 429/5xx, missing sessions and browser failures. Pause on infrastructure faults. Rehearse both engines unscored through the real proxy. Approve cost, timeout and token enforcement before launch.

Release gate: reconcile all 18 slots with trace, outcome, usage and applicable acceptance evidence. Require zero unresolved infrastructure or measurement failures, not 18 accepted solutions. Keep genuine rejections and budget stops. No selective retries: preserve invalid campaigns and start a separately approved campaign after protocol changes. Publish per-pair results, anomalies and evidence hashes before considering 6B's separate budget.

### v3 budget and reporting policy — approved for this run only

- Scope: one 18-slot campaign, no replacements, no 6B authorization. From [v2](../bench/pilot/RESULTS.md), 4,373,696 measured tokens / 17 × 18 suggests **4.63M tokens** including cache reads. Scaling v2 serial stage times (13.57 h × 18 / 132) suggests **1 h 51 min**, excluding calibration, pauses and orchestration. Different routing and only three repetitions per pair make these planning estimates, not guarantees. Do not infer a monetary cost from token counts or zero-valued Pi cost fields.
- Proposed enforcement: **1,800 agent seconds and a 1M observed-token soft stop per slot**. Across 18 slots this schedules 9 agent hours plus setup and checks. The sum of thresholds (18M) is not an aggregate limiter. In-flight usage can exceed it. Require explicit acceptance of overshoot before scoring. If a hard spending cap is required, block launch until an independently enforced provider limit is verified. Neither committing the protocol nor running calibration authorizes spending.
- Publish raw outcomes and per-pair sample counts, medians and ranges. Include valid rejections and budget stops in measured cost; do not substitute zero for missing costs. No ranking across tasks. Treat command timings as descriptive, not isolated compiler time. Review failed calls against the session before publishing retry counts. Cross-check the proxy route and usage against available upstream records; label any unverified attribution. A short probe does not establish sustained availability.

## 1. Extend the runner

- [x] Reuse the [bench runner](../bench/README.md) for isolation, resource limits, session capture, diffs and hidden acceptance. Separate project preparation, warm-up and checks from the common measurement code. Preserve existing Keel tasks and traces.
- [x] Add Keel/Rust and Phaser/TypeScript starters. Give the agent only the game workspace, public documentation and normal development tools. Hide the benchmark directory, reference solutions and acceptance inputs. Reject changes that weaken the original checks.
- [x] Run a real agent smoke test after changing the runner. Keep setup trials out of the scored runs. Check that rejection, timeout and missing-session outcomes all leave a run record, even when no trace is available.

## 2. Calibrate three independent tasks

Use the [existing task strategy](../bench/STRATEGY.md). B01 and B02 have Keel fixtures; B06 is proposed. Version the cross-engine tasks separately. Do not compare old Keel traces with new Phaser runs.

| Task | Shared request | Hidden evidence |
| --- | --- | --- |
| B01 | Add a moving enemy and three lives to the coin game. | Enemy moves without input. Contact costs one life and resets position. Re-entry costs another; a near miss costs none. At zero lives movement stops. Coins still work. |
| B02 | Animate the hero with the supplied sheet. | Capture idle, running at two frame times, facing left and facing right. A static hero or a permanently cycling sprite fails. |
| B06 | Fix a reproducible gameplay regression. | Port the same small rule and defect to both starters rather than giving one agent all of Last Ember. Supply one failing input; keep a second reproduction and a non-failing control hidden. |

- [x] Freeze one prompt per task, the visible rules, assets, initial state, input timeline and expected outcomes. Use equivalent controls and timing. Start each attempt from a clean snapshot, never the previous solution.
- [x] Check visible behavior in Chrome. Use engine-specific test adapters only to observe the same state contract. No requirement to implement Keel replay or inspection in Phaser. Compare relevant regions with declared tolerances, not whole images byte for byte across engines.
- [x] For each engine/task pair retain `reference.patch` and at least one plausible `wrong-*.patch`. Run `keel bench check` on each prepared task: reject the untouched start and wrong fixes, accept the reference. Resolve disagreements before scoring.

## 3. Freeze and run

Before the first scored attempt, save a versioned run manifest. Record exact engine, compiler, browser, runner and model versions, reasoning level, prompts, instructions, allowed documentation, fixture and asset hashes, hardware, display/GPU settings, resource caps, token ceiling, timeout and cache policy. Start from the runner's four tools and 1,800-second timeout. Verify budget enforcement before launch; do not assume a token cap exists.

Run **2 engines × 3 tasks × 3 fresh sessions = 18 attempts**. Alternate engine order across rounds, run serially and record the order. Warm dependencies outside the timer under the same policy. Time the agent separately from preparation and hidden acceptance. No human hints, manual repairs or silent retries.

## 4. Decision for 6B

- [x] Reconcile all 18 scheduled slots with outcomes, including failures. Retain the manifest, traces, diffs, check logs and captures. Mark missing measurements unknown, never zero.
- [x] Use the [6B reporting rules](sprint-6b.md#reporting) to estimate time and tokens for 132 new attempts. Show the observed range and the budget ceiling separately. State that Defold and Godot are not yet sampled.
- [x] Review failed checks for fixture bias. If a contract changes, version it and repeat affected comparisons. Publish the pilot separately; do not pool it with 6B.

**Exit:** all six fixture pairs are calibrated, the pilot is auditable and the full-run budget is approved. Otherwise stop and document the blocker. A Keel loss is not a blocker.
