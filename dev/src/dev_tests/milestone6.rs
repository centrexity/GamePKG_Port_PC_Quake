// Milestone 6 tests: Quake UDP networking over GamePKG network ops (loopback
// handshake, reliable/unreliable datagrams, and offline Denied fallback) plus
// full end-to-end QuakeEngine integration (boot -> map -> input -> render ->
// audio -> save/load -> demo playback).

use crate::dev_tests::milestone1::{
    build_synthetic_colormap, build_synthetic_pak, build_synthetic_palette, build_synthetic_qpic,
    build_synthetic_wad2,
};
use crate::dev_tests::milestone2::{build_synthetic_bsp_room, build_synthetic_mdl};
use crate::dev_tests::milestone3::{build_synthetic_bsp_box, build_synthetic_progs};
use crate::dev_tests::milestone5::build_synthetic_wav_pcm16;
use crate::gamepkg::{audio_capture_take, mock_net_reset, mock_save_reset, InputEvent};
use crate::input::{IN_EVT_KEY_DOWN, IN_EVT_KEY_UP, IN_EVT_RELATIVE, K_ESCAPE};
use crate::progs::{EV_HEALTH, EV_ORIGIN};
use crate::protocol::{
    write_entity_baseline, EntityBaseline, MsgWriter, PROTOCOL_VERSION, STAT_HEALTH,
    SVC_CLIENTDATA, SVC_SERVERINFO, SVC_SIGNONNUM, SVC_TIME,
};
use crate::qmath::fnv1a_32;
use crate::qnet::{
    QNetPacketKind, QNetPeer, QNetSession, QNetSocket, QNetState, CCREP_SERVER_INFO,
    CCREQ_SERVER_INFO,
};
use crate::quake::QuakeEngine;

#[test]
fn qnet_offline_denied_fallback_and_udp_loopback_handshake_datagrams() {
    // 1. When GamePKG networking is disabled (Err(-4)), QNetSession stays cleanly offline.
    mock_net_reset(false);
    let mut offline_sess = QNetSession::new();
    assert!(!offline_sess.start_listen("127.0.0.1:26000"));
    assert!(offline_sess.denied_by_host);
    assert!(matches!(offline_sess.state, QNetState::OFFLINE));
    assert!(!offline_sess.connect("127.0.0.1:26000"));
    assert!(offline_sess.denied_by_host);

    // 2. When GamePKG networking is enabled, test full UDP control + reliable/unreliable exchange.
    mock_net_reset(true);
    let mut server = QNetSession::new();
    assert!(server.start_listen("127.0.0.1:26000"));
    assert!(matches!(server.state, QNetState::LISTENING));

    let mut client = QNetSession::new();
    assert!(client.connect("127.0.0.1:26000"));
    assert!(matches!(client.state, QNetState::CONNECTING));

    // Server polls CCREQ_CONNECT -> replies CCREP_ACCEPT; client polls CCREP_ACCEPT -> CONNECTED.
    server.poll("TestServer", "e1m1");
    assert!(matches!(server.state, QNetState::CONNECTED));
    client.poll("Client", "");
    assert!(matches!(client.state, QNetState::CONNECTED));

    // Reliable datagram server -> client + automatic ACK client -> server.
    assert!(server.send_reliable_msg(b"SVC_HELLO_QUAKE"));
    client.poll("Client", "");
    assert_eq!(client.incoming_messages.len(), 1);
    assert_eq!(client.incoming_messages[0], b"SVC_HELLO_QUAKE");
    server.poll("TestServer", "e1m1");
    assert_eq!(server.last_acked_seq, 1);

    // Unreliable datagram client -> server.
    assert!(client.send_unreliable_msg(b"CLC_MOVE_SNAPSHOT"));
    server.poll("TestServer", "e1m1");
    assert_eq!(server.incoming_messages.len(), 1);
    assert_eq!(server.incoming_messages[0], b"CLC_MOVE_SNAPSHOT");

    // Control CCREQ_SERVER_INFO -> CCREP_SERVER_INFO round-trip.
    let probe = QNetSocket::bind("0.0.0.0:0").expect("probe socket");
    let srv_peer = QNetPeer::parse_ipv4_port("127.0.0.1:26000").expect("parse ipv4");
    assert!(probe.send_control_server_info_req(&srv_peer).is_ok());
    server.poll("TestServer", "e1m1");
    let pkt = probe.poll_packet().expect("poll").expect("server info packet");
    assert!(matches!(pkt.kind, QNetPacketKind::CONTROL));
    assert_eq!(pkt.payload[0], CCREP_SERVER_INFO);
    let _ = CCREQ_SERVER_INFO;

    client.disconnect();
    server.disconnect();
}

