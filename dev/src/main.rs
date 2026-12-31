// Headless verification CLI for the GamePKG pure-Rust Quake port.
// Supports user-supplied PAK0.PAK (and optional PAK1.PAK) for deterministic
// map/demo frame hashing and frame-time profiling outside the GamePKG sandbox.

use std::fs;
use std::time::Instant;

use quake::qmath::fnv1a_32;
use quake::quake::QuakeEngine;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() <= 1 || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("quake-dev: headless Quake verification harness");
        println!("Usage: quake-dev --pak0 PATH [--pak1 PATH] [--scale 1..4] [--map NAME | --demo NAME] [--frames N] [--framehash] [--frametimes]");
        return;
    }

    let mut pak0_path: Option<String> = None;
    let mut pak1_path: Option<String> = None;
    let mut scale: usize = 1;
    let mut map_name: Option<String> = None;
    let mut demo_name: Option<String> = None;
    let mut frames: usize = 60;
    let mut show_hash = false;
    let mut show_times = false;
    let mut show_profile = false;
    let mut smoke_gameplay = false;
    let mut dump_ppm: Option<String> = None;

    let mut i: usize = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--pak0" if i + 1 < args.len() => {
                pak0_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--pak1" if i + 1 < args.len() => {
                pak1_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--scale" if i + 1 < args.len() => {
                scale = args[i + 1].parse::<usize>().unwrap_or(1).clamp(1, 4);
                i += 2;
            }
            "--map" if i + 1 < args.len() => {
                map_name = Some(args[i + 1].clone());
                i += 2;
            }
            "--demo" if i + 1 < args.len() => {
                demo_name = Some(args[i + 1].clone());
                i += 2;
            }
            "--frames" if i + 1 < args.len() => {
                frames = args[i + 1].parse::<usize>().unwrap_or(60);
                i += 2;
            }
            "--framehash" => {
                show_hash = true;
                i += 1;
            }
            "--frametimes" => {
                show_times = true;
                i += 1;
            }
            "--profile" => {
                show_profile = true;
                i += 1;
            }
            "--smoke-gameplay" => {
                smoke_gameplay = true;
                i += 1;
            }
            "--dump-ppm" if i + 1 < args.len() => {
                dump_ppm = Some(args[i + 1].clone());
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    let Some(p0) = pak0_path else {
        eprintln!("error: --pak0 PATH is required");
        std::process::exit(2);
    };
    let mut raw_paks: Vec<Vec<u8>> = Vec::new();
    match fs::read(&p0) {
        Ok(b) => raw_paks.push(b),
        Err(e) => {
            eprintln!("error reading {}: {}", p0, e);
            std::process::exit(1);
        }
    }
    if let Some(p1) = pak1_path {
        match fs::read(&p1) {
            Ok(b) => raw_paks.push(b),
            Err(e) => {
                eprintln!("error reading {}: {}", p1, e);
                std::process::exit(1);
            }
        }
    }

    if smoke_gameplay {
        run_smoke_gameplay(raw_paks, scale);
        return;
    }

    let mut engine = QuakeEngine::init(raw_paks, scale);
    if let Some(m) = map_name {
        engine.cmds.add_text(&format!("map {}", m));
    } else if let Some(d) = demo_name {
        engine.cmds.add_text(&format!("playdemo {}", d));
    }

    let mut times_us: Vec<u128> = Vec::with_capacity(frames);
    for _ in 0..frames {
        let t0 = Instant::now();
        engine.step_engine_frame(1.0 / 60.0);
        times_us.push(t0.elapsed().as_micros());
    }

    if show_profile && engine.world.client_active && engine.world.world_bsp.is_some() {
        let iters = 30usize;
        let mut rgba = vec![0u8; engine.video.width * engine.video.height * 4];
        let t0 = Instant::now();
        for _ in 0..iters {
            engine.video.clear(0);
        }
        let clear_us = t0.elapsed().as_micros() / (iters as u128);

        let view_h = engine.video.height - 24 * engine.video.scale;
        let t1 = Instant::now();
        for _ in 0..iters {
            engine.video.clear_zbuf_rows(view_h);
        }
        let zclear_us = t1.elapsed().as_micros() / (iters as u128);

        let t2 = Instant::now();
        for _ in 0..iters {
            engine.world.render_scene(&mut engine.video, &mut engine.gfx, 90.0, false);
        }
        let render_us = t2.elapsed().as_micros() / (iters as u128);

        let t3 = Instant::now();
        for _ in 0..iters {
            engine.world.draw_status_bar(&mut engine.video, &mut engine.gfx);
        }
        let sbar_us = t3.elapsed().as_micros() / (iters as u128);

        let t4 = Instant::now();
        for _ in 0..iters {
            engine.video.to_rgba_slice(&mut rgba);
        }
        let rgba_us = t4.elapsed().as_micros() / (iters as u128);

        let t5 = Instant::now();
        for _ in 0..iters {
            engine.world.render_scene(&mut engine.video, &mut engine.gfx, 90.0, true);
        }
        let render_fb_us = t5.elapsed().as_micros() / (iters as u128);

        println!(
            "profile_us: clear={} zclear={} render_scene={} (fullbright={}) sbar={} to_rgba={}",
            clear_us, zclear_us, render_us, render_fb_us, sbar_us, rgba_us
        );
    }

    if let Some(ppm_path) = dump_ppm {
        let w = engine.video.width;
        let h = engine.video.height;
        let mut rgba = vec![0u8; w * h * 4];
        engine.video.to_rgba_slice(&mut rgba);
        let mut ppm = format!("P6\n{} {}\n255\n", w, h).into_bytes();
        ppm.reserve(w * h * 3);
        for px in rgba.chunks_exact(4) {
            ppm.push(px[0]);
            ppm.push(px[1]);
            ppm.push(px[2]);
        }
        if let Err(e) = fs::write(&ppm_path, &ppm) {
            eprintln!("error writing {}: {}", ppm_path, e);
        }
    }

    let hash = fnv1a_32(&engine.video.frame);
    println!(
        "quake-dev: {}x{} frames={} map='{}' faces={} mdl_tris={} audio_frames={}",
        engine.video.width,
        engine.video.height,
        frames,
        engine.world.map_name,
        engine.world.last_render_stats.bsp_faces_drawn,
        engine.world.last_render_stats.mdl_tris_drawn,
        engine.sound.total_frames_mixed,
    );
    if show_hash {
        println!("framehash=0x{:08x}", hash);
    }
    if show_times && !times_us.is_empty() {
        times_us.sort_unstable();
        let mean_us = times_us.iter().sum::<u128>() / (times_us.len() as u128);
        let p95 = times_us[(times_us.len() * 95 / 100).min(times_us.len() - 1)];
        let max = *times_us.last().unwrap_or(&0);
        println!(
            "frametimes_us: mean={} p95={} max={}",
            mean_us, p95, max
        );
    }
}

