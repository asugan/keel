#!/usr/bin/env bash
# Additional visual gate on the reference, after bench check. Use an empty
# scratch directory and keep the same dependency cache between Keel builds.
set -euo pipefail
repo=$PWD
scratch=$(mktemp -d)
export CARGO_BUILD_JOBS=1 VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
export PATH="$repo/target/debug:$PATH"
for engine in keel phaser; do
  for task in b06 b01 b02; do
    if [[ $engine == phaser && $task == b02 ]]; then continue; fi # already checked in Chrome
    fixture="$repo/bench/tasks/6a-$task-$engine"
    game="$scratch/$engine"
    mkdir -p "$game"
    if [[ $engine == keel ]]; then
      if [[ ! -d $game-keel ]]; then
        mkdir "$game-keel"
        git ls-files -z --cached --others --exclude-standard -- . ':!bench' | tar --null -T - -cf - | tar -xf - -C "$game-keel"
      fi
      keel new "$scratch/fresh-$task" --name game --keel "$game-keel" --no-git
      cp -a "$scratch/fresh-$task/." "$game/"
    else
      git ls-files -z --others --cached --exclude-standard -- bench/starters/phaser/project | tar --null -T - -cf - | tar -xf - --strip-components=4 -C "$game"
    fi
    (
      cd "$game"
      if [[ -f $fixture/setup.patch ]]; then git apply "$fixture/setup.patch"; fi
      git apply "$fixture/reference.patch"
      if [[ -d accept ]]; then mv accept "../previous-$engine-$task"; fi
      cp -a "$fixture/accept" accept
      if [[ $engine == phaser ]]; then
        cp "$repo/bench/starters/phaser/accept/scenario.mjs" accept/
        npm ci --prefer-offline --no-audit --no-fund
        npx vite build --outDir accept/dist --emptyOutDir
      fi
      python3 "$repo/bench/pilot/browser.py" "$engine" "$task"
      mv target/accept "$scratch/$engine-$task"
    )
  done
done
echo "Visual checks passed: $scratch"
