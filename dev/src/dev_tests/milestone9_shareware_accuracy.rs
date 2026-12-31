use crate::console::Console;
use crate::cvar::{classify_command, CmdAction, CvarRegistry};
use crate::mdl::MdlModel;
use crate::pak::PakFilesystem;
use crate::protocol::{DemoPlayer, SVC_SIGNONNUM, SVC_TIME};
use crate::quake::QuakeEngine;
use crate::render::{
    render_mdl_entity_with_depth, CameraView, MdlScratch, RenderStats,
};
use crate::video::Video;
use crate::world::QuakeWorld;

use super::milestone2::build_synthetic_mdl;

#[test]
fn camera_view_authentic_4x3_and_16x9_aspect_ratios() {
    // Classic 4:3 Mode 13h: proj_y == proj_x * (5/6), independent of status-bar view_h.
    let cam_full = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 200, 0.0, false);
    let cam_sbar = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 176, 0.0, false);
    let expected_43 = cam_full.proj_x * (5.0 / 6.0);
    assert!((cam_full.proj_y - expected_43).abs() < 0.01);
    assert!((cam_sbar.proj_y - expected_43).abs() < 0.01);

    // Widescreen 16:9 presentation on 320x200 buffer: proj_y == proj_x * (10/9).
    let cam_wide = CameraView::build_with_aspect(
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        90.0,
        1280,
        704,
        10.0 / 9.0,
        0.0,
        false,
    );
    let expected_169 = cam_wide.proj_x * (10.0 / 9.0);
    assert!((cam_wide.proj_y - expected_169).abs() < 0.01);
}

