Add an enemy and three lives to the game.

- The enemy is a red 12×12 square. It starts at x 160, y 30 and moves straight down at 60 units per second. When its edge reaches the bottom or top of the field it turns around, so it keeps patrolling up and down at x 160 on its own.
- The player has 3 lives. Touching the enemy (the squares overlap, like with the coin) costs one life and puts the player back where it started.
- At 0 lives the game is over and the player can no longer move.
- The coin keeps working as before.
- Show the remaining lives on screen.

Call the new state fields `lives`, `enemy.x` and `enemy.y`.
