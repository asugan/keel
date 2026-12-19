# game

A game built with Phaser 4 and TypeScript. Every change must be checkable without anyone watching the screen.

## Before finishing any change

```sh
npm run verify
```

`npm run verify` type-checks (`tsc --noEmit`), builds (`vite build`) and runs the Playwright tests in `tests/` in headless Chrome. Run one test file: `npx playwright test tests/coin.spec.ts`.

## Files

- `src/GameScene.ts`: the `Game` scene: state, rules and drawing. `inspect()` lists the state fields tests read by name.
- `src/main.ts`: the game config: a 320×180 field scaled to fit the window.
- `src/testing.ts`: with `?test` in the URL, tests step the game instead of the browser: `window.harness.step(n)` runs `n` steps of exactly 1/60 s.
- `assets/`: images and other files, served from the site root (`assets/sprites/NAME.png` loads as `sprites/NAME.png`).
- `tests/*.spec.ts`: Playwright tests. `tests/game.ts` opens the game in test mode, holds and releases keys between steps, reads fields and takes screenshots.

## Run

```sh
npm run dev                          # live, at the address Vite prints
npm run build                        # dist/
npx playwright test                  # all tests, headless; reuses no server
```

In a test: `const game = await Game.open(page)`, `await game.hold('ArrowRight')`, `await game.step(60)`, `await game.field('player.x')`, `await game.release('ArrowRight')`, `await game.screenshot('test-results/shot.png')` (the page is 960×540, 3 pixels per world unit).

## Rules

- Move things by `delta` in `update(time, delta)`, never by frame counts or the wall clock, and use the seeded `rng` for randomness, so test runs repeat exactly.
- Return every field a rule depends on from `inspect()`. Check behaviour by asserting on fields, not with logs.
- Give each new behaviour a test in `tests/`.
- Phaser 4 documentation ships in the package: `node_modules/phaser/skills/README.md` (start with `phaser4-core/SKILL.md`), `node_modules/phaser/docs/` and the API types in `node_modules/phaser/types/phaser.d.ts`.
