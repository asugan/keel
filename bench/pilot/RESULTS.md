# Sprint 6A v2 — 2026-12-19

**17 accepted in 18 scheduled attempts.** All slots accounted for, no retries or manual game repairs. Keel 8/9, Phaser 9/9. The missing acceptance is an authentication failure, not evidence of a gameplay defect. This pilot measures the workflow, not an engine ranking. Do not pool with previous traces or 6B.

[Protocol](README.md) · [frozen manifest](results/manifest.json) · [operational amendment](results/amendment-06.json) · [calibration](results/calibration.json) · [all rows and medians](results/report-18.json) · [starting trees and local evidence hashes](results/artifacts.json)

## Observations

All runs: `openai/gpt-6-luna`, `xhigh`, Pi 1.10.0, four tools. The working tree was based on `de1bf43`; use the hashes in the manifest, not that commit alone. All six starting trees repeated exactly. These are **medians across attempts with data**, not costs per success. All tasks were incremental. No timeout or token stop in the scored slots.

| Task | Engine | Accepted | Total tokens | Cache reads | Tools | Agent s | Warm-up s | Base checks s |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| B01 enemy | Keel | 3/3 | 290,070 | 256,506 | 24 | 274.7 | 190.4 | 2.0 |
| B01 enemy | Phaser | 3/3 | 63,971 | 44,470 | 13 | 150.1 | 11.0 | 37.5 |
| B02 animation | Keel | 3/3 | 347,779 | 313,533 | 29 | 162.0 | 174.9 | 5.8 |
| B02 animation | Phaser | 3/3 | 597,169 | 553,400 | 41 | 270.4 | 10.8 | 41.5 |
| B06 coin | Keel | 2/3 | 63,165¹ | 53,660¹ | 14 | 68.3 | 178.5 | 1.8 |
| B06 coin | Phaser | 3/3 | 25,905 | 19,761 | 9 | 43.0 | 9.7 | 56.5 |

¹ Two token samples. The 1.3 s failed process remains in the time median. Cache reads are included; all 17 reported cache writes were zero. The JSON also retains retries, failed shell commands, files, lines and candidate lookups. Extra Chrome time is separate (`chrome_s`): median 176.3 s for eight Keel passes including WASM build, 14.4 s for six Phaser passes. Phaser B02 already runs Chrome in base acceptance. Warm-up is not pure build time; compiler time inside mixed tool calls was not independently measured.

| Task | Engine | Tokens / verified | Calls / verified | Agent seconds / verified |
|---|---|---:|---:|---:|
| B01 | Keel | 319,722 | 23.3 | 254.9 |
| B01 | Phaser | 99,790 | 14.3 | 176.4 |
| B02 | Keel | 348,297 | 31.0 | 173.2 |
| B02 | Phaser | 619,099 | 39.0 | 266.2 |
| B06 | Keel | unknown | 15.5 | 72.6 |
| B06 | Phaser | 28,880 | 8.7 | 44.4 |

Sum all measured costs divided by acceptances, including failures. B01 favored Phaser; B02 favored Keel on all three measures. The sample is small and task dependent. No aggregate savings claim: Keel had fewer acceptances and one missing token measurement.

## Failure and bias review

- Calibration: 6 references passed, 6 untouched games and 21 wrong fixes failed. The wrong B01 single-hit Phaser case also hit a busy Playwright port during an unrelated preflight test; the independent `again` assertion still rejected it. No scored runs overlapped. Numeric Aseprite filenames and Chrome focus emulation were settled before scoring. No scoring contract changed. The HUD check measures a change, not whether every digit is legible. Phaser's deterministic test hook does not exercise variable frame rates.
- Slot 05, Keel B06: E509 before any tool calls. Pi could not persist an OAuth refresh. The diff was empty; `reported` and `below` failed as expected on the untouched game. Never charged as zero tokens. Paused, allowed Pi to write its existing auth file, tested separately and continued with slot 06, not 05. The amendment records the launcher hash. No game hints or fixes. The preflight rate-limit failure and token-stop tests are excluded.
- Landlock blocked global Git config reads on both sides. It also blocked some broad searches at the Keel dependency root although direct reads of API docs and source worked. Candidate lookups include docs-only activity (slot 01) and failed reads; counts are not verified source accesses. B02 agents on both engines inspected implementations. Before 6B, provide neutral Git config, test dependency discovery and OAuth refresh, and separate compiler time from total check time. Recalibrate any changed contract.
- Local evidence: `target/pilot/scored-v2/` contains 18 sessions, traces, diffs and check logs, plus captures and stage reports. `target/pilot/references/` and `target/pilot/{cal,v2}-*/` hold reference and calibration evidence. Only summaries, manifest and hashes are published; raw conversations stay local.

## 6B decision: budget approval pending

132 **new** attempts, no sampling yet of Defold or Godot or fresh-project tasks. Illustrative projections only:

- 17 known token totals: 4,373,696 combined. Multiplying the observed minimum, median and maximum by 132 gives **3.31M / 23.47M / 101.98M** tokens; mean-based projection **33.96M**. No dated API price basis, so no dollar estimate.
- 18 process times: **0.05 / 5.75 / 10.99 agent hours** by the same calculation. The minimum is the auth failure. Successful attempts alone imply **1.36 / 5.94 / 10.99 h**. Scaling the measured mean preparation, base checks and extra Chrome stages adds **7.68 h**; the all-attempt mean gives about **13.57 h serial** before orchestration, pauses, calibration and separate runtime studies.
- **Limits, not predictions:** 132 × 1,800 s = **66 agent hours**, excluding preparation and checks. 132 × 1M = **132M nominal stop thresholds**, not a hard ceiling. Usage arrives after requests; the provider may exceed this. Do not authorize an uncapped cost by treating this number as a guaranteed limit. Agree on the budget and enforcement policy before 6B.
