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
