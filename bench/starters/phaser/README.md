# Phaser starter

The Phaser 4 / TypeScript counterpart of the `keel new` coin game, for the
[cross-engine pilot](../../../docs/sprint-6a.md). Same 320×180 field, 12-unit
player at (80, 90) moving 120 units per second, 8-unit coin at (240, 90),
`SCORE n` text, arrow keys and WASD. Keel's own `coin.scenario` passes
against it unchanged through `accept/scenario.mjs`.

- `project/`: what the agent gets (Vite, TypeScript, Playwright with the
  installed Chrome). `src/testing.ts` is the test adapter: with `?test` the
  browser no longer drives the loop and `window.harness.step(n)` runs steps of
  exactly 1/60 s; `state()` returns the scene's `inspect()` fields, the same
  names as the Keel game's inspected fields.
- `warm.verify`: `npm ci` from npm's cache and the project's `npm run verify`,
  outside the agent's time.
- `accept/`: hidden tools shared by Phaser tasks. `scenario.mjs` runs a
  `keel-scenario 1` file against `accept/dist` in headless Chrome over the
  DevTools protocol, without the project's packages; `original-tests.sh` runs
  the starter's type check and tests as they were at `refs/bench/start`.
- `lookups`: `node_modules/phaser`; `docs/`, `README`, `skills/` and `types/`
  count as public documentation.

Regenerate `package-lock.json` only for a new task version.
