# Licensing a game built with Keel

Keel's own code is available under `MIT OR Apache-2.0`. You choose one license for your use of Keel. This guide is a practical summary; the [MIT](../LICENSE-MIT) and [Apache 2.0](../LICENSE-APACHE) texts control.

## What you can do

- **Sell a game and keep its source private.** Neither option requires royalties to Keel, publication of your game code, or an engine splash screen. Decide the terms for your own original game content separately.
- **Modify Keel or distribute a fork.** Follow the redistribution terms below. A software license does not make your fork an official Keel release or imply endorsement.
- **Use coding agents.** Keel's licenses do not require a particular editor, model or service. Check the rights to generated or imported material separately.

## What to ship

When distributing a game that contains Keel, including a browser build, choose a route for the engine:

| Option | Distribution checklist for Keel itself |
| --- | --- |
| [MIT](../LICENSE-MIT) | Include the copyright and permission notice in copies or substantial portions. The simplest approach is to ship the full `LICENSE-MIT` file. |
| [Apache-2.0](../LICENSE-APACHE) | Give recipients a copy of the license. Mark modified files prominently, retain applicable notices in distributed source and reproduce relevant NOTICE attributions if provided. See section 4 for details. Section 3 describes the patent grant and its limits. |

If you distribute the engine source with both options intact, keep both license files. For a game, an accessible legal page or bundled `licenses/` directory can hold the texts. Verify the files survive packaging and are accessible to recipients, including on the web.

## Before publishing

1. Record the target, enabled features and locked dependency versions for each artifact. A development CLI and a browser game do not ship the same code.
2. Review [third-party notices](../THIRD_PARTY_NOTICES.md). Your choice for Keel does not replace dependency licenses. Include required copyright, license, attribution and NOTICE text from the components you distribute.
3. Check fonts, images, music, sounds, maps, external SDKs and generated code separately. Keep provenance, permission to redistribute and any required credits.
4. Inspect the final archive or deployed site. `keel web build` does **not** currently bundle notices automatically.

For contributions to Keel itself, see [CONTRIBUTING.md](../CONTRIBUTING.md).
