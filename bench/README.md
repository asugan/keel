# Agent benchmarks

How much does it cost an agent to get a verified change into a Keel project? `keel bench run` gives a fresh agent session one task in a clean copy of the project, checks the result with tests the agent never saw and writes a trace: prompt, model, starting context, tokens, time, every tool call, checks run, retries and the acceptance result. This is the measurement behind the [roadmap](../docs/roadmap.md)'s Phase 2 exit and the token targets in the [report](../docs/agent-native-report.md#5-prove-savings-against-other-engines).

```sh
cargo run -q -p keel-cli -- bench run bench/tasks/mover-dt -v \
  --env VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json --env WGPU_BACKEND=vulkan
```

Only `keel bench run` defaults to `--model cliproxy-openai/gpt-6-luna --thinking xhigh`. Pass either flag to override it for one benchmark. This does not change interactive pi sessions.

The two `--env` settings hide the hardware GPU: the Vulkan loader sees only Mesa's software driver (lavapipe), so render tests still run, on the CPU. Every run is also without a display.

## Resource limits

`bench run` and `bench check` set `CARGO_BUILD_JOBS=1` for builds in the benchmark, including the warm-up. On Linux hosts booted with systemd, each invocation runs in a separate user scope: memory reclaim starts at 3 GiB, the hard memory cap is 5 GiB, swap is capped at 256 MiB and CPU time at 150% of one core. The budget covers the entire process tree, not each process separately. An in-scope OOM kills the group. If systemd cannot apply the limits, the benchmark fails with E510 instead of retrying unbounded. Other hosts get the Cargo setting only.

Run one benchmark at a time: separate invocations have separate budgets. Building the CLI itself with `cargo run` happens before the scope starts; use `cargo run -j 1` for a cold CLI build. Ordinary `keel verify`, `bench trace` and interactive pi sessions are unchanged.

## What a run does

