# Plan: teach `keel docs` how to test and tune a game

**Status:** proposed. Start with `scenario` before Last Ember. Use experience building the game to decide when to add the other topics.

During the [Phase 3 exit test](agent-native-report.md#phase-3-exit-test), a fresh agent tried `keel docs scenario` and got `E102`. It finished the game, but the lookup could have answered a common question directly: how do I turn a sequence of inputs into a repeatable test?

## 1. Ship `scenario` first

- [ ] Make `keel docs scenario` explain the header, seed, tick count, input presses and releases, and `expect TICKS FIELD OP VALUE`. List supported operators, `within`, inclusive ranges and `end`. Distinguish input tick 0 from the initial state and explain how to discover field names with `--fields`.
- [ ] Make `keel docs scenario --example` return a complete scenario in the JSON `example` field, without Markdown fences or shell commands. Put the run command in the summary. Use the [starter coin scenario](../crates/keel-cli/template/scenarios/coin.scenario) as the reference, not an invented game API.
- [ ] Test the exact returned text in a fresh `keel new` game. Save it as `scenarios/walk.scenario` and run `cargo run -q -- --scenario scenarios/walk.scenario`. Change the expected score at tick 76 to 0 and check that the failure reports `E402`, the line, tick and actual score.

Illustrative output for the example field:

```text
keel-scenario 1
seed 1
ticks 150
0 +right
120 -right
expect 60 player.x = 200
expect 0..=75 score = 0
expect 76 score = 1
expect end player.x = 314
```

## 2. Extend lookup without breaking Rust examples

- [ ] Keep the existing offline, version-matched JSON interface. Include new topics in the index, typo suggestions and unique-key tests. Target fewer than 300 tokens for a basic lookup.
- [ ] Generalize the [topic reader](../crates/keel-cli/src/docs.rs), which currently looks for a Rust fence. Select the example block belonging to each topic, never the next topic's block. Only strip hidden rustdoc setup lines from Rust. Preserve comments and whitespace in file examples.
- [ ] Keep Rust doctests. Exercise non-Rust examples with the actual game or CLI in existing verification checks, not just string comparisons. Reuse tested fixtures where possible. Run `cargo fmt --all` and `./dev verify`, including `new-project`.

## 3. Follow-up topics during Last Ember

Each row is a separate change. Prioritize observed failures or repeated searches rather than adding all topics at once.

| Priority | Lookup | Question to answer | Check the example by… |
| --- | --- | --- | --- |
| High | `keel docs replay` | How do I record and reproduce a bug? Explain `--record`, `--replay`, checkpoints and the difference between a replay and an assertion. | Recording a run and replaying it with matching checkpoints. |
| High | `keel docs balance` | How do I tune settings without rebuilding? Explain `NAME=VALUE`, `--balance`, startup vs live reload, invalid edits and replay restrictions. | Running one binary twice with the same input and different speeds, then checking the resulting positions. |
| Medium | `keel docs verify` | How do I add a scenario to `keel.verify`, read a failure and rerun one named check? | Running a temporary check file with a passing case and a deliberately failing one. |
| Medium | `keel docs compare` | Which tick and fields changed first? Show which file is the baseline in `--compare ORIGINAL`. | Comparing identical inputs, then moving one input and checking the first differing tick and fields. |

**Compatibility:** `balance` is already an alias for `simulation` in [api.md](api.md). When adding a dedicated topic, transfer the alias rather than registering it twice. Keep `settings` and `setting_checked` discoverable and point from the new topic to the simulation API.

## 4. Use agent traces to set priorities

After a fresh-agent run, look for failed lookups, repeated documentation reads and engine source searches. Record the question the agent was trying to answer. For a changed topic, repeat a comparable task with the same model and settings; compare failed calls, extra reads, uncached tokens and acceptance. A shorter trace is only an improvement if the game still passes independent checks. One failed lookup motivates the first topic; it does not establish token savings.
