# Diagnostics, error codes and exit status

Every Keel game (through `keel_app::launch`) and the `keel` command report failures the same way.

## What a failed run prints

- **stderr:** one line, `error[CODE]: message`. File errors name the file and line as `path:line:`. Where a name is probably a typo, the message suggests the closest one.
- **stdout:** one JSON line, the run's report, with `"error_code"` and `"error"` (both `null` on success). A run that fails before it has a report prints `{"schema":1,"error_code":…,"error":…}`.
- **exit status:** from the code's category (table below).

```text
$ mover --scenario walk.scenario
error[E402]: walk.scenario:14: expected speed = 91 at tick 120, got 90
$ echo $?
1
```

Successful runs print nothing on stderr.

Run `keel diagnose E402` for the meaning, original exit status and a next step. `keel diagnose failure.json` (or `keel diagnose -` for stdin) reads the failed run's stdout and includes its message. For `verify` this explains the top-level failure; pass individual `failed[].error_code` values to look up other failures. A successful lookup exits 0 and puts the original code in `code`, not `error_code`.

## Exit status

| Status | Codes | Meaning | What to do |
| ---: | --- | --- | --- |
| 0 | — | Success. | — |
| 1 | `E4xx` | The game ran and a check failed: an expectation, a replay checkpoint, a panic. | Fix the game, or update the scenario or replay if the change is intended. |
| 2 | `E1xx` | Bad command-line options. | Fix the command (`--help`). |
| 3 | `E2xx`, `E3xx` | The game's declarations or an input file are invalid. | Fix the named file or declaration. |
| 4 | `E5xx` | The environment failed: display, GPU, time, files, tools, browser. | The check did not run; fix the machine or retry. Not evidence about the game. |

## JSON

Reports start with `"schema":1`. Fields may be added without changing the number; it changes only when a field is removed, renamed or changes meaning. `keel web run` keeps the game's own report under `"report"` and reports the game's `error_code` as its own.

## `keel verify`

`keel verify` runs several checks and reports them as one run. Each failed check keeps its own code in `"failed"`. The run fails with the first failure in the file that is about the project; environment failures (`E5xx`) decide the exit status only when nothing else failed, because those checks did not run. The stderr line names the check and its line in `keel.verify`, plus how many other checks failed:

```text
error[E404]: keel.verify:7: check "test": cargo exited with status 101 (1 more failed check: scenario)
```

## Verbose output

`--verbose` (`-v`, or `verbose` in a page URL) adds `keel:` lines on stderr. `keel verify -v` names each check as it starts and gives its time. For a game run, `-v` shows what was loaded (seed, tick rate, settings, content), every failed expectation, the `--compare` result, checkpoints matched and the elapsed time; in a window also the GPU, surface, first-frame time and skipped frames. It also shows wgpu's warnings. `KEEL_LOG=info|debug|trace` shows more of wgpu's log, with or without `--verbose`. Stdout is unchanged. `keel web run -v` passes the game's notes through as `page log: keel: …` lines.

## Codes

Codes never change meaning. Messages may be reworded; match on the code, not the text. In Rust: `keel_core::Code` (`Code::EXPECT_FAILED`), `SimError::code()`, `Diagnostic`.

### E1xx — usage (exit 2)

| Code | Name | Meaning |
| --- | --- | --- |
| E101 | `UNKNOWN_OPTION` | An option, command or argument that does not exist. The closest option is suggested. |
| E102 | `BAD_OPTION_VALUE` | An option without its value, or with one that does not parse (also an unknown `keel web build --example`). |
| E103 | `OPTION_CONFLICT` | Options that cannot be used together (`--scenario` with `--replay`), are missing a required partner, or are not available here (files in a browser). |
| E104 | `DESTINATION_EXISTS` | `keel new` into a path that exists and is not an empty directory. Choose a new directory; nothing was written. |

### E2xx — game definition (exit 3)

