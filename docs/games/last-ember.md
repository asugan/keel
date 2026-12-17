# Last Ember — game design brief

**First playable target · Desktop and mobile web · Five minutes per run**

The last fire mage guards a dying brazier in a ruined courtyard. Fireballs aim themselves. The player's decision is where to move: stay in open ground or double back through the crowd to collect the crystals that make the next wave survivable. The brazier is scenery, not a second health bar.

The [roadmap](../roadmap.md#phase-4--first-complete-game) defines scope. The numbers below are starting values for playtesting, not engine defaults or measured balance.

## Screen and controls

- Use a fixed, top-down **480 × 270** logical canvas. Reserve the top 30 px for the HUD and the remaining 480 × 240 for the arena. Fit without cropping or stretching, letterbox as needed, and use nearest-neighbor sampling. Target landscape on phones.
- Start at arena center. Move with WASD, arrows or a floating joystick anchored at touch-down in the left half of the arena. A 24 px drag gives full speed; releasing stops movement. Clamp diagonal speed and keep the mage's hit circle inside the arena. No manual aim or fire button.
- HUD: heart and `HP / max` on the left, countdown in the center, score and pause on the right. A thin XP bar spans the bottom of the HUD with the level at its left edge. Show a boss health bar above the boss, not over the timer.
- Title → Start → arena. Escape or the pause button opens Resume / Restart. On level-up, show three cards with the stat change; select with 1–3 or tap. Require a fresh press so joystick release cannot choose a card. Pause and card selection freeze combat, spawns and the countdown.
- At zero HP show **Extinguished**. After 300 seconds alive show **Dawn**. Resolve damage before checking victory. Both screens show survival time, kills, score and Restart. Restart clears the run, including upgrades and projectiles.

## Combat and art budget

Speeds are logical pixels per second. Use circular hitboxes centered on the sprite. Frame sizes include transparent padding; animation counts are frames per clip. Mirror horizontally for left/right facing.

| Actor | Frame | Radius | HP | Speed | Contact damage | XP | Clips |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
| Fire mage | 24 × 24 | 6 | 100 | 88 | — | — | idle 4, run 6 |
| Skeleton | 16 × 16 | 5 | 10 | 28 | 10 | 1 | walk 4 |
| Bat | 16 × 16 | 5 | 5 | 59 | 6 | 1 | flap 4 |
| Golem | 32 × 32 | 12 | 40 | 16 | 20 | 4 | walk 6 |
| Ash King | 48 × 48 | 18 | 300 | 22 | 25 | 20 | walk 6, wind-up 4 |

- Enemies pursue the mage directly and can overlap. On contact, apply only the highest overlapping damage, then grant 0.75 s of immunity. Blink the mage during immunity without hiding the silhouette completely.
- Fire immediately when ready at the nearest living enemy, breaking distance ties by spawn order. Base volley: one 10-damage fireball every 0.5 s. Fireballs travel straight at 220 px/s, radius 3, and expire on first hit or leaving the arena. Extra shots form a centered fan with 12° between neighbors.
- Each kill drops one crystal worth the listed XP and awards 10 points per XP dropped. Collect within 18 px. Start at level 1 with 0 XP; reaching the next level costs `5 + 3 × (current level − 1)` XP. Keep overflow and resolve pending levels one at a time.
- Offer three distinct upgrades per level using the simulation RNG. Upgrades stack: **Heat** +5 damage, **Haste** +25% of base firing rate, **Stride** +8 px/s, **Split** +1 projectile, **Vitality** +20 maximum and current HP, **Magnet** +10 px pickup radius. Apply the choice before resuming play.

## Wave schedule

Use elapsed combat time. Spawn one enemy at the start of each row and then at its interval until the next row. Repeat each row's sequence from the beginning. Choose perimeter positions with seeded randomness, at least 64 px from the mage. S = skeleton, B = bat, G = golem.

| Elapsed | Interval | Sequence | Pressure |
| --- | ---: | --- | --- |
| 0:00–0:59 | 1.0 s | S | Learn to loop back for XP. |
| 1:00–1:59 | 0.8 s | S S B | Bats close escape routes. |
| 2:00–2:59 | 0.6 s | S B S G | Golems absorb volleys. |
| 3:00–3:59 | 0.5 s | S B B S G | Keep moving through gaps. |
| 4:00–4:59 | 0.6 s | B S G S | Dodge the Ash King while the wave continues. |

At 4:00 spawn the Ash King once in addition to the wave. Every 6 s after spawning, it stops and marks a 28 px radius circle at the mage's current position. After 1 s the circle deals 25 damage once, respecting immunity. Killing the boss cancels its attack and earns points; **survival, not a boss kill, wins the run**.

## Visual and audio direction

Use dark, low-contrast stone tiles with broken masonry around the edges. Keep the floor free of obstacles. The mage's flame should be the brightest warm shape; crystals should be the only cyan objects in the arena.

| Role | Palette |
| --- | --- |
| Background, floor, tile edges | `#11121E` · `#222337` · `#343650` |
| Mage cloak, flame, hot core | `#A63832` · `#FF893D` · `#FFE393` |
| Enemy shadows, bone, boss accents | `#554566` · `#C9BCD0` · `#B374EF` |
| XP, damage warnings, HUD text | `#50E3DA` · `#FF5064` · `#FFF3D6` |

Loop idle at 6 fps and movement at 10 fps. Use an 8 × 8 fireball (4 frames), an 8 × 8 diamond crystal (4 frames) and a shared 16 × 16 death puff (4 frames). Draw the boss warning as a shrinking ring around a fixed outline so timing is readable without color. Give shots, hits, pickups, level-ups, boss warnings and both endings distinct sounds. Keep repeated shots quieter than damage cues.

## First playable checks

- With a fixed seed, check nearest-target ties, one-hit projectile removal, contact immunity, XP overflow and three distinct upgrade offers. Verify that waiting on a card does not advance combat time.
- Check the boss appears once at 4:00, its warning stays put after the mage moves, and survival wins at 5:00 even with the boss alive. Test lethal damage on the final step and restart after defeat.
- Capture the crowded arena and upgrade cards at 1280 × 720 and 844 × 390. Check HUD bounds, touch mapping through letterboxing and warning visibility. Record first level-up time, peak enemy count and survival time before tuning the defaults.
