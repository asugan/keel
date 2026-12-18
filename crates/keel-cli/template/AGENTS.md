# {{name}}

A game built with Keel. Every change must be checkable without anyone watching the screen.

## Before finishing any change

```sh
cargo fmt
keel verify
```

`keel verify` runs the checks in `keel.verify` and prints one JSON line. On failure read `failed[].excerpt`; open `failed[].log` only if that is not enough. Rerun one check by name: `keel verify coin`.

## Files

- `src/sim.rs`: state and rules, a `Simulation`. Fixed ticks, named `ACTIONS` and `SETTINGS`.
- `src/view.rs`: drawing, a `Game`. Reads the simulation each frame, draws it with `Draw` and maps keys to actions.
- `assets/sprites/NAME.png` + `NAME.json`: sprite sheets (Aseprite JSON Array export with tags), loaded with `sheet!("NAME")`.
- `assets/sounds/NAME.wav`: sounds, loaded with `ctx.add_sound(sound!("NAME"))?`, declared in the simulation's `SOUNDS` and played with `tick.play("NAME")`.
- `scenarios/*.scenario`: input at exact ticks plus expectations on state fields.

## Run

```sh
cargo run -q -- --ticks 600 --fields player,score          # headless JSON report, no window or GPU
cargo run -q -- --scenario scenarios/coin.scenario
cargo run -q -- --balance game.balance --ticks 60 --fields speed  # SPEED=200 in file; live windows watch it
cargo run -q -- --ticks 60 --screenshot target/shot.png    # draws the state after tick 60; no window
cargo run -q -- --scenario S --screenshot target/shot.png  # the end of a scenario, same
keel web run --bin {{name}} --screenshot target/web.png    # headless Chrome
keel image compare target/shot.png target/old.png --diff target/diff.png  # changed pixels (E407), magenta in the diff
```

## Rules

- Game state and rules go in the simulation; the view only draws. Never read the clock or use unseeded randomness: use `tick.dt32()` and `tick.rng`. Use `Circle`, `Rect` and `geom` instead of `f32::hypot`, `sin`, `cos` and `atan2`, which differ between desktop and browser.
- Register every field later ticks depend on in `inspect`. Check behaviour by asserting on fields, not with prints.
- Give each new behaviour a scenario, or a `Session` test in `src/sim.rs`, and add new scenario files to `keel.verify`. Scenario format: `keel-scenario 1`, optional `seed N` and `ticks N`, input lines `TICK +action -action` (mouse and touch: `+pointer@X,Y`, `pointer@X,Y`, `-pointer`), and `expect TICKS FIELD OP VALUE [within T]` checked after that many ticks (`expect 76 score = 1`, `expect 0..=end player.y >= 0`, `expect 90 @sound.coin = 1` for times played).
- Failures print `error[CODE]: file:line: message`. A failing expectation names the first failing tick. Use `--compare OTHER.scenario` to find where two runs first differ.
- The API (collision, drawing, text, cameras, sprite sheets, animation, sound, tests) is in `{{keel}}/docs/api.md`; read it instead of Keel's source. Error codes: `{{keel}}/docs/diagnostics.md`.
