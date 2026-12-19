import { expect, test } from '@playwright/test';
import { Game } from './game';

// 120 units per second is 2 per step at 60 steps per second. The player
// starts at x 80 and touches the coin at x 240 once x passes 230.
test('walk right into the coin, then on to the wall', async ({ page }) => {
  const game = await Game.open(page);
  await game.hold('ArrowRight');
  await game.step(60);
  expect(await game.field('player.x')).toBeCloseTo(200);
  await game.step(15);
  expect(await game.field('score')).toBe(0);
  await game.step(1);
  expect(await game.field('score')).toBe(1);
  await game.step(44);
  await game.release('ArrowRight');
  await game.step(30);
  expect(await game.field('player.x')).toBeCloseTo(314);
  expect(await game.field('player.y')).toBeCloseTo(90);
});

test('walls stop the player', async ({ page }) => {
  const game = await Game.open(page);
  await game.hold('ArrowUp');
  await game.step(120);
  expect(await game.field('player.y')).toBe(6);
  expect(await game.field('score')).toBe(0);
});
