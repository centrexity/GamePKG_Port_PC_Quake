# PC - Quake

**Pure-Rust native port of Quake (1996, id Tech 2) for GamePKG.**

[GamePKG host](https://github.com/centrexity/GamePKG) · [All ports](https://github.com/centrexity/GamePKG_Ports) · [Package source](quake/)

| Platform | Package ID |
| --- | --- |
| PC | `com.gamepkg.quake` |

## Port overview

100% safe, dependency-free Rust native port of **Quake (1996, id Tech 2)** targeting
GamePKG's audited `game_main` native-services SDK (`native_services = true`).
Package recipe: [quake/](quake/). Package ID: `com.gamepkg.quake`.

- **Zero Cargo dependencies, zero `unsafe`, zero C/C++ FFI:** `quake/source/` passes
  GamePKG's strict AST source scanner, portability validator, and object import audit.
- **User-supplied game data:** Players supply their own `PAK0.PAK` (shareware or
  registered) and optional `PAK1.PAK` read in place through GamePKG's signed
  read-only ROM / file grants with zero extraction. No copyrighted Quake assets,
  PAK files, saves, or private keys are included in this repository.
- **Upstream attribution & licensing:** Quake engine architecture and game logic
  follow id Software's GPL-2.0 Quake release (`id-Software/Quake`); see
  [quake/LICENSE](quake/LICENSE), [quake/NOTICE](quake/NOTICE), and
  [quake/CREDITS.md](quake/CREDITS.md). Centrexity packaging, documentation, and
  harness additions are licensed under Apache-2.0 (see [LICENSE](LICENSE) and
  [NOTICE](NOTICE)).

## Build and services

Use the GamePKG CLI or desktop app to pack, verify, install, build, and launch:

```sh
gamepkg keygen -o /path/to/private/creator.key
gamepkg pack quake -o /path/to/quake.gamepkg --key /path/to/private/creator.key
gamepkg verify /path/to/quake.gamepkg
gamepkg install /path/to/quake.gamepkg --trust-creator
gamepkg build com.gamepkg.quake --optimized
gamepkg run com.gamepkg.quake --rom /path/to/PAK0.PAK --render-scale 2
```

Use the established publisher key identified in `creator-identity.json` for official
updates; never commit private signing keys.

The headless development harness and test suite live separately under [dev/](dev/)
so [quake/source/](quake/source/) remains completely clean for GamePKG's AST scanner
and isolated native compilation. See [QUAKE.md](QUAKE.md) for controls, launch
options, and verification status, and [PLAN.md](PLAN.md) for architecture and
milestone progress.