| Code | Name | Meaning |
| --- | --- | --- |
| E201 | `TOO_MANY_ACTIONS` | More than 64 actions in `Simulation::ACTIONS`. |
| E202 | `BAD_ACTION_NAME` | An empty action name, one with whitespace or `@`, or `pointer`/`pointerN`, which name pointers in replays and scenarios. |
| E203 | `DUPLICATE_ACTION` | An action declared twice. |
| E204 | `UNKNOWN_ACTION` | An action name the simulation does not declare: in a replay or scenario, a key binding or `Session::press`. |
| E205 | `UNDECLARED_SETTING` | A setting read or passed that `Simulation::SETTINGS` does not declare. |
| E206 | `BAD_SETTING` | A setting value that does not parse as the type the simulation reads or fails `Setup::setting_checked` validation. |
| E207 | `PAST_TICK` | Input scheduled for a tick that has already run. |
| E208 | `ZERO_TICK_RATE` | A tick rate of zero. |
| E209 | `BUILD_FAILED` | `keel web build`: cargo, wasm-bindgen or wasm-opt failed. Compiler errors are on stderr above the line. |
| E210 | `UNKNOWN_ASSET` | The game asks a sprite sheet for a clip it does not have (`sheet.clip("running")`). The message names the sheet's file, suggests the closest clip and lists them all. |
| E211 | `BAD_POINTER` | Pointer input in code for pointer number 4 or more (`keel_core::MAX_POINTERS`), or at a position that is not finite (`session.pointer_down(9, …)`). Pointers in replay and scenario files are checked as they are read (`E302`, `E303`). |
| E212 | `BAD_SOUND_NAME` | `Simulation::SOUNDS` with an empty name, one with whitespace, `@` or `.`, a name declared twice or more than 64 names; or a game that loads the same sound twice (`ctx.add_sound`). |
| E213 | `UNKNOWN_SOUND` | A sound name the simulation does not declare: `tick.play("shoot")` (a panic, reported as `E403` in a run), `@sound.shoot` in a scenario (`E303`), `Session::played`, or a sound file the game loads. Also a declared sound the game loads no file for. The closest declared name is suggested. |

### E3xx — input files (exit 3)

| Code | Name | Meaning |
| --- | --- | --- |
| E301 | `READ_FAILED` | A replay, scenario, `--balance` or `--compare` file, `keel verify --file`, image or build output that cannot be read. |
| E302 | `BAD_REPLAY` | A replay that does not parse. The line is named. |
| E303 | `BAD_SCENARIO` | A scenario that does not parse, or an expectation that cannot be checked (unknown field, a group instead of a field, an incomparable value). |
| E304 | `CONTENT_MISMATCH` | A replay recorded, or a scenario written, for another content revision than the one loaded. |
| E305 | `INPUT_AFTER_END` | Replay input at or after the replay's last tick. |
| E306 | `CHECK_AFTER_END` | A replay checkpoint after the replay's end. |
| E307 | `UNKNOWN_FIELD` | A `--fields` name that matches no registered field or group. |
| E308 | `BAD_VERIFY` | `keel verify` found no `keel.verify` in the current directory or its parents, or the file does not parse. The line is named. |
| E309 | `BAD_TASK` | A `keel bench` task directory without `prompt.md` or `accept.verify`, with an `accept.verify` or `project` file that does not parse, or whose `setup.patch` (or, for `keel bench check`, `reference.patch` or a `wrong-*.patch`) does not apply. `keel bench check` also needs a `reference.patch`. |
| E310 | `BAD_SESSION` | An agent session log that `keel bench` cannot read as a trace: not JSON lines, no session header, or no session file at all. |
| E311 | `BAD_ASSET` | An image or sprite sheet the game loads is invalid: a PNG that does not decode or is larger than 2048×2048, JSON that does not parse, or metadata outside the [export contract](asset-pipeline.md): an empty or out-of-bounds rectangle, a rotated or trimmed frame, a missing or zero duration, `meta.image` or `meta.size` not matching the PNG, a clip without a name, named twice, out of range or not played `forward`; or a sound that is not a WAV file Keel plays (compressed, more than two channels, a rate outside 8–192 kHz, a truncated chunk, no samples). The file, line and field are named. |
| E312 | `BAD_IMAGE` | `keel image compare`: a PNG that does not decode, two images of different sizes, or a `--region` that is empty or reaches outside the image. The file and the sizes or region are named. |
| E313 | `BAD_BALANCE` | A `--balance` file is empty or a line is not `NAME=VALUE` or repeats a name. Unknown settings and invalid values use E205 and E206. |
| E314 | `BAD_REPORT` | `keel diagnose`: not a failed schema 1 report with a known code and message. `keel inspect`: malformed or failed game report, missing checkpoint or state, or incompatible snapshots. Capture both with `--fields '*'` and the same seed, settings, tick rate and content, earlier tick first. |

