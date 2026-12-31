# Quake (1996, id Tech 2) Native-Services Port — Plan

## Goal

Build a 100% pure-Rust, dependency-free, safe native port of **Quake (1996, id Tech 2)**
for **GamePKG** (`com.gamepkg.quake`) using only the audited GamePKG 0.5.x
`native_services` SDK (`game_main`).

## Upstream Behaviour Reference

- **id Software Quake (`WinQuake` / `QW`):** https://github.com/id-Software/Quake (GPL-2.0)
- All engine subsystems (PAK, WAD2, LMP, BSP v29, MDL v6, SPR v1, QuakeC `progs.dat`
  VM v6, cvar/cmd, physics/SV/CL, protocol/DEM, 48 kHz sound mixer, UDP networking)
  are original safe Rust implementations matching id Tech 2 semantics without C/C++
  FFI or emulation.
- Never commit `PAK0.PAK`, `PAK1.PAK`, extracted Quake assets, saves, private
  signing keys, or verification dumps.

## GamePKG 0.5.x Host Contract & AST Admission Rules

All source files under `quake/source/src/` are scanned by `GamePKG/src/source.rs`
(`gamepkg-source-scan-v2`) and `GamePKG/src/portability.rs`:

1. **Zero Cargo dependencies:** `source/Cargo.toml` has `build = false` and no
   `[dependencies]`; `source/Cargo.lock` is root-only and its exact SHA-256 is
   pinned in `quake/manifest.toml` (`lockfile_sha256`).
2. **Entry point:** `native_services = true`, `native_service_entry = "game_main"`,
   exporting `pub fn game_main()`. Never use retired `game_tick`.
3. **Strict AST restrictions (zero exceptions in `quake/source/src/`):**
   - Zero `unsafe`, zero `extern`, zero C/C++ FFI, zero raw pointers.
   - Zero attributes (`#[...]`) including `#[derive(...)]`, `#[inline]`, `#[allow(...)]`,
     and `///` doc comments (use plain `//` comments only).
   - Zero macros (`vec!`, `format!`, `println!`, `assert!`, `matches!`, `macro_rules!`,
     `include_bytes!`, `include_str!`, `include!`).
   - Zero closures, zero bare function pointers, zero `type` aliases, zero `trait`
     declarations, zero trait bounds, zero `dyn Trait` / `impl Trait`, zero indirect calls.
   - Zero `use ... as ...` renames or `use ...::*` globs.
   - Multi-segment enum unit variant paths (`Enum::VARIANT`) must use ALL_UPPERCASE
     identifiers (`A-Z`, `0-9`, `_`).
   - Never use reserved identifiers (`fs`, `io`, `os`, `thread`, `net`, `process`,
     `env`, `libc`, `unsafe`, `extern`, `include*`, `__gamepkg_*`) anywhere—our
     networking module is named `qnet`.
   - Never reuse a function name as a local variable binding.
   - Explicit endian conversions must use fixed-width qualified forms
     (`u32::from_le_bytes(...)`, `i16::to_le_bytes(...)`, never `.to_le_bytes()`
     method calls and never `to_ne_bytes`/`isize`/`size_of`).
   - Keep every `.rs` file well under the 131,072-token budget, 64 nesting depth,
     and 2,048 expression-complexity budget.
4. **User-supplied data (`PAK0.PAK` / `PAK1.PAK`):**
   - `quake/manifest.toml` declares `[[roms]]` with `id = "quake_pak0"` so both
     Shareware (`PAK0.PAK` alone) and Registered Quake launch cleanly on Linux and
     Windows (GamePKG requires every declared `[[roms]]` entry at launch).
   - At runtime, `runtime.rs` mounts every kind-3 ROM grant in order (supporting
     both `PAK0.PAK` and any additional supplied PAK grant) via `file_rom_view` /
     `file_read` in place with zero extraction.
   - `dev/quake-dev` accepts `--pak0 <path>` and optional `--pak1 <path>`.

## Rendering Strategy Decision

**Chosen path: SIMD-accelerated 1x–4x software renderer first, with a clean boundary
for a future GamePKG 0.5.0 `native_runtime.graphics` Vulkan Slang upgrade.**

