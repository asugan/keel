# Sprite assets for Last Ember

**Phase 3.3 design, not a shipped importer.** Start with the [mage](games/last-ember.md) as the first end-to-end fixture. Aseprite and its MCP server are authoring options, never build or runtime requirements.

## Files in the game project

```text
art/mage.aseprite          editable source, excluded from the web bundle
assets/sprites/mage.png   exported sheet, transparent RGBA
assets/sprites/mage.json  frame rectangles, durations and animation tags
```

Commit the exported pair together so a clean checkout works without an editor. Keep provenance and redistribution terms with the source. Use the same layout for the skeleton, bat, golem and boss. A different editor or script may produce the same pair.

## First export contract

1. Draw the mage on a 24 × 24 canvas with a consistent center anchor. Tag frames 0–3 `idle` and 4–9 `run`. Set idle frames to 167 ms and run frames to 100 ms. Draw one facing; mirror in the view.
2. Export a single PNG and Aseprite-compatible **JSON Array** metadata, including frame tags. Keep full cells, forward playback and original frame order. Disable trimming, rotation and duplicate merging. For the first fixture, use one horizontal strip (240 × 24); consumers read rectangles rather than assuming a strip.
3. Derive the sprite name from the file stem (`mage`). Use `frames[].frame` (`x`, `y`, `w`, `h`, in pixels from the top left) and `frames[].duration` (milliseconds). `meta.frameTags[]` supplies `name`, `from`, `to` (inclusive) and `direction`. `meta.image` must name the sibling PNG. No editor-specific parser in gameplay code.
4. Resolve names and validate metadata before play. Provide the renderer with texture regions and ordered, timed clips. A game selects `mage` and `run`, not frame coordinates. Loop by elapsed simulation time, not display frame count. Drawing twice at the same instant must not advance a clip. Gameplay collision and damage must not depend on art timing.

## Validation and acceptance

Add a headless asset check to the game's `keel.verify` when the importer lands. Reuse the same validation rules for native and web builds.

- Reject missing or unreadable pairs, duplicate sprite names, mismatched image names or dimensions, and sheets above the portable 2048 × 2048 budget.
- Reject empty or out-of-bounds rectangles, unsupported packing, zero durations, duplicate or empty tag names, non-forward playback and invalid frame ranges. Check declared game references against the resulting catalog.
- Report the file, location and offending field with a stable diagnostic. Suggest close matches and list available clips for an unknown name. Allocate diagnostic codes at implementation time.
- Test a valid mage pair plus broken fixtures (missing PNG, rectangle crossing the right edge, `to` equal to frame count, unknown `running` instead of `run`). Verify `run` starts at frame 4, advances at 100 ms and wraps at 600 ms.
- Render distinct fixture frames and flipped facing offscreen with pixel tolerances. Check the anchor stays fixed. Smoke-test the same assets in WebGPU and WebGL2 without access to `art/`. Measure compressed web size before adding runtime parsing dependencies.

Defer multi-sheet packing, other playback modes and editor integration. If traces show repeated manual frame inspection, consider a Phase 5 contact sheet command such as `keel assets preview mage --output mage-preview.png`.
