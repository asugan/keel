# Dependency reuse decision — 6A, 2026-12-19

**Keep fresh targets for scoring.** Private copies are worth testing in a future calibration for repeated Keel runs, not for a single run. With the B01 reference, three fresh runs took 1,143.64 s; three copies took 375.27 s plus 314.69 s to prepare the seed. Net saving: **453.68 s (39.7%)**. Preparation paid back during pair two. The first pair alone would have cost 50.68 s extra. Neither the post-edit verification nor Chrome got faster. Do not extrapolate to tokens, model time, other tasks or engines.

## Measurements

Seconds, median (min–max), three per arm. Order and end-to-end seconds: cold 394.89 / warm 130.88, warm 123.87 / cold 394.15, cold 354.61 / warm 120.52. Each run includes both native and wasm. Cold means a new Cargo target, not an empty OS page cache.

| Phase | Fresh | Private copy |
| --- | ---: | ---: |
| Seed copy | — | 6.26 (4.89–15.38) |
| Warm-up: native build + starter verify | 196.86 (167.62–199.87) | 24.39 (14.35–25.87) |
| ↳ Native `cargo build` | 139.20 (109.03–141.11) | 21.33 (8.83–21.61) |
| Agent-visible proxy: verify after reference patch | 3.53 (3.40–3.58) | 4.14 (3.47–4.79) |
| Hidden acceptance, including nested verify | 2.17 (2.14–2.26) | 2.51 (2.22–2.75) |
| Hidden visual gate | 186.36 (181.09–191.88) | 86.92 (83.32–92.67) |
| ↳ wasm Cargo build | 127.85 (124.18–130.84) | 23.76 (22.82–31.57) |
| ↳ Other web build work | 50.51 (48.30–55.16) | 49.51 (48.87–53.45) |
| ↳ Two Chrome runs with capture | 6.93 (2.45–12.20) | 11.72 (6.71–13.33) |
| **End to end, excluding seed creation** | **394.15 (354.61–394.89)** | **123.87 (120.52–130.88)** |

The seed occupied 1,173 MiB; private targets after capture occupied 1,232 MiB fresh and 1,250 MiB copied in all three pairs. Warm logs still show local Keel crates rebuilding. `copytree` preserves timestamps but does not hard-link files.

Cargo times include linking and process overhead. Unlike v3, warm-up explicitly builds first to separate compilation from the mixed verify workload. `native_mixed` in the raw data overlaps warm-up, post-edit and acceptance (Clippy, tests and scenario runs). `web_build` includes wasm Cargo; the remainder includes tooling, compression and setup. Browser timing includes startup, serving and readback. Totals include project generation, fingerprinting, isolation checks, patching and visual assertions; exclude negative controls, cross-run comparisons and disk accounting. Do not sum nested rows or medians.

## Controls and limits

- On engine `2138c63`, all six reference runs passed nine acceptance checks and the visual gate. In each run the starter failed with E303 and all four wrong patches failed with E402 on the expected checks. All six paired full-frame comparisons passed at tolerance 1 per channel, at tick 60 for two and three lives.
- The trusted builder selected only `-p keel-app` for native check/build and wasm build, before any fixture was installed there. Incremental compilation was off throughout. No game artifacts, hidden checks, session logs or earlier targets were used to build the seed. Every run got its own engine, game and target. The preceding sentinel was absent both at its original path and in the next target under the workspace mount restrictions. The trusted post-session browser ran separately with Chrome's own sandbox. This is not an adversarial isolation test or a replacement for the pilot's agent sandbox.
- The key covers the normalized generated manifest, resolved lock, engine inputs, toolchain, compiler/host, Cargo version, commands, profiles, features and build environment. Changing `keel-app` default features invalidated it. One offline host, fixed download cache and configuration, no persistent or cross-host reuse. Before scoring, calibrate all affected tasks and engines with the actual runner and freeze the policy. Keep reuse off for developer-experience comparisons.

## Reproduce

Linux, Ryzen 5 1500X, Rust 1.100.1, one Cargo job, offline dependencies, pilot limits, llvmpipe and Chrome SwiftShader. Requires bubblewrap, GNU time, the pilot browser tools and a populated Cargo cache. Use a new output directory under `target/pilot` each time. No agent, model, or campaign command runs.

```sh
./dev cargo build -p keel-cli
systemd-run --user --same-dir --wait --pipe --setenv=PATH="$PATH" \
  -p MemoryMax=5G -p MemoryHigh=3G -p MemorySwapMax=256M \
  -p CPUQuota=150% -p OOMPolicy=kill -p RuntimeMaxSec=3600 \
  python3 -B bench/pilot/build_probe.py target/pilot/build-$(date +%s)
```

The completed run is `target/pilot/probe3/`: `seed.json`, `results.json` (written only after comparisons), per-run `metrics.json`, `commands.log`, `times` and `game/target/accept/`. Two incomplete setup attempts are excluded: Chrome could not start its sandbox inside bubblewrap, then the probe expected exit 1 instead of 3 for the starter. Both were corrected before the full series.
