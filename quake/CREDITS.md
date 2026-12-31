# Credits

Quake (1996, id Tech 2) by id Software, Inc.
Upstream reference source: https://github.com/id-Software/Quake (GPL-2.0).

Pure-Rust GamePKG native-services port by SirDorksAlot and Centrexity
contributors. The packaged guest crate under `quake/source/` carries zero Cargo
dependencies, zero `unsafe`, and calls only the host-injected GamePKG service
API (`game_main`).

Players supply their own `PAK0.PAK` (and optional `PAK1.PAK`); no copyrighted
Quake data is shipped in this package.