Rationale:
- Reaches full authentic Quake visual parity fast (exact `palette.lmp` + `colormap.lmp`
  indexed lighting, fullbright pixels, lightmap style animation, BSP PVS/frustum
  traversal, perspective-correct Z-buffered spans, Gouraud-shaded MDL alias models,
  SPR sprites, dual-layer scrolling sky, turbulent water warp, dynamic lights,
  underwater warp, palette flashes, console, HUD, status bar, and menus).
- Runs identically and deterministically in headless `dev/` verification tests (no
  GPU driver variance) AND on every GamePKG Vulkan desktop host via
  `gamepkg::image_create` + `gamepkg::present`, supporting `--render-scale 1..4`
  (`320x200` through `1280x800`), `--aspect-ratio 4:3|16:9`, and
  `--antialiasing off|fxaa|smaa`.
- Uses GamePKG's compile-time SIMD helpers (`simd_u32x8_*`, `simd_f32x8_*`) for
  palette RGBA8 expansion, span/lightmap interpolation, and audio mixing.
- Scene traversal, BSP/MDL/SPR data structures, and surface lightmap caching are
  decoupled from the rasterizer so a future Phase 7 `native_runtime.graphics` Slang
  Vulkan pipeline backend can plug in without rewriting engine subsystems.

## Module Layout (`quake/source/src/`)

- `lib.rs` — module tree & `pub fn game_main()`.
- `runtime.rs` — GamePKG service loop: ROM grants, save grant, launch options,
  resizable window aspect fit, `Alt+Enter`/`Alt+F4`/backtick stats overlay,
  keyboard/mouse/gamepad pump, 72 Hz max host tick pacing (`monotonic` / `wait_until`),
  audio submission, and UDP service bridge.
