# Agent benchmarks

How much does it cost an agent to get a verified change into a Keel project? `keel bench run` gives a fresh agent session one task in a clean copy of the project, checks the result with tests the agent never saw and writes a trace: prompt, model, starting context, tokens, time, every tool call, checks run, retries and the acceptance result. This is the measurement behind the [roadmap](../docs/roadmap.md)'s Phase 2 exit and the token targets in the [report](../docs/agent-native-report.md#5-prove-savings-against-other-engines).

```sh
cargo run -q -p keel-cli -- bench run bench/tasks/mover-dt -v \
  --model cliproxy-claude/claude-opus-5-5 --thinking medium \
  --env VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json --env WGPU_BACKEND=vulkan
```

The two `--env` settings hide the hardware GPU: the Vulkan loader sees only Mesa's software driver (lavapipe), so render tests still run, on the CPU. Every run is also without a display.

## What a run does

1. **Copy.** Every tracked and untracked, not ignored, file of the project except this `bench/` directory goes to the work directory (`$TMPDIR/keel-bench/TASK`, or `--work`). Its `target/` is kept between runs so builds stay warm. The copy becomes a git repository with a single commit, after `setup.patch` is applied, so the history shows no hint. That commit is also `refs/bench/start`.
2. **Warm up.** `keel verify` runs once in the copy. It compiles everything the agent's own checks need, so the agent's time is not dominated by a cold build. Its report is saved as `before`; for a bug-fix task it shows the failure the agent has to find.
3. **Agent.** `pi -p` runs the prompt in the copy with a new session under the run directory and without extensions, skills, prompt templates or MCP: four tools (`read`, `bash`, `edit`, `write`) plus the global and project `AGENTS.md`. `DISPLAY`, `WAYLAND_DISPLAY` and the variables of a parent pi session are removed. The agent gets `--timeout` seconds (default 1800).
4. **Accept.** All changes are staged and saved as `changes.diff`. The task's `accept.verify` and `accept/` are copied in and run with the `keel` binary that started the run, not the agent's copy.
5. **Trace.** `trace.json` combines the session (see below) with the run: task, base commit, whether the project had uncommitted changes, environment, warm-up time, wall time, the agent's exit status, changed files and acceptance.

Stdout gets one JSON line: accepted or not, the failed acceptance checks, tokens, requests, tool calls, retries, wall time and the trace path. A rejected result exits with `E405`, an agent that fails or leaves no session with `E509`, a timeout with `E505`. The trace is written in each case where a session exists.

The run directory (`target/keel/bench/TASK/UNIX_TIME`, or `--out`) holds `trace.json`, `session/*.jsonl` (the full conversation), `agent.out` (the final answer), `agent.err`, `before.log`, `accept.log` and `changes.diff`.

## A task

```text
bench/tasks/NAME/
  prompt.md       the prompt, verbatim. Write it like a user would, without the answer.
  setup.patch     optional: applied to the copy first (`git apply`), e.g. to plant a bug
  accept.verify   keel-verify file of acceptance checks, run from the copy's root
  accept/         optional: files those checks need, copied to accept/
```

Acceptance should hold any correct solution and reject wrong ones: run the project's own checks, add hidden checks for what the visible ones do not cover, and protect the files a solution must not change with `git diff --exit-code --stat refs/bench/start -- PATHS`. Before trusting a task, apply `setup.patch` by hand and check that the acceptance fails, then try a plausible wrong fix and check that it is caught.

| Task | What the agent gets | What acceptance requires |
| --- | --- | --- |
| [mover-dt](tasks/mover-dt) | "the box barely moves when I hold an arrow key" | `mover`'s step multiplies by `dt` twice. The fix must make the project's `keel verify` pass, pass a hidden scenario with diagonal, up and left movement and a wall, and leave the engine, tools, `keel.verify` and `mover.scenario` unchanged. Scaling only the input and leaving the drift per tick fails both scenarios. |

## Trace fields

`keel bench trace SESSION.jsonl [--out PATH]` computes the session part for any pi session, including interactive ones.

| Field | Meaning |
| --- | --- |
| `prompt`, `model`, `thinking` | The first user message and the model and thinking level selected. |
| `context` | Characters of each system prompt section and of the tool schemas, the tools offered and characters injected by extensions. A fresh session's fixed cost. |
| `tokens` | Provider usage summed over all requests: `input` (uncached), `cache_read`, `cache_write`, `output`, `total`, and `peak_context`, the largest single prompt. |
| `requests`, `stops` | Model requests and their stop reasons. |
| `elapsed_ms`, `model_ms`, `tool_ms` | From the prompt to the last message; time spent in model requests and in tools. `wall_ms` (run only) is the agent process from start to exit. |
| `tool_calls`, `tools`, `calls` | Calls in total, per tool and one by one: input (first 300 characters), check kind, duration, error and result size. |
| `result_chars` | Characters tool results added to the context. |
| `checks` | Shell commands that check the project, by kind (`verify`, `test`, `run` for `--scenario`/`--replay`/`--ticks`/`--compare`, `build` for build, clippy and fmt), with runs and failures. |
| `retries` | Failed checks after the agent's first successful edit. Failures before it reproduce the problem; failures after it are attempts that did not work yet. |
| `tool_errors` | Every tool call that returned an error, checks included. |
| `files` | Files read and edited through the file tools. `changes` (run only) is what the diff says, including shell edits. |

Token totals are the provider's numbers. Characters are not tokens; divide by about four for English text and code when estimating.

## Results

Traces worth keeping are copied to `bench/results/` as `DATE-TASK-MODEL.json`, with the session log and the diff left in `target/`. Compare runs of the same task, model and thinking level; a single run is an example, not a benchmark.