1. **Copy.** Every tracked and untracked, not ignored, file of the project except this `bench/` directory goes to the work directory (`$TMPDIR/keel-bench/TASK`, or `--work`). Its `target/` is kept between runs so builds stay warm. For `project` = `keel new NAME`, `WORK-keel` contains the crates, Cargo workspace files, Rust toolchain and API/diagnostics docs only. The work directory gets a game depending on that searchable copy, without benchmark plans or results. `setup.patch` is applied next, and this `keel` binary is copied to `WORK-bin`, which is first on `PATH` for the warm-up, the agent and acceptance, so `keel verify` is the revision under test, not an installed one.
2. **Warm up.** `keel verify` runs once in the copy. It compiles everything the agent's own checks need, so the agent's time is not dominated by a cold build. Its report is saved as `before`; for a bug-fix task it shows the failure the agent has to find. Then the copy becomes a git repository with a single commit, so the history shows no hint and files the first build settles (a new game's `Cargo.lock`) are not counted as the agent's. That commit is also `refs/bench/start`; its tree hash, `start_tree`, is the same for the same starting files.
3. **Agent.** `pi -p` runs the prompt in the copy with a new session under the run directory and without extensions, skills, prompt templates or MCP: four tools (`read`, `bash`, `edit`, `write`) plus the global and project `AGENTS.md`. `DISPLAY`, `WAYLAND_DISPLAY` and the variables of a parent pi session are removed. The agent gets `--timeout` seconds (default 1800).
4. **Accept.** All changes are staged and saved as `changes.diff`. The task's `accept.verify` and `accept/` are copied in and run with the `keel` binary that started the run, not the agent's copy.
5. **Trace.** `trace.json` combines the session (see below) with the run: task, base commit, whether the project had uncommitted changes, `project` (`copy`, or `keel new` with the game's name and the engine copy), `start_tree`, environment, warm-up time, wall time, the agent's exit status, changed files, `engine_lookups` and acceptance.

Stdout gets one JSON line: accepted or not, the failed acceptance checks, tokens, requests, tool calls, retries, wall time and the trace path. A rejected result exits with `E405`, an agent that fails or leaves no session with `E509`, a timeout with `E505`. After acceptance, the runner writes `trace.json` even for a missing or malformed session. Use `outcome` for scoring; `accepted` only describes the hidden checks, which can pass even after a timeout. Missing session costs are unknown. Check logs and captures are copied to `logs/` and `captures/` in the run directory.

`--max-tokens N` is an optional **soft stop**, not a spending guarantee. Every two seconds and again on exit the runner sums usage from readable Pi sessions, cache reads included. Over N means `token_limit` (E511), even for a passing diff. Delayed writes, incomplete logs and calls already in flight can exceed N. See the [6A preflight](pilot/README.md) before launching scored runs.

The run directory (`target/keel/bench/TASK/UNIX_TIME`, or `--out`) holds `trace.json`, `session/*.jsonl` (the full conversation), `agent.out` (the final answer), `agent.err`, `before.log`, `accept.log` and `changes.diff`.

The generic trace's `retries` is a heuristic, not a verified count. The [6A v3 protocol](pilot/README.md) reviews failed calls independently of the edit tool, audits every response and separates infrastructure failures from game results.

## A task

```text
bench/tasks/NAME/
  prompt.md        the prompt, verbatim. Write it like a user would, without the answer.
  project          optional: `keel new NAME` or `starter NAME` (see below)
  setup.patch      optional: applied to the copy first (`git apply`), e.g. to plant a bug
  accept.verify    keel-verify file of acceptance checks, run from the copy's root
  accept/          optional: files those checks need, copied to accept/
  reference.patch  a known-good solution, applied to the starting state
  wrong-*.patch    plausible wrong solutions
```

`starter NAME` copies git-listed files from `bench/starters/NAME/project/`, runs optional `warm.verify` before timing and overlays shared `accept/` before the task's own acceptance files. `lookups` lists candidate source markers. The runner does not prepend its CLI to the starter agent's PATH. See [Phaser](starters/phaser/README.md). Workspace copying is not an OS sandbox: shell access still needs isolation for a scored campaign.

Acceptance should hold any correct solution and reject wrong ones: run the project's own checks, add hidden checks for what the visible ones do not cover, and protect the files a solution must not change with `git diff --exit-code --stat refs/bench/start -- PATHS`. Before trusting a task, and again on each revision a task runs against, check that:

```sh
cargo run -q -p keel-cli -- bench check bench/tasks/NAME
```

It prepares the work directory as a run does, without the warm-up or an agent, and runs acceptance on the starting state, on `reference.patch` and on each `wrong-*.patch`. It fails with `E406` unless only the reference passes, and with `E309` if a patch no longer applies (a template or engine change: version the task). `cases` lists each result and its failed checks; logs go to `target/keel/bench/NAME/check/CASE/`.

| Task | What the agent gets | What acceptance requires |
| --- | --- | --- |
| [mover-dt](tasks/mover-dt) | "the box barely moves when I hold an arrow key" | `mover`'s step multiplies by `dt` twice. The fix must make the project's `keel verify` pass, pass a hidden scenario with diagonal, up and left movement and a wall, and leave the engine, tools, `keel.verify` and `mover.scenario` unchanged. Scaling only the input and leaving the drift per tick fails both scenarios. |
| [b01-enemy-lives](tasks/b01-enemy-lives) | A fresh `keel new` game and a feature request: an enemy patrolling x 160, three lives, a reset to the start on contact, no movement at 0 lives, lives on screen, fields `lives`, `enemy.x` and `enemy.y`. | The game's own `keel verify` and its original fmt, clippy and test checks pass, `coin.scenario` as it was at the start passes (additions are fine), and four hidden scenarios hold: the enemy patrols without input, contact costs exactly one life and resets the player, a second and third contact cost one each and 0 lives stops the player, standing two units beside the enemy costs nothing. Tolerances allow either update order and either turn-around rule. A stationary enemy, a life lost every tick without a reset, an enemy that hits only once and a moved coin with a weakened coin scenario are rejected. |
| [b02-hero-sheet](tasks/b02-hero-sheet) | A fresh `keel new` game with a supplied Aseprite export (`assets/sprites/hero.png` and `hero.json`, a 5×2 grid, `idle` at 400/100/400/100 ms and `run` at 60/120 ms) and a request: draw the hero instead of the square, centred, one unit per pixel; `run` while moving, restarting from its first frame, `idle` otherwise, frames as long as the sheet says; mirrored after moving left; fields `player.running` and `player.facing_left`. | The game's own and original checks pass, the sheet is unchanged, a hidden scenario checks running and facing, and seven `--scenario … --screenshot` captures match the reference's in a 60×60 square around the hero (`keel image compare`, ±1): idle, three points of a run (one where 100 ms frames would differ, one after the loop), running left, stopped facing left and a restarted run. The sample times allow a run start one tick later and an idle clip restarted on stopping. Always idle, uniform 100 ms frames, a run timed from the start of the game, no mirroring, facing that resets on stopping and a frame counter in the view are rejected. |
