import type { Page } from '@playwright/test';

/**
 * Drives the game in a test: opens it with `?test`, so it only advances when
 * `step` is called (60 steps per second), holds and releases keys between
 * steps and reads the scene's `inspect()` fields.
 */
export class Game {
  private constructor(readonly page: Page) {}

  static async open(page: Page): Promise<Game> {
    await page.goto('/?test');
    await page.evaluate(() => window.harness!.ready);
    return new Game(page);
  }

  /** Runs `n` steps; returns the number of steps so far. */
  step(n = 1): Promise<number> {
    return this.page.evaluate((n) => window.harness!.step(n), n);
  }

  /** Holds a key from the next step on: 'ArrowRight', 'a', ' ', … */
  hold(key: string): Promise<void> {
    return this.page.keyboard.down(key);
  }

  release(key: string): Promise<void> {
    return this.page.keyboard.up(key);
  }

  state(): Promise<Record<string, number | boolean | string>> {
    return this.page.evaluate(() => window.harness!.state());
  }

  async field(name: string): Promise<number | boolean | string> {
    const state = await this.state();
    if (!(name in state)) {
      throw new Error(`no field ${name}; fields: ${Object.keys(state).join(', ')}`);
    }
    return state[name];
  }

  /** What the page shows now, as PNG. */
  screenshot(path: string): Promise<Buffer> {
    return this.page.screenshot({ path });
  }
}