#[test]
fn full_quake_engine_end_to_end_boot_play_audio_save_and_demo() {
    mock_save_reset(true);
    mock_net_reset(false);
    let _ = audio_capture_take();

    // Build a complete synthetic Quake PAK0.PAK containing all engine asset types.
    let pal = build_synthetic_palette();
    let cmap = build_synthetic_colormap();
    let conchars = vec![15u8; 128 * 128];
    let sbar = build_synthetic_qpic(320, 24, 18);
    let wad = build_synthetic_wad2(&[("conchars", 0x42, &conchars), ("sbar", 0x42, &sbar)]);
    let conback = build_synthetic_qpic(320, 200, 12);
    let pop_lmp = vec![0xaa; 16]; // Registered marker
    let bsp_start = build_synthetic_bsp_box();
    let bsp_demo = build_synthetic_bsp_room("wall", 200);
    let mdl = build_synthetic_mdl();
    let progs = build_synthetic_progs();
    let wav = build_synthetic_wav_pcm16(11025, &[0, 12000, 24000, 12000, 0, -12000, -24000, -12000], None);

    // Build a short valid demo1.dem referencing maps/demo.bsp.
    let mut pkt1 = MsgWriter::new();
    pkt1.write_byte(SVC_SERVERINFO);
    pkt1.write_long(PROTOCOL_VERSION);
    pkt1.write_byte(1);
    pkt1.write_byte(0);
    pkt1.write_string("Demo Level");
    pkt1.write_string("maps/demo.bsp");
    pkt1.write_string("progs/ogre.mdl");
    pkt1.write_string("");
    pkt1.write_string("weapons/shot.wav");
    pkt1.write_string("");
    let mut b = EntityBaseline::zero();
    b.modelindex = 2;
    b.origin = [48.0, 0.0, 0.0];
    write_entity_baseline(&mut pkt1, 2, &b);
    pkt1.write_byte(SVC_SIGNONNUM);
    pkt1.write_byte(4);
    pkt1.write_byte(SVC_TIME);
    pkt1.write_float(0.1);
    pkt1.write_byte(SVC_CLIENTDATA);
    pkt1.write_short(0);
    pkt1.write_long(1);
    pkt1.write_short(95);
    pkt1.write_byte(20);
    pkt1.write_byte(20);
    pkt1.write_byte(0);
    pkt1.write_byte(0);
    pkt1.write_byte(0);
    pkt1.write_byte(1);

    let mut dem = Vec::new();
    dem.extend_from_slice(b"-1\n");
    dem.extend_from_slice(&(pkt1.bytes.len() as i32).to_le_bytes());
    for a in [0.0f32, 0.0, 0.0] {
        dem.extend_from_slice(&a.to_le_bytes());
    }
    dem.extend_from_slice(&pkt1.bytes);

    let quake_rc = b"echo QuakeRC booted\n";

    let pak0 = build_synthetic_pak(&[
        ("gfx/palette.lmp", &pal),
        ("gfx/colormap.lmp", &cmap),
        ("gfx.wad", &wad),
        ("gfx/conback.lmp", &conback),
        ("gfx/pop.lmp", &pop_lmp),
        ("maps/start.bsp", &bsp_start),
        ("maps/demo.bsp", &bsp_demo),
        ("progs/ogre.mdl", &mdl),
        ("progs.dat", &progs),
        ("sound/weapons/shot.wav", &wav),
        ("demo1.dem", &dem),
        ("quake.rc", quake_rc),
    ]);

    // 1. Boot engine at 2x scale (640x400).
    let mut engine = QuakeEngine::init(vec![pak0], 2);
    assert_eq!(engine.video.width, 640);
    assert_eq!(engine.video.height, 400);
    assert_eq!(engine.cvars.get_value("registered"), 1.0);
    engine.step_engine_frame(1.0 / 60.0);
    assert!(engine.console.lines.iter().any(|l| l.contains("QuakeRC booted")));

    // 2. Load map `start`, verify mouse capture activates when menu/console close.
    engine.cmds.add_text("map start");
    engine.step_engine_frame(1.0 / 60.0);
    assert!(engine.world.server_active);
    assert!(engine.wants_mouse_capture());

    // 3. Drive keyboard W + relative mouse look -> verify player moves & yaw turns.
    let start_pos = engine.world.vm.edicts[1].get_vec3(EV_ORIGIN);
    let start_yaw = engine.world.viewangles[1];
    engine.handle_input_event(InputEvent {
        device: 1,
        timestamp_ns: 1,
        kind: IN_EVT_KEY_DOWN,
        code: 0x1a, // HID 'W'
        x: 0.0,
        y: 0.0,
        contact: 0,
    });
    engine.handle_input_event(InputEvent {
        device: 2,
        timestamp_ns: 2,
        kind: IN_EVT_RELATIVE,
        code: 0,
        x: 40.0,
        y: -10.0,
        contact: 0,
    });
    for _ in 0..10 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    engine.handle_input_event(InputEvent {
        device: 1,
        timestamp_ns: 3,
        kind: IN_EVT_KEY_UP,
        code: 0x1a,
        x: 0.0,
        y: 0.0,
        contact: 0,
    });
    let moved_pos = engine.world.vm.edicts[1].get_vec3(EV_ORIGIN);
    assert!(
        (moved_pos[0] - start_pos[0]).abs() > 1.0 || (moved_pos[1] - start_pos[1]).abs() > 1.0,
        "player must move on W input"
    );
    assert!((engine.world.viewangles[1] - start_yaw).abs() > 0.5, "mouse delta must turn yaw");

    // 4. Verify 48 kHz SIMD audio was submitted to GamePKG audio service.
    let (pcm, submits) = audio_capture_take();
    assert!(submits >= 10 && pcm.len() > 8000);

    // 5. Save to slot 0, mutate health, reload slot 0, verify restoration.
    engine.world.vm.edicts[1].set_f32(EV_HEALTH, 64.0);
    engine.world.stats[STAT_HEALTH] = 64;
    engine.cmds.add_text("save s0");
    engine.step_engine_frame(1.0 / 60.0);
    engine.world.vm.edicts[1].set_f32(EV_HEALTH, 12.0);
    engine.cmds.add_text("load s0");
    engine.step_engine_frame(1.0 / 60.0);
    assert_eq!(engine.world.stats[STAT_HEALTH], 64);

    // 6. Verify Escape opens menu & releases mouse capture.
    engine.dispatch_quake_key(K_ESCAPE, true);
    assert!(engine.menu.is_open());
    assert!(!engine.wants_mouse_capture());
    engine.dispatch_quake_key(K_ESCAPE, true);
    assert!(!engine.menu.is_open());
    assert!(engine.wants_mouse_capture());

    // 7. Play demo1.dem and confirm 3D render succeeds and produces valid RGBA8 output.
    engine.cmds.add_text("playdemo demo1");
    for _ in 0..5 {
        engine.step_engine_frame(1.0 / 60.0);
    }
    assert_eq!(engine.world.stats[STAT_HEALTH], 95);
    assert!(engine.world.last_render_stats.bsp_faces_drawn > 0);
    let mut rgba = vec![0u8; engine.video.width * engine.video.height * 4];
    engine.video.to_rgba_slice(&mut rgba);
    assert_ne!(fnv1a_32(&rgba), 0);
}
