# Benchmark results

Recorded runs of the [tasks](STRATEGY.md#task-set), one row per task version and revision. Rows give medians over all attempts; each run's trace is in [results/](results/). Full sessions and diffs stay local in `target/keel/bench/`.

| Task | Revision | Accepted / attempted | Total tokens | Cache reads | Tool calls | Retries | Engine lookups | Wall seconds |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| B01 v1 (`b01-enemy-lives`) | `0b0cc7b`, game tree `6f0861c` | 3 / 3 (see note 1) | 127,194 | 103,595 | 9 | 0 | 1 | 149 |

## B01 v1, before 3.2

The baseline before the gameplay API changes. Rerun it after the change with the same settings and compare.

- **Setup.** Model `cliproxy-claude/claude-opus-5-5`, thinking `medium`, pi with four tools and no extensions, skills or MCP, 1800 s limit. Vulkan limited to lavapipe (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json`, `WGPU_BACKEND=vulkan`), no display. AMD Ryzen 5 1500X (4 cores), Linux 6.17. Warm-up outside the timed run; the three runs went one after another on 2026-12-17.
- **Revision.** Generator `0b0cc7b`. The working tree also had the uncommitted `keel bench` changes that add generated-game tasks; the template, `keel-app`, `keel-render` and the game-facing parts of `keel-core` match `0b0cc7b`. All three games started from the same tree, `6f0861c`.

| Run | Trace | Accepted | Total tokens | Cache reads | Output | Requests | Tool calls | Retries | Engine lookups | Wall s | Agent's web run s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a | [trace](results/2026-12-17-b01-enemy-lives-claude-opus-5-5-a.json) | yes | 127,194 | 103,595 | 6,567 | 10 | 9 | 0 | 1 | 290 | 200 |
| b | [trace](results/2026-12-17-b01-enemy-lives-claude-opus-5-5-b.json) | yes (note 1) | 57,479 | 44,171 | 5,076 | 6 | 5 | 0 | 1 | 54 | — |
| c | [trace](results/2026-12-17-b01-enemy-lives-claude-opus-5-5-c.json) | yes | 173,169 | 150,352 | 7,225 | 12 | 13 | 0 (note 2) | 2 | 149 | 77 |

Notes:

1. Run b's trace says `accepted: false`: the first acceptance file required `scenarios/coin.scenario` to be unchanged, and the agent had added an expectation to it (`lives = 3` throughout), keeping every original line. That check rejected a correct solution. Acceptance now runs the coin scenario as it was at `refs/bench/start` instead, so adding to it passes and weakening it fails (`wrong-coin-edited.patch`). Before any result was recorded, the three runs' `changes.diff` were judged again with the corrected acceptance; all three pass. The prompt and hidden scenarios did not change, so this is still v1. Runs a and c passed both versions.
2. The trace counts one retry for run c. That call was a deliberate negative check: the agent changed an expectation in a copy of its scenario to confirm that it fails. No change was retried.
3. Engine lookups were found by reviewing every call. Run a's trace says 0 because it was recorded before `engine_lookups` matched a plain `cd` into the engine directory; the review counts 1. Every lookup had the same purpose: to find out whether Keel can draw text, for "show the remaining lives on screen" (a: `grep` for text, sprite, rect and glyph functions; b: `grep` for `text`, `rect` and `digit`; c: the public items of `keel-app` and `keel-render`). All three agents settled on small squares, one per life, and said that Keel has no text drawing.
4. Wall time depends mostly on whether the agent checks the web build. Runs a and c ran `keel web run`, a cold wasm build that took 200 s and 77 s, 69% and 51% of their wall time. Model time was 45–66 s in every run.
5. Each agent wrote its own scenario, added it to `keel.verify` and passed `keel verify` on its first full run. All three registered the direction as `enemy.vy` beside `enemy.x` and `enemy.y`, because later ticks depend on it.

What to look for after 3.2: whether the public API answers "how do I draw a number or text" without a search of the engine source (lookups to 0), and whether the token median falls without lowering acceptance. Three runs per side are a development signal; compare medians, not single runs.