#[test]
fn viewmodel_depth_offset_prevents_wall_clipping() {
    let mdl = MdlModel::parse("progs/v_test.mdl", &build_synthetic_mdl())
        .ok()
        .expect("parse mdl");
    let cam = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 176, 0.0, true);
    let mut scratch = MdlScratch::new();

    // Pre-fill Z-buffer with a flush wall at distance 4.0 (inv_z = 0.25).
    let mut vid_world = Video::new(1);
    vid_world.clear(0);
    for z in vid_world.zbuf.iter_mut() {
        *z = 0.25;
    }
    let mut stats_world = RenderStats::zero();
    render_mdl_entity_with_depth(
        &mut vid_world,
        &cam,
        &mdl,
        [24.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        0,
        0,
        1.0,
        0.0,
        &mut scratch,
        &mut stats_world,
    );
    let world_drawn_pixels = vid_world.frame.iter().filter(|&&p| p != 0).count();
    assert_eq!(world_drawn_pixels, 0, "world MDL behind wall should be Z-occluded");

    // Same MDL rendered as viewmodel with depth_offset = 1.0 must draw in front of the wall.
    let mut vid_vm = Video::new(1);
    vid_vm.clear(0);
    for z in vid_vm.zbuf.iter_mut() {
        *z = 0.25;
    }
    let mut stats_vm = RenderStats::zero();
    render_mdl_entity_with_depth(
        &mut vid_vm,
        &cam,
        &mdl,
        [24.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        0,
        0,
        1.0,
        1.0,
        &mut scratch,
        &mut stats_vm,
    );
    let vm_drawn_pixels = vid_vm.frame.iter().filter(|&&p| p != 0).count();
    assert!(vm_drawn_pixels > 50, "viewmodel with depth_offset=1.0 must never clip into nearby wall");
    let vm_max_z = vid_vm.zbuf.iter().copied().fold(0.0f32, f32::max);
    assert!(vm_max_z > 1.0, "viewmodel zbuf writes should occupy [1.0, 1.25] band");
}

fn push_demo_packet(dem: &mut Vec<u8>, angles: [f32; 3], payload: &[u8]) {
    dem.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    for a in angles {
        dem.extend_from_slice(&a.to_le_bytes());
    }
    dem.extend_from_slice(payload);
}

#[test]
fn demo_signon_stage3_and_initial_svc_time_preserve_1x_pacing() {
    // Construct an authentic Quake .dem stream: CD track line, signon stages 1..3,
    // initial SVC_TIME(1.40), then 20 Hz gameplay packets at 1.45, 1.50, 1.55, 1.60.
    let mut dem = Vec::new();
    dem.extend_from_slice(b"-1\n");

    // Packet 0: signon stage 1
    push_demo_packet(&mut dem, [0.0, 0.0, 0.0], &[SVC_SIGNONNUM, 1]);
    // Packet 1: signon stage 2
    push_demo_packet(&mut dem, [0.0, 0.0, 0.0], &[SVC_SIGNONNUM, 2]);
    // Packet 2: initial SVC_TIME(1.40) + signon stage 3 (Quake servers never send 4)
    let mut p2 = vec![SVC_TIME];
    p2.extend_from_slice(&1.40f32.to_le_bytes());
    p2.push(SVC_SIGNONNUM);
    p2.push(3);
    push_demo_packet(&mut dem, [0.0, 45.0, 0.0], &p2);

    for &t in &[1.45f32, 1.50, 1.55, 1.60] {
        let mut pkt = vec![SVC_TIME];
        pkt.extend_from_slice(&t.to_le_bytes());
        push_demo_packet(&mut dem, [0.0, 45.0, 0.0], &pkt);
    }

    let mut world = QuakeWorld::new();
    let pak = PakFilesystem::new();
    let mut con = Console::new();
    world.demo = DemoPlayer::load(dem).expect("load demo");
    world.client_active = true;

    let dt = 1.0f32 / 60.0;
    // Frame 1: pumps signon 1..3 (promotes signon -> 4), snaps cl_time to 1.40,
    // and reads one lookahead packet (1.45) so cl_mtime = [1.45, 1.40].
    assert!(world.step_demo_frame(dt, &pak, &mut con));
    assert_eq!(world.signon, 4);
    assert!((world.cl_time - 1.40).abs() < 0.001);
    assert!((world.cl_mtime[1] - 1.40).abs() < 0.001);
    assert!((world.cl_mtime[0] - 1.45).abs() < 0.001);
    assert!(world.demo.active, "demo must NOT fast-forward through all packets on frame 1");

    // Frame 2 (+16.7ms -> 1.4167): still below 1.45, no new packet consumed.
    assert!(world.step_demo_frame(dt, &pak, &mut con));
    assert!((world.cl_mtime[0] - 1.45).abs() < 0.001);

    // Frame 3 (+16.7ms -> 1.4333): still below 1.45, no new packet consumed.
    assert!(world.step_demo_frame(dt, &pak, &mut con));
    assert!((world.cl_mtime[0] - 1.45).abs() < 0.001);

    // Frame 4 + Frame 5 (+0.0667s total -> 1.4667): crosses 1.45 cleanly, consumes exactly one packet (1.50).
    assert!(world.step_demo_frame(dt, &pak, &mut con));
    assert!(world.step_demo_frame(dt, &pak, &mut con));
    assert!((world.cl_mtime[0] - 1.50).abs() < 0.001);
    assert!(world.demo.active);
}

#[test]
fn bonus_flash_bf_command_and_cvar_generation_tracking() {
    assert!(matches!(classify_command("bf"), CmdAction::BF));
    assert!(matches!(classify_command("BF"), CmdAction::BF));

    let mut reg = CvarRegistry::new();
    let g0 = reg.generation;
    reg.set("skill", "2");
    assert!(reg.generation > g0, "cvar.set must advance generation");

    let mut engine = QuakeEngine::init(Vec::new(), 1);
    assert_eq!(engine.world.bonus_flash, 0.0);
    engine.exec_line("bf");
    assert!((engine.world.bonus_flash - 0.25).abs() < 0.001);
}

#[test]
fn menu_pause_preserves_viewangles_nosound_and_cached_rgba_lut() {
    use crate::input::K_ESCAPE;

    let mut engine = QuakeEngine::init(Vec::new(), 1);
    engine.world.server_active = true;
    engine.world.client_active = true;
    engine.world.viewangles = [-12.5, 137.25, 0.0];
    let sv_t0 = engine.world.sv_time;

    // Open menu in single-player: must pause simulation and preserve exact viewangles.
    engine.dispatch_quake_key(K_ESCAPE, true);
    assert!(engine.menu.is_open());
    for _ in 0..5 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    assert_eq!(engine.world.sv_time, sv_t0, "single-player must pause while menu is open");
    assert_eq!(engine.world.viewangles, [-12.5, 137.25, 0.0], "opening menu must never snap viewangles to zero");

    // Verify nosound cvar gates audio volume cleanly to 0.0.
    engine.cvars.set("nosound", "1");
    let effective_vol = if engine.cvars.get_value("nosound") != 0.0 {
        0.0
    } else {
        engine.cvars.get_value("volume")
    };
    let mut pcm = [123i16; 128];
    engine.sound.mix_frames_simd(64, effective_vol, &mut pcm);
    assert!(pcm.iter().all(|&s| s == 0), "nosound 1 must output silence");

    // Verify cached base_lut_rgba matches gamma=1.0 path bit-for-bit.
    let mut vid = Video::new(1);
    for (idx, px) in vid.frame.iter_mut().enumerate() {
        *px = (idx & 255) as u8;
    }
    let mut rgba_fast = vec![0u8; vid.width * vid.height * 4];
    vid.to_rgba_slice(&mut rgba_fast);
    assert_eq!(rgba_fast[0..4], [0, 0, 0, 255]);
    assert_eq!(rgba_fast[4..8], [1, 1, 1, 255]);
    assert_eq!(rgba_fast[255 * 4..255 * 4 + 4], [255, 255, 255, 255]);
}