fn run_smoke_gameplay(raw_paks: Vec<Vec<u8>>, scale: usize) {
    use quake::gamepkg::{audio_capture_take, mock_save_reset, InputEvent};
    use quake::input::{
        IN_EVT_KEY_DOWN, IN_EVT_KEY_UP, IN_EVT_MOUSE_DOWN, IN_EVT_MOUSE_UP, IN_EVT_RELATIVE,
        K_ENTER, K_ESCAPE,
    };
    use quake::progs::{EV_HEALTH, EV_ORIGIN};
    use quake::protocol::{STAT_AMMO, STAT_HEALTH, STAT_SHELLS};

    mock_save_reset(true);
    let _ = audio_capture_take();

    // 1. Boot with quake.rc -> demo attract loop.
    let mut engine = QuakeEngine::init(raw_paks, scale);
    for _ in 0..30 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    assert!(engine.world.demo.active, "expected demo attract loop after quake.rc boot");
    assert_eq!(engine.world.signon, 4, "expected signon == 4 during 1x demo playback");
    println!("[SMOKE] 1. Boot + quake.rc demo attract OK (map='{}', cl_time={:.2})", engine.world.map_name, engine.world.cl_time);

    // 2. Open menu (Escape) -> Single Player (Enter) -> New Game (Enter) -> spawns `start`.
    engine.dispatch_quake_key(K_ESCAPE, true);
    assert!(engine.menu.is_open(), "Escape must open main menu");
    engine.dispatch_quake_key(K_ENTER, true); // Single Player
    engine.dispatch_quake_key(K_ENTER, true); // New Game
    for _ in 0..20 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    assert!(engine.world.server_active, "New Game must spawn local server");
    assert_eq!(engine.world.map_name, "start", "New Game must load `start`");
    assert!(engine.wants_mouse_capture(), "Active gameplay must capture mouse");
    println!("[SMOKE] 2. Menu -> New Game -> `start` OK (health={}, shells={})", engine.world.stats[STAT_HEALTH], engine.world.stats[STAT_SHELLS]);

    // 3. Mouse-look + walk forward + fire shotgun!
    let org0 = engine.world.vm.edicts[1].get_vec3(EV_ORIGIN);
    let yaw0 = engine.world.viewangles[1];
    let shells0 = engine.world.stats[STAT_SHELLS];

    engine.handle_input_event(InputEvent {
        device: 2, timestamp_ns: 1, kind: IN_EVT_RELATIVE, code: 0, x: 25.0, y: -5.0, contact: 0,
    });
    engine.handle_input_event(InputEvent {
        device: 1, timestamp_ns: 2, kind: IN_EVT_KEY_DOWN, code: 0x1a, x: 0.0, y: 0.0, contact: 0, // W
    });
    engine.handle_input_event(InputEvent {
        device: 2, timestamp_ns: 3, kind: IN_EVT_MOUSE_DOWN, code: 1, x: 0.0, y: 0.0, contact: 0, // LMB fire
    });
    for _ in 0..25 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    engine.handle_input_event(InputEvent {
        device: 2, timestamp_ns: 4, kind: IN_EVT_MOUSE_UP, code: 1, x: 0.0, y: 0.0, contact: 0,
    });
    engine.handle_input_event(InputEvent {
        device: 1, timestamp_ns: 5, kind: IN_EVT_KEY_UP, code: 0x1a, x: 0.0, y: 0.0, contact: 0,
    });
    for _ in 0..10 {
        engine.step_engine_frame(1.0 / 60.0);
    }

    let org1 = engine.world.vm.edicts[1].get_vec3(EV_ORIGIN);
    let dist_moved = ((org1[0] - org0[0]).powi(2) + (org1[1] - org0[1]).powi(2)).sqrt();
    let yaw1 = engine.world.viewangles[1];
    let shells1 = engine.world.stats[STAT_SHELLS];
    assert!(dist_moved > 30.0, "player should walk forward on W (moved={:.1})", dist_moved);
    assert!((yaw1 - yaw0).abs() > 0.5, "mouse delta should rotate view yaw");
    assert!(shells1 < shells0, "firing shotgun must consume shells ({} -> {})", shells0, shells1);
    let (pcm, submits) = audio_capture_take();
    let peak_pcm = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    assert!(submits > 30 && peak_pcm > 500, "shotgun fire must produce non-silent 48kHz audio (peak={})", peak_pcm);
    println!("[SMOKE] 3. Walk + Mouse-look + Shotgun fire + 48kHz Audio OK (moved={:.1}u, yaw {:.1}->{:.1}, shells {}->{}, audio_peak={})", dist_moved, yaw0, yaw1, shells0, shells1, peak_pcm);

    // 4. Open menu: verify pause + viewangles preserved!
    let ang_before_menu = engine.world.viewangles;
    let sv_time_before_menu = engine.world.sv_time;
    engine.dispatch_quake_key(K_ESCAPE, true);
    assert!(engine.menu.is_open());
    assert!(!engine.wants_mouse_capture());
    for _ in 0..15 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    assert_eq!(engine.world.sv_time, sv_time_before_menu, "menu must pause single-player");
    assert_eq!(engine.world.viewangles, ang_before_menu, "menu must preserve viewangles");
    engine.dispatch_quake_key(K_ESCAPE, true);
    assert!(!engine.menu.is_open());
    println!("[SMOKE] 4. Menu pause & viewangle preservation OK");

    // 5. Load e1m1, walk, save slot s0, mutate health, reload s0, verify restoration!
    engine.cmds.add_text("map e1m1");
    for _ in 0..30 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    assert_eq!(engine.world.map_name, "e1m1");
    engine.world.vm.edicts[1].set_f32(EV_HEALTH, 73.0);
    engine.world.stats[STAT_HEALTH] = 73;
    engine.cmds.add_text("save s0");
    engine.step_engine_frame(1.0 / 60.0);
    engine.world.vm.edicts[1].set_f32(EV_HEALTH, 19.0);
    engine.world.stats[STAT_HEALTH] = 19;
    engine.cmds.add_text("load s0");
    for _ in 0..5 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    assert_eq!(engine.world.map_name, "e1m1");
    assert_eq!(engine.world.stats[STAT_HEALTH], 73, "load s0 must restore health=73");
    assert!(engine.world.stats[STAT_AMMO] > 0);
    println!("[SMOKE] 5. e1m1 + atomic save/load s0 round-trip OK (health={}, ammo={}, faces={})", engine.world.stats[STAT_HEALTH], engine.world.stats[STAT_AMMO], engine.world.last_render_stats.bsp_faces_drawn);
    println!("[SMOKE] ALL LIVE SHAREWARE GAMEPLAY CHECKS PASSED!");
}
