# Sprint 6C — Sustained game development and handoff

Previous: [6B — four-engine comparison](sprint-6b.md) · [Phase 6 roadmap](roadmap.md#phase-6--comparative-benchmarks)

**Question:** Does the advantage or disadvantage measured on isolated tasks persist when a second agent must understand, change and verify a growing game?

This is a separately budgeted experiment. Do not add these sessions to the 132 attempts in 6B. Freeze the brief, acceptance contract, handoff policy, repetition count and per-stage limits before starting. Use the same four engines and [6A environment policy](sprint-6a.md). One round requires four build sessions and up to four handoff sessions.

## Stage A — Build from a brief

Give each fresh agent an empty game directory, the same licensed asset pack, public rules and one brief:

> Build a five-minute arena survival game with enemy waves. The player earns XP, levels up and chooses one of three upgrades. Include three enemy types, a boss, mobile controls, sound effects and a restart option. Deliver a playable web build.

Publish the timing, XP thresholds, upgrade effects, enemy distinctions, boss trigger and win/loss rules to all agents. Keep test inputs and expected captures hidden. Do not supply an existing game or a reference implementation.

- [ ] Verify a clean web export in Chrome, keyboard and touch controls, and audible-event playback after a user gesture. Capture evidence at desktop and mobile sizes.
- [ ] Exercise XP boundaries and all three choices in separate runs. Confirm each selected effect changes play and no unselected effect applies.
- [ ] Verify distinct enemy behavior, wave progression, boss arrival, victory, early defeat and clean restart. Include a real five-minute browser run; accelerated rule checks alone are insufficient.
- [ ] Save the submitted tree, build, captures, input scripts, trace and acceptance report before any handoff. Record partial results even when the game fails.

## Stage B — Hand off to a new agent

Use a clean copy of each accepted Stage A submission. The second agent receives the repository and change requests, not the previous session, hidden tests or human guidance. Keep this agent across the three changes to measure accumulated context. Save a snapshot and run the original checks plus all applicable new checks after each milestone.

| Milestone | Request | Hidden acceptance |
| --- | --- | --- |
| 1 | Add a fourth enemy with a specified attack pattern. | Verify spawn timing, telegraph, hit and miss; preserve the original three enemies. |
| 2 | Repair a reproducible gameplay defect. | Apply a predeclared equivalent fault to a copy, confirm the intended failure, then provide only the symptom and a reproduction. Check an unseen variant and unaffected play. |
| 3 | Change the balance rules. | Check exact old/new threshold boundaries, progression and restart; repeat the victory and defeat paths. |

Define the fault by behavior, not source layout. For example, make an exact XP threshold fail to trigger a level-up. Validate that the unmodified submission passed this case and that the injected change causes only the intended regression. Keep the injection diff outside the agent workspace and exclude preparation time from agent cost. If equivalent injection is impossible, mark the comparison blocked rather than substituting an easier bug.

If Stage A fails, record a failed end-to-end chain and a blocked handoff. Never replace the game with a human fix. If a later milestone fails, retain the last snapshot and identify which follow-ups were blocked. Report conditional handoff success alongside end-to-end success so missing stages cannot look like savings.

## Final report and decision

- [ ] Publish the frozen manifests, prompts, reproduction steps, sanitized traces, check results and artifact index. Keep private sessions and unsanitized logs local.
- [ ] Report build, handoff and complete-chain costs separately using the [6B reporting rules](sprint-6b.md#reporting). Include cost by milestone, repeated reads, engine source lookups, failed commands, regressions and time spent waiting for builds. Show the number of eligible submissions at each stage.
- [ ] Compare each rival separately. Distinguish observations from hypotheses about context growth, compiler feedback or test tooling. Keep runtime measurements separate. Record missed targets and limits on what a small sample can establish.
- [ ] Recommend the next step: proceed to production-readiness work, fix a measured bottleneck and repeat the affected workload, or defer investment where another engine performs better. Link each recommendation to a failed check or measured result.

**Exit:** another developer can reproduce the comparison and trace each conclusion to an attempt. A negative result is valid. This experiment alone does not justify migrating an existing production game.
