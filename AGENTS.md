# Port task instructions

Work inside `centrexity/GamePKG_Port_PC_Quake` (`main` branch). Do not modify
`centrexity/GamePKG` or `centrexity/GamePKG_Ports` unless explicitly requested.

- **Git identity:** Every commit must be authored and committed as `SirDorksAlot`
  (`3157739+SirDorksAlot@users.noreply.github.com`). Never add AI/bot names, emails,
  or `Co-authored-by:` trailers.
- **No copyrighted assets or secrets:** Keep `PAK0.PAK`, `PAK1.PAK`, extracted
  Quake assets, saves, private signing keys, and private verification dumps outside
  Git.
- **Zero-dependency safe Rust (`quake/source/`):** `quake/source/` must have zero
  Cargo dependencies (`build = false`, root-only `Cargo.lock` with matching
  `lockfile_sha256`), zero `unsafe`, zero C/C++ FFI, zero attributes (`#[...]`,
  `///` doc comments), zero macros, zero closures, zero function pointers, zero
  type aliases, zero traits/dynamic dispatch, zero indirect calls, and zero direct
  OS/filesystem/SDL/socket/thread calls.
- **Shared SDK:** Use GamePKG's audited native-services SDK (`game_main`,
  `docs/PORT_SERVICES.md`). Never use retired `game_tick`.
- **Clean test separation:** Keep unit tests, differential checks, and headless
  verification harnesses under `dev/` so `quake/source/` stays clean for GamePKG's
  AST scanner. Always verify `quake/` passes `gamepkg pack`, `gamepkg verify`,
  `gamepkg install`, and `gamepkg build com.gamepkg.quake --optimized`.
- **Honest verification:** Never claim a feature is complete until tested and
  verified. Do not push or create releases unless explicitly asked.