### E4xx — a check failed (exit 1)

| Code | Name | Meaning |
| --- | --- | --- |
| E401 | `DIVERGED` | Playing a replay or scenario back did not reproduce a `check` line: one of the ticks in the named range ran differently. Find the tick with `--compare`; if the change is intended, record again. |
| E402 | `EXPECT_FAILED` | A scenario expectation did not hold, or the run ended before it was checked. The earliest failure is named; the report lists all of them. |
| E403 | `PANICKED` | The simulation panicked. The message names the tick and the source location. A headless run with `--record` writes a replay that ends with that tick and reproduces the panic. |
| E404 | `CHECK_FAILED` | A `keel verify` check exited unsuccessfully without a Keel report of its own (a failed `cargo test`, say). The report's `excerpt` holds the log lines that explain it; the whole output is in `log`. A check that prints a Keel report fails with that report's code instead. |
| E405 | `REJECTED` | `keel bench run`: the agent finished, but its result failed the task's acceptance checks. The trace is still written; `failed` names the checks. |
| E406 | `WEAK_ACCEPTANCE` | `keel bench check`: a task's acceptance passed its starting state or a `wrong-*.patch`, or failed its `reference.patch`. `cases` in the report says which; each case's `accept.log` names the checks. |
| E407 | `IMAGE_MISMATCH` | `keel image compare`: pixels in the region differ by more than `--tolerance` on some channel. The message gives the count, the largest difference and the first pixel (row by row) with both values; the report adds `bounds`, and `--diff PATH` shows them in magenta. |
| E408 | `UI_BOUNDS` | A marked UI box is empty, outside the viewport or overlaps another marked box. Headless capture keeps the full PNG and reports the first violation in pixels. |

### E5xx — environment (exit 4)

| Code | Name | Meaning |
| --- | --- | --- |
| E501 | `NO_DISPLAY` | No display (`DISPLAY`/`WAYLAND_DISPLAY`), or the event loop could not start or failed. |
| E502 | `WINDOW_FAILED` | The window or canvas could not be created. |
| E503 | `NO_ADAPTER` | No GPU adapter. Try `WGPU_ADAPTER_NAME=llvmpipe`, or a browser with WebGPU or WebGL2. |
| E504 | `GPU_FAILED` | The GPU failed: device, surface, validation, memory or readback. |
| E505 | `TIMED_OUT` | The frames, ticks or browser report did not arrive in time (`--timeout`), or a `keel verify` check ran past its `timeout` and was stopped with the processes it started. |
| E506 | `WRITE_FAILED` | A replay, screenshot, `keel image compare --diff` image or build output could not be written. |
| E507 | `MISSING_TOOL` | A required tool is missing or the wrong version: cargo, the wasm32 target, wasm-bindgen, Chrome, or the program a `keel verify` check runs. The message says how to install it. |
| E508 | `BROWSER_FAILED` | The browser exited early, the page sent a bad report, or the local server could not start. |
| E509 | `AGENT_FAILED` | `keel bench run`: the agent could not start, exited unsuccessfully or left no session log (no model access, say). Its output is in `agent.err` in the run directory. |
| E510 | `BENCH_SCOPE` | The benchmark could not establish its systemd memory limits or stopped without a report. Check `systemctl --user status`, cgroup v2 memory controls and the journal for an OOM kill. |
| E511 | `TOKEN_LIMIT` | `keel bench run --max-tokens N`: the agent's session passed N total tokens (cache reads included) and was stopped. The check runs between requests, so the last request may overshoot. Its result is still checked and `trace.json` is written. |
