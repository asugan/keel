Replace the player's blue square with the animated hero in `assets/sprites/hero.png` and `hero.json`. They are an Aseprite export with two clips, `idle` and `run`.

- Draw the hero instead of the square, centred on the player's position, one world unit per sheet pixel. Leave everything else on screen as it is.
- While the player is moving (a direction is held), play `run`. It starts from its first frame every time the player starts moving. Otherwise play `idle`. Each frame lasts as long as the sheet says.
- The art faces right. Mirror it when the player last moved left. It keeps facing that way when the player stops or moves only up or down.

Call the new state fields `player.running` and `player.facing_left`.
