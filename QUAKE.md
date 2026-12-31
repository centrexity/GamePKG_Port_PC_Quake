# Quake for GamePKG

A 100% pure-Rust native port of **Quake (1996, id Tech 2)** to GamePKG using the
audited GamePKG 0.5.x native-services SDK (`game_main`) only. The packaged guest
crate ([quake/source/](quake/source/)) carries zero Cargo dependencies, zero C/C++,
zero `unsafe`, zero macros/closures/function pointers/dynamic dispatch, and no
host-owned engine.

Players supply their own original PC `PAK0.PAK` (shareware or registered) via a
signed read-only ROM grant (and optional `PAK1.PAK`), read in place with zero
extraction. No Quake PAK files or extracted copyrighted assets are included.

## Build and Run

```sh
gamepkg keygen -o /path/to/private/creator.key
gamepkg pack quake -o /path/to/quake.gamepkg --key /path/to/private/creator.key
gamepkg verify /path/to/quake.gamepkg
gamepkg install /path/to/quake.gamepkg --trust-creator
gamepkg build com.gamepkg.quake --optimized
gamepkg run com.gamepkg.quake --rom /path/to/PAK0.PAK --render-scale 2
```

Supported GamePKG launch options (CLI or `gamepkg configure-graphics` / GUI):
- `--render-scale 1|2|3|4`: true internal 3D & 2D resolution scaling (`320x200`,
  `640x400`, `960x600`, `1280x800`; default `2`).
- `--windowed` / `--fullscreen`: initial window mode (independently resizable
  window preserving aspect ratio).
- `--aspect-ratio 4:3|16:9`: 4:3 classic aspect ratio (default) or 16:9 widescreen
  presentation.
- `--antialiasing off|fxaa|smaa`: crisp nearest-neighbor (`off`, default) or
  linear presentation filtering.

## Controls & Hotkeys

- **Stats overlay:** `` ` `` (backtick) toggles the live performance overlay
  (frame render time, FPS, frame/tick counters, internal resolution/scale, and
  window size). Use `Shift+\`` or `F12` to toggle the in-game Quake console when
  desired, or bind via console `bind`.
- **Fullscreen:** `Alt+Enter` toggles fullscreen.
- **Quit immediately:** `Alt+F4` exits cleanly.
- **Keyboard:** `W`/`A`/`S`/`D` and Arrow keys move/strafe/turn, `Space` jumps,
  `Ctrl`/Left Mouse fires, `1`–`8` select weapons, `Escape` opens/closes the Quake
  menu, `Tab` shows scores/status, and keys are rebindable via the Quake `bind`
  command.
- **Mouse:** Full relative mouse-look (yaw + pitch) when focused, left button
  fires, right button jumps/moves forward, middle button configurable.
- **Controller:** D-pad / left stick moves and strafes, right stick looks
  (yaw + pitch), triggers/face buttons fire, jump, cycle weapons, open menu, and
  confirm. Keyboard, mouse, and gamepad inputs merge non-destructively.

## Architecture

- **Guest package (`quake/`):** Pure dependency-free Rust library (`quake/source/`)
  exporting `pub fn game_main()`. All host I/O goes through GamePKG's injected
  `gamepkg` module (`grants`, `file_rom_view`, `file_read`, `file_open`/`file_write`/
  `file_replace`, `launch_settings`, `window_state`, `fullscreen`, `cursor_visible`/
  `cursor_locked`, `image_create`/`present`/`image_release`, `audio`, `input_events`,
  `gamepad`, `monotonic`, `wait_until`, `network`, `diagnostic_bytes`, and
  compile-time `simd_f32x8_*` / `simd_u32x8_*` helpers).
- **Rendering:** SIMD-accelerated 1x–4x software renderer implementing Quake's
  palette/colormap lighting, BSP v29 PVS/frustum traversal, lightmapped world and
  brush models, perspective-correct texture mapping with Z-buffer, alias MDL
  models, SPR sprites, scrolling sky & turbulent water warp, and 2D HUD/console/
  menus. Designed cleanly so a future Vulkan `native_runtime.graphics` Slang
  backend can share the exact scene/visibility/asset layers.
- **Audio:** Authentic Quake 48 kHz stereo PCM16 software mixer using GamePKG's
  compile-time SIMD helpers (`simd_f32x8_*` / `simd_u32x8_*`) in hot mixing and
  conversion loops.
