import Phaser from 'phaser';

/** One test step: 60 steps per second. */
export const STEP_MS = 1000 / 60;

/**
 * What tests reach as `window.harness` when the page is opened with `?test`.
 * The browser no longer drives the game: tests call `step`, so every run
 * sees the same frames.
 */
export interface TestHooks {
  /** Resolves once the `Game` scene has been created (step 0). */
  ready: Promise<void>;
  /** Runs `n` game steps of exactly `STEP_MS`, each updated and drawn. */
  step(n?: number): number;
  /** Steps run so far. */
  steps(): number;
  /** The `Game` scene's `inspect()` fields. */
  state(): Record<string, number | boolean | string>;
}

declare global {
  interface Window {
    harness?: TestHooks;
  }
}

/** With `?test` in the URL, takes the game loop over for tests. */
export function installTestHooks(game: Phaser.Game) {
  if (!new URLSearchParams(location.search).has('test')) {
    return;
  }
  let callback: ((time: number, delta: number) => void) | undefined;
  // Keep the step function instead of starting requestAnimationFrame.
  game.loop.start = (step: (time: number, delta: number) => void) => {
    callback = step;
    return game.loop;
  };
  let steps = 0;
  const scene = () => game.scene.getScene('Game') as Phaser.Scene & {
    inspect(): Record<string, number | boolean | string>;
  };
  const ready = new Promise<void>((resolve) => {
    const poll = () => {
      const s = callback && game.scene.getScene('Game');
      if (s && s.sys.settings.status === Phaser.Scenes.RUNNING) {
        resolve();
      } else {
        setTimeout(poll, 5);
      }
    };
    poll();
  });
  window.harness = {
    ready,
    step(n = 1) {
      for (let i = 0; i < n; i++) {
        steps += 1;
        callback!(steps * STEP_MS, STEP_MS);
      }
      return steps;
    },
    steps: () => steps,
    state: () => scene().inspect(),
  };
}
