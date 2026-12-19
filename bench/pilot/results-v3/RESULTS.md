# 6A v3 — Keel and Phaser replication

19 December 2026 · [Manifest](manifest.json) · [Reviewed results](report-18.json) · [Call classifications](reviews.json) · [Evidence hashes](evidence.sha256) · [Improvement roadmap](../../../docs/sprint-6a-improvements.md)

Both engines passed all nine attempts. Phaser used fewer reported tokens at the median on all three tasks. Keel was faster on B02 by agent wall time. Three attempts per pair are a pilot, not an engine ranking. Do not pool this run with [v2](../RESULTS.md) or 6B.

## Measurements

Frozen base `3ed8084`, Pi 1.10.0, `cliproxy-openai/gpt-6-luna`, `xhigh`. Three fresh sessions per cell. Agent time excludes warm-up, hidden acceptance and extra Chrome checks.

| Task | Median tokens Keel / Phaser | Median agent seconds Keel / Phaser | Reviewed retries Keel / Phaser (sum) |
|---|---:|---:|---:|
| B01 — patrol and lives | 84,607 / 39,780 | 97.1 / 88.5 | 4 / 0 |
| B02 — sprite animation | 160,889 / 92,878 | 79.3 / 106.3 | 2 / 1 |
| B06 — edge contact | 49,956 / 22,804 | 47.8 / 41.0 | 2 / 0 |

| Nine attempts per engine | Keel | Phaser |
|---|---:|---:|
| Tokens including cache reads | 899,815 | 466,379 |
| Cache reads | 781,023 | 375,685 |
| Input excluding cache + output | 118,792 | 90,694 |
| Model requests / tool calls | 104 / 137 | 72 / 102 |
| Attempts without a reviewed retry | 3 | 8 |
| Agent wall time (s) | 740.4 | 674.7 |
| Warm-up / acceptance / extra Chrome (s) | 1,577.7 / 28.5 / 1,584.9 | 103.7 / 341.5 / 34.1 |

Cache reads account for 405,338 of the 433,436 token difference (93.5%). This is not a price comparison or proof of what caused the extra context. Model context caching is unrelated to Cargo build caching. Phaser B02 runs Chrome inside acceptance; extra Chrome time is not a direct compiler measurement.

## Review of 19 failed calls

Nine retries, one reproduction and nine other failures. Count a failed verification that prompted a fix, not every unsuccessful search or edit. The following notes interpret the numbered calls in `reviews.json`.

- **04, Phaser B02:** no search matches and an edit mismatch. The new test expected frame 4 but observed 5. Adding a step between key changes fixed the test.
- **05 and 17, Keel B06:** both scheduled input at tick 85 in a run of 85 ticks (E303). Both fixed the scenario. These two slots plus 12 and 13 made five failed lookups for a nonexistent `keel.toml`.
- **08, Keel B01:** three incorrect expectations about the third hit, then a reproduction without an intervening edit. The agent shortened its test to the first hit. Hidden `again.scenario` still checked game over. A separate missing `assets` search was masked by a successful pipeline; it is not one of the 19.
- **10 and 15, Keel B02:** both explored engine docs or sources and used a bad path. One exposed a private simulation field to the view; the other corrected float comparisons and an unused import.
- **12, Keel B06:** discovery error only. **13, Keel B01:** the expected initial enemy Y was 31, observed 30. Six of Keel's eight retries involved scenario expectations or input bounds.

## Evidence limits

The reviewed report reconciles 18/18 slots and 1,366,194 tokens. All 176 Pi responses matched distinct local proxy HTTP 200 entries by completion time (within 28 ms). Three other requests were excluded. The proxy usage database had no records for the run. Timing cannot establish upstream model identity, reasoning or billing. The large v2-to-v3 change is not a measured engine improvement.

The 619 hash entries refer to files under `target/pilot/scored-v3/`, not bundled raw evidence. The original `report-18.json` there predates review. Regenerate the reviewed report with `python3 -B bench/pilot/report.py target/pilot/scored-v3`. The archived report includes the review decisions; do not overwrite the original snapshot.