- `overlay.rs` — backtick (`` ` ``) live stats overlay (3x5 bitmap font into RGBA8).
- `qmath.rs` — Quake 3D vector/angle/matrix/plane math (`vec3`, `angle_vectors`,
  `box_on_plane_side`, fixed-point helpers).
- `pak.rs` — Quake `PACK` archive reader & virtual layered filesystem (`pak0` +
  optional `pak1`, case-insensitive path lookup, zero extraction).
- `wad.rs` — Quake `WAD2` (`gfx.wad`) & `LMP` pic/palette/colormap/conchars loader.
- `cvar.rs` — Quake `cvar` registry & `cmd` console command tokenizer/buffer/aliases/
  bindings (explicit `enum` + `match` command dispatch, zero function pointers).
- `console.rs` — Quake drop-down console ring buffer, history, input line, and 2D draw.
- `video.rs` — 1x–4x framebuffer, `palette.lmp` / `colormap.lmp`, gamma/shift blends,
  SIMD 8-pixel-wide RGBA8 LUT conversion, 2D pic/char/HUD/status bar/menu drawing.
- `bsp.rs` — Quake BSP v29 loader (entities, planes, miptex, vertices, vis/PVS RLE
  decompression, nodes, texinfo, faces, lightmaps, clipnodes, leaves, marksurfaces,
  edges, surfedges, brush submodels).
- `mdl.rs` — Quake Alias model (`IDPO` v6) loader (skins, skin groups, texture
  coords, triangles, pose frames, frame groups, vertex normals table).
- `spr.rs` — Quake Sprite (`IDSP` v1) loader (single frames and frame groups).
- `render.rs` — Software 3D renderer: frustum + PVS culling, lightmap style cache,
  dynamic lights, perspective-correct BSP polygon/span rasterizer with Z-buffer,
  sky scrolling, water warp, MDL Gouraud triangle rasterizer, SPR billboard
  rasterizer, viewmodel rendering, and particles.
- `progs.rs` — QuakeC (`progs.dat` v6) loader, string table, global/entity field
  storage, safe bounds-checked bytecode VM (all 66 opcodes, integer function IDs,
  zero function pointers) + QuakeC builtin dispatch (`enum` + `match`).
- `physics.rs` — Quake BSP hull collision (`SV_HullPointContents`,
  `SV_RecursiveHullCheck`, `SV_Move`), entity movement (`sv_phys`: walk, step,
  toss, bounce, fly, push, noclip), triggers, and area grid links.
- `protocol.rs` — Quake net/demo message serializer & parser (`svc_*` / `clc_*`
  protocol v15), `.dem` demo reader/player (`demo1.dem`–`demo3.dem`).
- `world.rs` — Integrated server (`sv`) + client (`cl`) state, entity baselines,
  player input (`usercmd_t`), HUD/status bar/menu state, and scoped save/load
  serialization (`s0.sav`–`s11.sav` via GamePKG private save grant).
- `input.rs` — USB HID scancodes -> Quake key codes (`K_*`), key rebinding table,
  mouse-look (yaw/pitch + sensitivity + `m_pitch`), gamepad analog/button mapping.
- `sound.rs` — WAV loader from PAK, spatialized channel mixer (ambient + dynamic
  channels, looping cues, stereo attenuation), 48 kHz stereo PCM16 resampler using
  GamePKG `simd_f32x8_*` / `simd_u32x8_*` helpers.
- `qnet.rs` — Quake UDP protocol (control/connectionless `CCREQ_*`/`CCREP_*` and
  reliable/unreliable datagram framing) wired to GamePKG `gamepkg::network` UDP
  operations 10–13, with clean offline fallback when networking is disabled.
- `quake.rs` — Top-level `QuakeEngine` orchestrating boot, console, menu, demo
  attract loop, single-player simulation, saves, audio, and multiplayer ticks.

## Milestones & Verification Checklist

- [x] **Milestone 0 — Scaffold & Packaging Gate**
  - Top-level docs (`README.md`, `QUAKE.md`, `PLAN.md`, `AGENTS.md`, `WORKSPACE.md`,
    `LICENSE`, `NOTICE`, `creator-identity.json`, `.gitignore`).
  - `quake/` package (`manifest.toml`, `thumbnail.png`, `LICENSE`, `NOTICE`,
    `CREDITS.md`, `shaders/main.slang`, `source/Cargo.toml`, `source/Cargo.lock`,
    `source/src/lib.rs`, `runtime.rs`, `overlay.rs`).
  - `dev/` headless harness + GamePKG shim (`dev/src/gamepkg.rs`).
  - Verified: `cargo test --release` (2 passed), `gamepkg pack`, `gamepkg verify`,
    `gamepkg install`, and `gamepkg build com.gamepkg.quake --optimized` all pass.
- [x] **Milestone 1 — PAK / WAD2 / LMP + Console / Cvar / HUD Boot**
  - `pak.rs`, `wad.rs`, `cvar.rs`, `console.rs`, `video.rs`, `qmath.rs`.
  - Synthetic PAK + WAD2 + palette/colormap/conchars/LMP fixtures in `dev/`.
  - Boots into authentic Quake console / title / HUD screen at 1x–4x scale with
    SIMD RGBA8 conversion.
  - Verified: 6 `dev/` unit tests pass, `gamepkg pack`/`verify`/`install`/`build --optimized` pass.
- [x] **Milestone 2 — BSP v29 + MDL + SPR + Software 3D Renderer**
  - `bsp.rs`, `mdl.rs`, `spr.rs`, `render.rs`.
  - PVS RLE decompression, BSP frustum culling, lightmaps, sky/water warp,
    perspective-correct Z-buffered rasterization, MDL Gouraud meshes, SPR sprites.
  - Synthetic BSP v29 + MDL + SPR rendering tests in `dev/` (1x–4x scale, depth
    occlusion, PVS visibility, lightmap modulation, sky/water animation).
  - Verified: 9 `dev/` unit tests pass, `gamepkg pack`/`verify`/`install`/`build --optimized` pass.
- [x] **Milestone 3 — QuakeC (`progs.dat`) VM + Builtins + Server/Client + Demo Playback**
  - `progs.rs`, `physics.rs`, `protocol.rs`, `world.rs`.
  - Full QuakeC v6 bytecode interpreter, builtin table, hull collision/physics,
    protocol v15 parser, and `.dem` demo playback (`demo1.dem`–`demo3.dem`).
  - Synthetic `progs.dat` bytecode & builtin execution tests, hull trace tests,
    and synthetic `.dem` playback determinism tests in `dev/`.
  - Verified: 12 `dev/` unit tests pass, `gamepkg pack`/`verify`/`install`/`build --optimized` pass.
- [x] **Milestone 4 — Full Input (Mouse-Look, Keyboard, Gamepad) + Menus + Gameplay + Scoped Saves**
  - `input.rs`, `menu.rs`, `savegame.rs`: USB HID -> Quake `K_*` mapping, key rebinding,
    mouse-look, gamepad merging, interactive menus, and atomic `SAVEGAME_VERSION = 5`
    scoped save/load slots via GamePKG save grant (`file_open`/`file_write`/`file_sync`/`file_replace`).
  - Verified: 15 `dev/` unit tests pass, `gamepkg pack`/`verify`/`install`/`build --optimized` pass.
- [x] **Milestone 5 — 48 kHz SIMD Audio Mixer**
  - `sound.rs`: WAV parser (8-bit, 16-bit, `cue ` loop points), 3D spatial stereo
    attenuation, looping sounds, 48 kHz stereo PCM16 resampling and SIMD (`simd_f32x8_*`)
    mixing/clamping, bit-exact SIMD vs scalar equivalence tests.
  - Verified: 17 `dev/` unit tests pass, `gamepkg pack`/`verify`/`install`/`build --optimized` pass.
- [x] **Milestone 6 — UDP Networking + Launch Options + Full End-to-End Verification**
  - `qnet.rs`: Quake UDP control + datagram protocol over `gamepkg::network`
    (ops 8, 10–13) with clean offline mode when `network` is denied/unavailable.
  - `quake.rs` & final `runtime.rs`: Full `QuakeEngine` orchestrating boot,
    `quake.rc`, console, menus, demo attract loop, single-player gameplay,
    scoped saves, 48 kHz SIMD audio, UDP networking, launch options
    (`--render-scale 1..4`, `--fullscreen`/`--windowed`, `--aspect-ratio 4:3|16:9`,
    `--antialiasing off|fxaa|smaa`), cursor capture/release, `Alt+Enter`, `Alt+F4`,
    and backtick stats overlay.
  - Upgraded `dev/src/main.rs` (`quake-dev`) headless CLI (`--pak0`, `--pak1`,
    `--scale`, `--map`, `--demo`, `--frames`, `--framehash`, `--frametimes`).
- [x] **Milestone 7 — Upstream id Tech 2 Exactness & Hot-Path Optimization Pass**
  - **Exactness parity (`WinQuake` differential pass):**
    - `bsp.rs`: `+0..+9` animated wall texture sequences cycling at authentic 5 Hz,
      plus power-of-two UV bitmask metadata (`w_mask`, `h_mask`, `is_pot`).
    - `physics.rs`: Real BSP submodel clipnode hull tracing (`trace_submodel_hull`
      with `root_head` backoff matching `SV_ClipMoveToEntity` / `SV_RecursiveHullCheck`),
      live BSP passed into all trigger/impact/think QuakeC callbacks, and authentic
      `MOVETYPE_PUSH` entity `ltime` scheduling with clamped `movetime` matching
      `SV_Physics_Pusher`.
    - `progs.rs`: `PF_setmodel("*N")` auto-populating brush submodel `mins`/`maxs`/`size`,
      `SPAWNFLAG_NOT_EASY`/`NOT_MEDIUM`/`NOT_HARD`/`NOT_DEATHMATCH` filtering with
      live BSP during `spawn_entities_from_bsp_text_with_bsp`, zero-allocation
      `OP_EQ_S`/`OP_NE_S`/`OP_NOT_S`, and `OP_DONE`/`OP_RETURN` return-slot parity.
    - `world.rs`: Aligned `*1..*N` precache table with `ModelCache`, and authentic
      `CL_RelinkEntities` smooth origin + shortest-angle interpolation with 100-unit
      teleport snap and `EF_BRIGHTLIGHT`/`EF_DIMLIGHT`/`EF_MUZZLEFLASH` dynamic lights.
  - **Hot-path optimizations:**
    - `render.rs`: Front-to-back BSP tree traversal with conservative behind-camera
      AABB culling and zero-alloc `drawn_faces_scratch`, per-face pre-baked
      lightmaps (`BakedLightmap` folding 4 styles + projected dlights once per face),
      256-entry `TURB_SIN` lookup table for water/lava warp, `y`-sorted scanline
      edge-walking with authentic Quake 16-pixel affine span subdivision (`D_DrawSpans16`),
      and power-of-two bitmask texture wrapping for BSP & MDL triangles.
    - `sound.rs`: Zero-allocation stack PCM chunk submission, slice `.fill(0.0)`
      buffer clearing, and fast phase-only advance for silent/out-of-range channels.
  - **Verified:** 25/25 `dev/` unit, exactness & benchmark tests pass (`cargo test --release`),
    and `gamepkg pack` / `gamepkg verify` / `gamepkg install` /
    `gamepkg build com.gamepkg.quake --optimized` all pass cleanly.
    - Headless release benchmark (`milestone7_exact_opt`, synthetic lit BSP+dlight+water+MDL+SPR+particles):
      - `1x` (`320x200`): `~486 us` 3D + `~16 us` SIMD RGBA8 (`~0.50 ms` total)
      - `2x` (`640x400`): `~1,887 us` 3D + `~67 us` SIMD RGBA8 (`~1.95 ms` total)
      - `4x` (`1280x800`): `~7,641 us` 3D + `~331 us` SIMD RGBA8 (`~7.97 ms` total)
      - `48 kHz` SIMD audio (4 spatial channels, 800 stereo frames): `~11 us`
- [x] **Milestone 8 — Retail Gameplay & Visual Fidelity Completeness Pass**
  - **Monster AI & navigation (`physics.rs`, `progs.rs`):** Authentic `SV_CheckBottom`,
    `SV_movestep` (18-unit stair stepping, ledge guard, flying/swimming vertical chase),
    `SV_MoveToGoal` (8-direction cardinal/diagonal obstacle steering), PVS + `FL_NOTARGET`
    `PF_checkclient`, and vertical cone auto-aim `PF_aim`.
  - **Moving brush physics (`physics.rs`):** Authentic `SV_PushMove` carrying standing
    riders and overlapping entities on elevators/doors, reverting and invoking `EV_BLOCKED`
    when crushed into solid geometry, with strict flush-surface interior testing.
  - **QuakeC single-player effects & lighting (`world.rs`, `render.rs`):** Live `fx.msg_buf`
    dispatch into `parse_server_message` (activating QuakeC `Write*` `TE_EXPLOSION`,
    `TE_GUNSHOT`, `TE_SPIKE`, `TE_TELEPORT`, `TE_LIGHTNING1..3`, `SVC_INTERMISSION`,
    monster/secret counters), Z-buffered 3D lightning beams (`render_beams`),
    BSP floor lightmap + dynamic light sampling (`R_LightPoint` / `sample_light_point`)
    for static/dynamic/viewmodel MDLs, `V_CalcBob` camera bob, `EV_PUNCHANGLE`/`EV_FIXANGLE`,
    and `r_drawviewmodel` cvar support.
  - **Level transitions, cheats & pacing (`world.rs`, `quake.rs`, `runtime.rs`):**
    `parm1..parm16` carry-over via `SetChangeParms` / `SetNewParms` / `PF_setspawnparms`
    across `changelevel`, full `give h/a/s/n/r/c/2..8`, `notarget`, and `fly` cheats,
    and 250 ms spiral-of-death tick pacing clamp in `game_main`.
  - **Verified:** 31/31 `dev/` unit, exactness, gameplay & benchmark tests pass
    (`cargo test --release`), and `gamepkg pack` / `gamepkg verify` / `gamepkg install` /
    `gamepkg build com.gamepkg.quake --optimized` all pass cleanly.
- [x] **Milestone 9 — Official Shareware `PAK0.PAK` Verification & 4x (`1280x800`) Optimization Pass**
  - **Shareware verification (tested externally outside Git with official Quake 1.06 Shareware `PAK0.PAK`, SHA-256 `35a9c55e5e5a284a159ad2a62e0e8def23d829561fe2f54eb402dbc0a9a946af`):**
    - Verified real `progs.dat`, `gfx.wad`, `maps/start.bsp`, `maps/e1m1.bsp`, and `demo1.dem`–`demo3.dem` (`e1m3`/`e1m4`/`e1m6`) boot, simulate, render, and mix 48 kHz audio deterministically (`framehash` bit-exact across runs), with visual inspection confirming BSP lightmaps, dual-layer sky, lava warp, status bar, console, viewmodel, and Gouraud MDLs at 2x and 4x.
    - Added `--dump-ppm PATH` and `--profile` subsystem breakdown options to `dev/src/main.rs` (`quake-dev`, dev harness only).
  - **4x (`1280x800`) rendering & runtime optimizations (`bsp.rs`, `render.rs`, `world.rs`, `video.rs`):**
    - **5-plane camera frustum culling (`CameraView`, `aabb_in_frustum`, `sphere_in_frustum`):** Added normalized inward left/right/top/bottom frustum planes on BSP nodes, BSP leaves, brush submodels, MDLs, and sprites.
    - **Entity PVS + frustum culling & vertex caching (`world.rs`, `render.rs`):** Shared single-pass camera PVS across world BSP and static/dynamic entities before `sample_light_point`, added `MdlScratch` vertex-transform cache, 2D screen-space clockwise back-face culling, and 2D screen-bounds rejection (cutting `e1m1` `mdl_tris` from `9,038` to `22`, `start` from `6,009` to `723`, and `demo1` from `4,626` to `637`).
    - **16.16 fixed-point BSP/MDL/sky/turb spans & branchless 4-way unrolled inner loops (`render.rs`, `bsp.rs`):** Precomputed power-of-two `w_shift` and `tex_mask`, switched BSP/MDL/sky/turb span loops to 16.16 fixed-point stepping with endpoint-only bilinear lightmap & sky sampling (`sample_baked_lightmap_f32`, `sky_uv_for_world`), `span_z_classify` (all-occluded skip / partial / branchless 4-way unrolled all-visible path), 32-pixel spans at 2x–4x, incremental scanline edge walking, `18x18` (`MAX_LM_DIM = 18`) authentic lightmap grid with single-style fast baking, and unclipped `all_in` BSP face fast path.
    - **2D / zbuf / precache / per-frame hot paths (`video.rs`, `world.rs`, `cvar.rs`, `quake.rs`):** Added `clear_zbuf_rows(view_h)` skipping the status-bar rows, row-sliced scaled 2D drawing (`draw_fill`, `draw_pic`, `draw_pic_scaled_fullscreen`), O(new) `synced_fx_models`/`synced_fx_sounds` cursors in `drain_fx`, `CvarRegistry::generation` change-tracked cvar syncing (`synced_cvar_gen`) in `step_server_frame`, and offline `qnet.socket.is_some()` polling guard eliminating per-frame `String` allocations.
  - **Shareware visual & playback accuracy fixes (`render.rs`, `world.rs`, `cvar.rs`, `quake.rs`, `runtime.rs`):**
    - **Authentic 4:3 / 16:9 vertical projection (`CameraView::build_with_aspect`):** Fixed inverted `proj_y` to authentic WinQuake `R_ViewChanged` aspect scaling (`proj_y = proj_x * (5/6)` for 4:3 Mode 13h and `proj_x * (10/9)` for `--aspect-ratio 16:9`), eliminating vertical stretch and restoring authentic weapon framing.
    - **Non-clipping viewmodel depth range (`render_mdl_entity_with_depth`):** Applied `depth_offset = 1.0` to Z-buffer tests/writes only (keeping exact `1.0 / inv_z` perspective UV division and viewmodel self-Z-buffering) plus WinQuake `viewsize 100` vertical offset (`+2.0`) so viewmodels never clip into flush walls.
    - **Exact 1.0× `.dem` demo playback pacing (`world.rs`):** Fixed `SVC_SIGNONNUM` (`>= 3` transitions to `SIGNONS = 4`, matching `CL_SignonReply`) and initial `SVC_TIME` snapping (`prev == 0.0 || signon < 4`), eliminating 16× demo fast-forwarding and verified across 2,500-frame (~42 s each) soaks of `demo1` (`e1m3`), `demo2` (`e1m4`), and `demo3` (`e1m6`).
    - **Item pickup bonus flash (`cvar.rs`, `quake.rs`):** Wired QuakeC `stuffcmd("bf\n")` -> `CmdAction::BF` -> golden `bonus_flash`.
  - **Production-readiness & zero-allocation hardening (`runtime.rs`, `quake.rs`, `video.rs`, `bsp.rs`, `world.rs`, `savegame.rs`):**
    - **Tick-gated RGBA8 uploads (`runtime.rs`):** Only convert and upload the 4 MB RGBA8 framebuffer on actual rendered ticks (`need_upload`), reusing the cached `ImageDraw` vector and re-presenting the existing GPU image handle directly on window resize or stats-overlay toggles without re-uploading on high-rate mouse-move wakeups.
    - **Out-of-the-box WASD + mouse-wheel + menu pause (`quake.rs`):** Re-apply modern WASD and mouse-wheel weapon-cycle bindings after `exec quake.rc` runs 1996 `default.cfg`'s `unbindall` (preserving Arrow keys, `F6`/`F9`, and live rebinding), pause offline single-player cleanly while preserving exact `viewangles` when the menu or console is open, eliminate the 18–52 MB startup PAK clone, and honor `nosound`.
    - **Zero-allocation steady-state buffers & chunked saves (`video.rs`, `bsp.rs`, `world.rs`, `savegame.rs`):** Precompute cached `base_lut_rgba` on `Video`, reuse `pvs_scratch` via `BspModel::leaf_pvs_into` and `demo_pkt_scratch` across frames, set `EV_V_ANGLE` before `PlayerPreThink`, and chunk `atomic_write_save_file` into 64 KiB writes.
  - **Measured 4x (`1280x800`) performance on real Shareware `PAK0.PAK` (`dev/target/release/quake-dev`):**
    - `demo1` (60f / 300f `e1m3` at 1.0× pacing): `21,688 us` -> **`4.56–5.45 ms`** (300f mean, **~4x faster**, **183–219 FPS**)
    - `demo2` (180f `e1m4` at 1.0× pacing): mean **`5.67 ms` (176 FPS)**, p95 `6.61 ms`
    - `demo3` (180f `e1m6` at 1.0× pacing): mean **`6.56 ms` (152 FPS)**, p95 `7.12 ms`
    - `map start` (60f): `23,203 us` -> **`9.09–9.41 ms` (106–110 FPS, ~2.5x faster)**
    - `map e1m1` (60f): `22,579 us` -> **`6.89–6.93 ms` (144–145 FPS, ~3.3x faster)**
    - Synthetic `milestone7_exact_opt` 4x benchmark: `7,972 us` -> **`2.65–3.14 ms` (318–377 FPS)** (`1x`: `~0.19 ms`, `2x`: `~0.67 ms`, 48 kHz SIMD audio: `8–10 us`).
  - **Verified:** 36/36 `dev/` unit, exactness, gameplay, accuracy & benchmark tests pass
    (`cargo test --release`), live Shareware `--smoke-gameplay` flow (`quake.rc` -> menu ->
    New Game -> WASD + mouse-look + shotgun fire + 48 kHz audio -> menu pause -> `e1m1` ->
    save/load `s0`) passes end-to-end, 0 global `fn`-name collisions across 23 files, and
    `gamepkg pack` / `gamepkg verify` / `gamepkg install` / `gamepkg build com.gamepkg.quake --optimized`
    all pass cleanly.
  - Pending manual qualification outside CI: interactive playthrough on a physical
    Vulkan desktop (live window presentation, audio output, mouse/gamepad feel)
    and real LAN/WAN UDP interoperability against upstream WinQuake/QuakeSpasm.
- [ ] **Future (Phase 10, post-parity) — Optional Vulkan Slang `native_runtime.graphics` Backend**
  - Hardware Vulkan pipelines compiled from signed Slang shaders with depth + MSAA
    once qualified on a physical Vulkan desktop.
