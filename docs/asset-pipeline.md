# Sprite sheets and sounds

How a game gets animated sprites and sounds. Sprites: draw in an editor, export a PNG plus JSON pair, embed it with `sheet!`, look clips up by name. The first fixture is the [Last Ember](games/last-ember.md) mage in the [mage example](../crates/keel-app/examples/mage.rs). Aseprite (and its MCP server) is one way to author sheets, never a build or runtime requirement. The game API is in [api.md](api.md#sprite-sheets-and-animation). Sounds are one WAV file per name; see [Sounds](#sounds).

## Files in the game project

```text
art/mage.aseprite          editable source, never embedded in the game
assets/sprites/mage.png    exported sheet, transparent RGBA
assets/sprites/mage.json   frame rectangles, durations and animation tags
```

Commit the exported pair together so a clean checkout builds without an editor. Keep provenance and redistribution terms with the source. Use the same layout for every sprite (Last Ember: skeleton, bat, golem, boss). Another editor or a script may write the same pair.

## Export contract

1. Draw each frame on a fixed canvas (the mage: 24 × 24) with the character's centre at the canvas centre; `clip.sprite(ms, position)` centres the frame on `position`, so the anchor stays put across frames and when mirrored. Tag the clips (mage: frames 0–3 `idle` at 167 ms, 4–9 `run` at 100 ms). Draw one facing; mirror in the view with `.flip_x`.
2. Export one PNG and **JSON Array** metadata with tags, keeping full cells, forward playback and the original frame order. No trimming, rotation or duplicate merging. With the Aseprite CLI:

   ```sh
   aseprite -b art/mage.aseprite --sheet assets/sprites/mage.png --data assets/sprites/mage.json \
     --format json-array --list-tags --sheet-type horizontal
   ```

   Any layout works (strip, grid, packed): Keel reads each frame's rectangle and never assumes a strip.
3. What Keel reads: `frames[].frame` (`x`, `y`, `w`, `h`, pixels from the top left), `frames[].duration` (milliseconds), `meta.frameTags[]` (`name`, `from`, `to` inclusive, `direction`), `meta.image` (must name `NAME.png`; a directory in front is ignored) and `meta.size` (must equal the PNG's size). Everything else (`filename`, `sourceSize`, `layers`, `slices`, tag colours) is ignored. The sheet's name is the file stem.
4. In the game, `ctx.add_sheet(sheet!("mage"))?` checks the pair and uploads it, and `mage.clip("run")?` resolves a clip once, in `Game::new`. Drawing picks the frame from simulation milliseconds (`frame.ms()` or `frame.ms_since(tick)`): drawing the same tick twice shows the same frame, and gameplay never depends on art timing.

## Validation

Every check runs on load, the same natively and on the web, and in `keel_app::check_game::<View>()` without a GPU; `keel new` projects call it in a `view_loads` test, so `cargo test` (and `keel verify`) checks the game's sheets and the clip names it uses.

| Problem | Code |
| --- | --- |
| Missing PNG or JSON | compile error from `sheet!` |
| PNG that does not decode | `E311`, naming the PNG |
| Sheet larger than 2048 × 2048 | `E311` |
| JSON that does not parse | `E311` with the line |
| `frames` an object (Hash export), empty or missing | `E311` |
| Empty or out-of-bounds rectangle, rotated or trimmed frame | `E311` with line and field (`frames[9].frame: x + w = 248 is beyond the image width 240`) |
| Missing or zero duration | `E311` |
| `meta.image` not `NAME.png`, `meta.size` not the PNG's size | `E311` |
| Tag without a name, a name used twice, `from > to`, `to` ≥ frame count | `E311` |
| Tag `direction` other than `forward`, or a repeat count | `E311` |
| A clip name the sheet does not have | `E210` with the closest name and every clip (`sprite sheet "mage" has no clip "running" (clips: idle, run)`) |

Clips are looked up through the sheet handle a game loads, so there is no global namespace and no duplicate sheet names to clash.

## Tests

- [`keel-core` sheet tests](../crates/keel-core/src/sheet.rs): the contract on an Aseprite-shaped mage, every rejection above, `run` starting at frame 4, advancing every 100 ms and wrapping at 600 ms.
- [`keel-app` sheet tests](../crates/keel-app/tests/sheet.rs): `check_game` on the real export (a valid view, an unknown clip, a broken tag range with its line, a PNG that does not decode); every `run` frame rendered offscreen matches its sheet pixels in place and mirrored around the same centre, within ±1 per channel.
- The [mage scenario](../crates/keel-app/examples/mage.scenario) (in `keel.verify`) checks when running starts and which way the mage faces. The mage example renders identically on WebGPU and WebGL2.

## Cost

Loading sheets adds a PNG decoder and the JSON reader to a game's web build: the mage example is 756 KB Brotli against 731 KB for `mover`, which loads no images. Games that load no sheets do not pay for them (`mover` +0.1 KB). The JSON reader is Keel's own (350 lines with comments), so it names lines in diagnostics and adds no dependency.

## Sounds

```text
assets/sounds/hit.wav      one file per name in Simulation::SOUNDS
```

A sound is one WAV file whose stem is the name the simulation plays (`tick.play("hit")`), embedded with `sound!("hit")` and loaded with `ctx.add_sound(...)` in `Game::new` ([api.md](api.md#sound)). Keel reads uncompressed PCM (8, 16, 24 or 32-bit) and 32-bit float, mono or stereo, at 8–192 kHz; compressed formats are refused with `E311`. Keep short effects at 22.05 or 44.1 kHz mono: a quarter second at 22.05 kHz is 11 KB. Any tool that writes plain WAV works (sfxr or jsfxr for game effects, Audacity, `sox`, a script with Python's `wave` module); the [warning example's sounds](../crates/keel-app/examples/art/sounds.py) come from such a script, so they can be regenerated. As with images, keep the source and the right to redistribute.

`check_game` (and so `cargo test`) fails when a declared sound has no file or a file has no declared name (`E213`), naming the file and the closest name.

## Deferred

Packing several sheets into one texture, other playback modes (ping-pong, reverse, repeat counts), per-frame pivots or hitboxes from slices, editor integration and hot reload. If traces show agents inspecting frames by hand, consider a contact-sheet command such as `keel assets preview mage --output mage-preview.png` (Phase 5). For sound: audio output on macOS and Windows, compressed formats and streamed music, per-play volume or panning, and rendering a headless run's sounds to a WAV file for checks.
