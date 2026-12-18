# Phase 5.7 — interface cost

Keep the CLI as the default. In a five-query session where the agent already knows the commands, neither direct MCP nor a loaded skill saved tokens. They would have to avoid discovery or mistakes worth at least 236 or 206 tokens respectively to break even here. This is a transcript comparison, **not** provider usage, a Pi session or evidence about acceptance rates.

| Fixture | Reply text | CLI | CLI + loaded Pi skill | Direct MCP |
| --- | ---: | ---: | ---: | ---: |
| Last Ember `ca7ad3e`, `score`, `level,xp` | 956 | 1,037 | 1,243 | 1,273 |
| Synthetic `mover` project, `box`, `box.x,box.y` | 1,166 | 1,249 | 1,455 | 1,485 |

From Keel `4aa043c`, map files, search, summarize the later report, diff selected fields and explain E402. The MCP SDK initialized a real stdio server, listed its tools and returned identical text to CLI stdout on 10/10 calls. The skill uses the CLI transcript unchanged. Separate probes for a non-report, stdin as a code and an unknown code returned tool errors and aren't charged.

`compare.py` counts `o200k_base` once per reply (including newline), compact JSON call (`name`, `arguments`) and setup component:

- Bash calls: 81 / 83 tokens. Existing Bash and Read schemas, project instructions and shared prompt scaffolding are common to all three setups and excluded. No CLI help reads assumed.
- Pi skill: 62 for the Pi 1.10-style XML entry alone when advertised, plus 29 for Read and 115 for the full Markdown when loaded. Absolute checkout paths affect these numbers.
- MCP: 219 for one array of directly exposed `mcp__keel__*` names, descriptions and parameter schemas, plus 98 / 100 for calls. No separate server instructions. Not Pi's default codemode exposure. Excludes transport, provider framing, repeated context and caching.

## Reproduce

Run from the Keel root after `./dev verify`, with `uv` and Python 3.11+. The synthetic root is just input to `context`, not a buildable game.

```sh
root=$PWD
export PATH="$root/target/debug:$PATH"
d=$(mktemp -d "$root/target/keel/interfaces-XXXXXX")
mkdir "$d/src" "$d/scenarios"
cp crates/keel-app/examples/mover.rs "$d/src/main.rs"
cp crates/keel-app/examples/mover*.scenario "$d/scenarios"
cp crates/keel-app/Cargo.toml keel.verify "$d"
(
  cd "$d" || exit 1
  mover="$root/target/debug/examples/mover"
  "$mover" --ticks 60 --fields '*' >before.json
  "$mover" --ticks 90 --fields '*' >after.json
  uv run "$root/bench/interfaces/compare.py" box box.x,box.y
)
```

For Last Ember use a clean game archive instead, with its matching native binary. Run `--scenario scenarios/level.scenario --record level.replay`, then `--replay level.replay --ticks N --fields '*'` at 1039 and 1040 into `before.json` and `after.json`. Pass `score level,xp` to the script. The selected changes were level 1 → 2 and XP 4 → 0.

Both integrations are opt-in. From a trusted game root with the current `keel` on PATH, use `pi --skill "$root/bench/interfaces/keel"` or point a stdio client at `uv run /absolute/path/to/bench/interfaces/server.py` (server name `keel`, exposure `direct` for this comparison). The server offers only context, inspect of local reports and diagnosis by code. Neither integration is installed by the benchmark or shipped with games.
