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
