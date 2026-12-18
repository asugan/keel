# Third-party notices and review

Keel's [license choice](docs/licensing.md) covers Keel, not the entire dependency tree. This file is a review index, **not** a complete notice bundle for a game or binary distribution.

## Generate the inventory

Download `license-review` from the [Licenses workflow](https://github.com/asugan/keel/actions/workflows/licenses.yml) for the commit being shipped, or run from the repository root:

```sh
cargo install cargo-deny --version 0.22.3 --locked
cargo install cargo-about --version 0.9.3 --locked
cargo fetch --locked
cargo deny --workspace --all-features --frozen check licenses
cargo about generate --workspace --all-features --frozen --fail about.hbs -o target/third-party-licenses.html
```

Create `target/` first if you have not built Keel yet. The tools use the locked graph and locally fetched sources. No external license lookup occurs during the frozen checks.

`cargo-deny` checks license expressions against [deny.toml](deny.toml). Review any new terms before changing the allowlist and keep [about.toml](about.toml) aligned. `OR` lets you select an alternative; `AND` requires both sets of obligations. `cargo-about` generates a review inventory, not a legal clearance. A passing check does not prove every notice is present.

## What to review

| Component | Declared terms | Distribution context |
| --- | --- | --- |
| `wgpu`, `png` | MIT OR Apache-2.0 | Rendering and image handling |
| `winit` | Apache-2.0 | Window and event handling |
| `dpi` | Apache-2.0 AND MIT | Review both `LICENSE` and `LICENSE-LIBM-MIT` |
| `wasm-bindgen`, `web-time` | MIT OR Apache-2.0 | Web support; also check generated bindings |
| `libloading` | ISC | Linux audio: loads the system's ALSA library (`libasound.so.2`, LGPL-2.1) at run time; Keel neither links nor ships it |
| `brotli` | BSD-3-Clause AND MIT | CLI compression, not automatically part of a web game |

For each release, compare the inventory to what the target actually ships. A workspace scan can include build tools and other platforms and miss files outside Cargo. Check upstream `LICENSE*`, `COPYING*`, `NOTICE*`, copyright headers and bundled code at the exact shipped versions. Include all applicable notices in the distribution.

Search the report for **Review required** and for placeholders such as `<copyright holders>`. Some packages omit license files, combine multiple texts or include unfilled templates. For example, review `alloc-stdlib` and `wayland-protocols-plasma` if distributed. Resolve missing notices from the corresponding upstream revision before shipping. Use the root license files for Keel itself.

Also audit non-Cargo assets, native libraries, SDKs and generated code separately. See the [game release checklist](docs/licensing.md#before-publishing).