- **Networking:** Quake's UDP client/server protocol wired to GamePKG's signed
  `network = true` UDP service (opcodes 10–13), operating cleanly offline when
  networking is disabled.
- **Dev harness & tests (`dev/`):** Separate workspace crate (never packed in
  `quake/`) hosting `quake-dev` headless verification and unit/differential tests.

## Verification Status

- **Automated verification (passing):**
  - `cargo test --release --manifest-path dev/Cargo.toml`: **36 passed, 0 failed**
    covering PAK/WAD2/LMP/palette/colormap/console/cvar (including `bf` bonus flash,
    `nosound`, cached RGBA8 LUT, and change-tracked cvar sync), BSP v29 PVS/lightmaps/
    sky/water and `+0..+9` 5 Hz animated textures, authentic 4:3 (`5/6`) and 16:9 (`10/9`)
    camera projection, MDL v6 + SPR v1 + non-clipping viewmodel depth band + `R_LightPoint`
    floor lighting + Z-buffered particles & 3D lightning beams, QuakeC `progs.dat` v6
    bytecode VM & builtins (`PF_setmodel("*N")` submodel bounds, zero-alloc string ops,
    `SPAWNFLAG_NOT_*` filtering, live `droptofloor`, `SV_CheckBottom`, `SV_movestep`,
    `SV_MoveToGoal`, PVS `PF_checkclient`, auto-aim `PF_aim`, `Write*` temp-entity
    dispatch, and `changelevel` `parm1..16` carry-over), BSP world & `SOLID_BSP` submodel
    clipnode collision & `sv_phys` (`MOVETYPE_PUSH` `ltime`, rider carrying, and
    `EV_BLOCKED` revert), Protocol v15 codec & deterministic 1.0× `.dem` playback
    (`SVC_SIGNONNUM(3) -> 4`, initial `SVC_TIME` snap, `CL_RelinkEntities` smooth origin +
    shortest-angle interpolation, 100-unit teleport snap, `EF_*` dlights), keyboard/WASD/
    rebinding/mouse-look/gamepad input, menu pause & viewangle preservation, atomic
    `SAVEGAME_VERSION = 5` chunked scoped saves, WAV parsing + 3D panning + bit-exact SIMD
    vs scalar 48 kHz mixing, UDP loopback handshake/datagrams + offline `Denied` fallback,
    end-to-end `QuakeEngine` execution on synthetic fixtures, and 1x/2x/4x frame-time
    benchmarks (`~0.19 ms` at `320x200`, `~0.67 ms` at `640x400`, `~2.9 ms` at `1280x800`,
    and `~10 us` per 16.67 ms 48 kHz 4-channel SIMD audio chunk).
  - Headless verification against official Quake 1.06 Shareware `PAK0.PAK` (kept outside
    the repository): real `progs.dat`, `gfx.wad`, `start`, `e1m1`, 2,500-frame 1.0× soaks
    of `demo1.dem` (`e1m3`), `demo2.dem` (`e1m4`), and `demo3.dem` (`e1m6`), and end-to-end
    `--smoke-gameplay` (boot `quake.rc` attract loop → menu → New Game → WASD + mouse-look
    + shotgun fire + 48 kHz audio → menu pause → `e1m1` → atomic save/load `s0`) all run
    deterministically at 1x–4x (`1280x800` 4x means: `~4.6–5.5 ms` on 300-frame `demo1`,
    `~5.7 ms` on 180-frame `demo2`, `~6.6 ms` on 180-frame `demo3`, `~6.9 ms` on `e1m1`,
    and `~9.1–9.4 ms` on `start`), with visual 4:3 frame inspection confirming lightmapped
    BSPs, dual-layer sky, lava/water warp, MDLs, non-clipping weapon viewmodel, console,
    and status bar.
  - Real GamePKG 0.5.x CLI pipeline: `gamepkg pack`, `gamepkg verify` (strict
    AST & portability scanner), `gamepkg install`, and `gamepkg build com.gamepkg.quake --optimized`
    (object-import symbol audit + native linking) all pass cleanly.
- **Not yet qualified in this headless environment:**
  - Interactive playthrough on a physical Vulkan desktop (live window presentation, live
    audio output, physical mouse/gamepad feel) and real LAN/WAN multiplayer interoperability.
  - Registered `PAK1.PAK` episodes 2–4 (no copyrighted Quake data is included in this repository).

See [PLAN.md](PLAN.md) for the full milestone breakdown.

Upstream engine reference: https://github.com/id-Software/Quake
