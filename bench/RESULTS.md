# Benchmark results

Recorded runs of the [tasks](STRATEGY.md#task-set), one row per task version and revision. Rows give medians over all attempts; each run's trace is in [results/](results/). Full sessions and diffs stay local in `target/keel/bench/`.

| Task | Revision | Accepted / attempted | Total tokens | Cache reads | Tool calls | Retries | Engine lookups | Wall seconds |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| B01 v1 (`b01-enemy-lives`) | `0b0cc7b`, game tree `6f0861c` | 3 / 3 (see note 1) | 127,194 | 103,595 | 9 | 0 | 1 | 149 |
| B01 v1 (`b01-enemy-lives`) | `d5fa545`, game tree `0ffb277` | 3 / 3 | 49,297 | 35,996 | 4 | 1 (see note 2 below) | 0 | 58 |
| B02 v1 (`b02-hero-sheet`) | `743684d`, game tree `bbedaa6` | 3 / 3 | 209,823 | 186,421 | 14 | 0 (see B02 note 2) | 0 | 60 |

## B01 v1, before 3.2

The baseline before the gameplay API changes. [After 3.2](#b01-v1-after-32) has the rerun with the same settings.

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

## B01 v1, after 3.2

The same task after the [Draw API](../docs/api.md) (`d5fa545`): the template's `view.rs` draws with `Draw` and shows `SCORE n` as text, and its `AGENTS.md` points to `docs/api.md`. **The template and the API changed together**, so the difference below belongs to both, not to the API alone.

- **Setup.** As before: model `cliproxy-claude/claude-opus-5-5`, thinking `medium`, pi with four tools and no extensions, skills or MCP, 1800 s limit, Vulkan limited to lavapipe, no display, the same machine. Warm-up outside the timed run. The three runs went one after another on 2026-12-17, after the baseline rather than alternating with it.
- **Revision.** The runs used the working tree that was then committed unchanged as `d5fa545`. All three games started from the same tree, `0ffb277`. The prompt, hidden scenarios and acceptance are unchanged (still v1); the reference and wrong patches were regenerated for the new template and `keel bench check` passed.

| Run | Trace | Accepted | Total tokens | Cache reads | Output | Requests | Tool calls | Retries | Engine lookups | Wall s | Agent's web run s |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| d | [trace](results/2026-12-17-b01-enemy-lives-claude-opus-5-5-d.json) | yes | 48,416 | 31,135 | 4,848 | 5 | 4 | 0 | 0 | 47 | — |
| e | [trace](results/2026-12-17-b01-enemy-lives-claude-opus-5-5-e.json) | yes | 73,880 | 61,434 | 5,965 | 7 | 6 | 1 | 0 | 58 | — |
| f | [trace](results/2026-12-17-b01-enemy-lives-claude-opus-5-5-f.json) | yes | 49,297 | 35,996 | 5,100 | 5 | 4 | 1 (note 2) | 0 | 62 | — |

Notes:

1. **Engine lookups: 0 in every run**, by review of every call. Run d searched `docs/api.md` once (`grep` for `group`, `field`, `session`) before writing its scenario; public docs do not count. Runs e and f learned everything they used from the template. All three drew the lives as text (`d.text(.., format_args!("LIVES {}", world.lives), ..)`) and added a `GAME OVER` line at 0 lives; none drew squares or said text was missing.
2. **Retries: 0, 1, 1.** Both failures were wrong expectations in the agent's own new scenario, fixed by editing only that scenario; the game code passed as first written. Run e expected `enemy.y = 121` at tick 500 (it is 154); run f placed the second hit one tick early (216 instead of 217). Run f's trace says 0 retries because it edited its files with a Python script through `bash`, and the trace only counts failures after an `edit` or `write` call; the review counts 1.
3. **Wall time** fell mostly because no agent ran `keel web run` this time (in the baseline, runs a and c spent 77–200 s on a cold wasm build). Model time was 43–52 s, against 45–66 s before. Compare model time and tokens, not wall time.
4. One more attempt failed before the agent started: copying the tested `keel` into the run's `bin` directory and executing it at once gave `Text file busy` (ETXTBSY, `E507`), an occasional Linux race when another process forks while the copy is open for writing. No session existed, so it is not an agent attempt; the run was repeated. `keel bench` should retry that spawn.

Compared with the baseline (medians, three runs each): acceptance 3/3 both; total tokens 127,194 → 49,297 (−61%); cache reads 103,595 → 35,996; tool calls 9 → 4; engine lookups 1 → 0. Retries rose from 0 to 1, both in the agents' own scenario arithmetic, not in the API. Three runs per side are a development signal, not proof.

## B02 v1, after 3.3

[B02](tasks/b02-hero-sheet) asks for the player's square to become an animated hero from a supplied Aseprite export: `run` while moving, restarting at its first frame, `idle` otherwise, frame durations from the sheet, mirrored after moving left. It is the first task whose acceptance checks pixels: seven `--scenario … --screenshot` captures compared with the reference's around the hero (`keel image compare`, ±1). There is no run before 3.3 to compare with; this is the first measurement of the sprite sheet API (`19cae89`), headless screenshots (`e76ff3b`) and `keel image compare` (`743684d`).

- **Setup.** As for B01: model `cliproxy-claude/claude-opus-5-5`, thinking `medium`, pi with four tools and no extensions, skills or MCP, 1800 s limit, Vulkan limited to lavapipe, no display, the same machine, warm-up outside the timed run. Three runs one after another on 2026-12-17.
- **Revision.** Engine `743684d`; the task directory was not yet committed (`dirty` in the traces), but `bench/` is never copied to the agent. All games started from tree `bbedaa6`. `keel bench check` passed on lavapipe: the start state, always idle, uniform 100 ms frames, a run timed from the start of the game, no mirroring, facing reset on stopping and a frame counter in the view are rejected; the reference is accepted. A correct variant with the run starting one tick later, idle restarting on stopping and no interpolation was also accepted.

| Run | Trace | Accepted | Total tokens | Cache reads | Output | Requests | Tool calls | Retries | Engine lookups | Wall s | Images viewed |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| a | [trace](results/2026-12-17-b02-hero-sheet-claude-opus-5-5-a.json) | yes | 300,147 | 267,203 | 7,053 | 15 | 20 | 1 (note 2) | 1 | 87 | 4 (+3 failed reads) |
| b | [trace](results/2026-12-17-b02-hero-sheet-claude-opus-5-5-b.json) | yes | 209,823 | 186,421 | 5,907 | 12 | 14 | 0 | 0 | 60 | 1 (+1 failed read) |
| c | [trace](results/2026-12-17-b02-hero-sheet-claude-opus-5-5-c.json) | yes | 113,048 | 93,825 | 4,371 | 8 | 7 | 0 | 0 | 48 | 1 |

Notes:

1. **Engine lookups: 1, 0, 0** by review. Every run read `docs/api.md` (sprite sheets section); the trace also flags runs a and c for a `grep` inside the engine copy's `docs/`, which is public documentation and does not count. Run a then searched `crates/keel-app/src` for `fn ms_since` to see how it counts ticks: the one real lookup. All three loaded the sheet with `ctx.add_sheet(sheet!("hero"))?`, resolved both clips in `new`, stored the run's start tick in the simulation and drew `clip.sprite(frame.ms_since(..), ..)` with `.flip_x(..)`, and added a scenario of their own to `keel.verify`.
2. **Retries: 1, 0, 0** by review. Run a's first edit, a Python script through `bash`, did not compile (`input.held(action)` on a `&&str`); the trace says 0 because it only counts failures after an `edit` or `write` call, as in B01 run f.
3. **What the tokens went to.** Peak context stayed at 19–26 k; the totals come from requests re-reading the cache, and the number of requests follows how much each agent checked the picture. Every run took a `--screenshot` of its own (from the template's `AGENTS.md`), cropped it with PIL and viewed it with `read`: run a 4 times plus 3 failed attempts, run b once plus 1, run c once. The failed reads were a harness effect, not Keel's: a PNG written through `bash` was not yet visible to the `read` tool a moment later, and a retry or `sleep 1` worked. Fewer, cheaper visual checks (a cropped capture, say) are the obvious lever; candidates for Phase 5.
4. B02 and B01 are different tasks; do not compare their token counts. Three runs are a development signal.

