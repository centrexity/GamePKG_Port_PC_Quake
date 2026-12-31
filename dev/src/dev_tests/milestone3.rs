// Milestone 3 tests: QuakeC progs.dat v6 VM + builtins, BSP hull collision/physics,
// Protocol v15 codec, and deterministic .dem demo playback.

use crate::bsp::{BspModel, BSP_VERSION, CONTENTS_EMPTY, CONTENTS_SOLID, HEADER_LUMPS};
use crate::console::Console;
use crate::cvar::CvarRegistry;
use crate::dev_tests::milestone1::build_synthetic_pak;
use crate::dev_tests::milestone2::{build_synthetic_bsp_room, build_synthetic_mdl};
use crate::pak::PakFilesystem;
use crate::physics::{
    hull_point_contents, sv_client_think, sv_move, sv_physics, trace_world_hull, PhysParams,
    UserCmd, FL_JUMPRELEASED, FL_ONGROUND, MOVETYPE_TOSS, MOVETYPE_WALK, MOVE_NORMAL, SOLID_BBOX,
    SOLID_SLIDEBOX,
};
use crate::progs::{
    BuiltinEffects, ProgsVm, EV_CLASSNAME, EV_FLAGS, EV_FLOAT, EV_FRAME, EV_HEALTH, EV_MAXS,
    EV_MINS, EV_MOVETYPE, EV_NEXTTHINK, EV_ORIGIN, EV_SOLID, EV_STRING, EV_THINK, EV_VELOCITY,
    GL_SELF, GL_TIME, GL_V_FORWARD, OFS_PARM0, OFS_RETURN, OP_ADDRESS, OP_ADD_F, OP_CALL0,
    OP_CALL1, OP_DONE, OP_LOAD_F, OP_MUL_F, OP_RETURN, OP_STATE, OP_STOREP_F, OP_STORE_F,
    PROGHEADER_CRC, PROG_VERSION,
};
use crate::protocol::{
    write_entity_baseline, write_entity_update, EntityBaseline, MsgReader, MsgWriter,
    PROTOCOL_VERSION, STAT_AMMO, STAT_HEALTH, SU_ARMOR, SU_ONGROUND, SU_WEAPON, SVC_CENTERPRINT,
    SVC_CLIENTDATA, SVC_LIGHTSTYLE, SVC_SERVERINFO, SVC_SIGNONNUM, SVC_TEMP_ENTITY, SVC_TIME,
    TE_EXPLOSION,
};
use crate::qmath::fnv1a_32;
use crate::video::Video;
use crate::wad::GfxCache;
use crate::world::QuakeWorld;

// Build an enclosed 256x256x256 BSP v29 collision box (x,y,z in [-128..128]) for hull tests.
pub fn build_synthetic_bsp_box() -> Vec<u8> {
    let mut lumps: [Vec<u8>; HEADER_LUMPS] = Default::default();
    lumps[0] = b"{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"info_player_start\"\n\"origin\" \"0 0 -64\"\n}\n\0".to_vec();

    // 6 inward-facing planes for hull 0 ([-128..128]^3) plus 6 qbsp-expanded planes for hull 1
    // (player hull [-16,-16,-24]..[16,16,32] -> X/Y in [-112..112], Z in [-104..96]).
    let planes: [([f32; 3], f32, i32); 12] = [
        ([-1.0, 0.0, 0.0], -128.0, 3), // 0: x <= 128
        ([1.0, 0.0, 0.0], -128.0, 0),  // 1: x >= -128
        ([0.0, -1.0, 0.0], -128.0, 4), // 2: y <= 128
        ([0.0, 1.0, 0.0], -128.0, 1),  // 3: y >= -128
        ([0.0, 0.0, -1.0], -128.0, 5), // 4: z <= 128
        ([0.0, 0.0, 1.0], -128.0, 2),  // 5: z >= -128 (floor normal = +Z)
        ([-1.0, 0.0, 0.0], -112.0, 3), // 6: hull1 x <= 112
        ([1.0, 0.0, 0.0], -112.0, 0),  // 7: hull1 x >= -112
        ([0.0, -1.0, 0.0], -112.0, 4), // 8: hull1 y <= 112
        ([0.0, 1.0, 0.0], -112.0, 1),  // 9: hull1 y >= -112
        ([0.0, 0.0, -1.0], -96.0, 5),  // 10: hull1 z <= 96
        ([0.0, 0.0, 1.0], -104.0, 2),  // 11: hull1 z >= -104
    ];
    for (n, d, pt) in planes {
        lumps[1].extend_from_slice(&n[0].to_le_bytes());
        lumps[1].extend_from_slice(&n[1].to_le_bytes());
        lumps[1].extend_from_slice(&n[2].to_le_bytes());
        lumps[1].extend_from_slice(&d.to_le_bytes());
        lumps[1].extend_from_slice(&pt.to_le_bytes());
    }

    // Minimal texture lump (1 texture).
    let mut tex_lump = Vec::new();
    tex_lump.extend_from_slice(&1i32.to_le_bytes());
    tex_lump.extend_from_slice(&8i32.to_le_bytes());
    let mut name_buf = [0u8; 16];
    name_buf[..4].copy_from_slice(b"wall");
    tex_lump.extend_from_slice(&name_buf);
    tex_lump.extend_from_slice(&16u32.to_le_bytes());
    tex_lump.extend_from_slice(&16u32.to_le_bytes());
    tex_lump.extend_from_slice(&40u32.to_le_bytes());
    tex_lump.extend_from_slice(&0u32.to_le_bytes());
    tex_lump.extend_from_slice(&0u32.to_le_bytes());
    tex_lump.extend_from_slice(&0u32.to_le_bytes());
    tex_lump.resize(tex_lump.len() + 256, 96);
    lumps[2] = tex_lump;

    // Chain of 6 BSP nodes (also builds hull0_clipnodes automatically):
    // node k: front -> k+1 (or leaf 1 = EMPTY for k=5), back -> leaf 0 = SOLID (-1).
    for k in 0..6usize {
        lumps[5].extend_from_slice(&(k as u32).to_le_bytes());
        let front: i16 = if k == 5 { -2 } else { (k + 1) as i16 }; // -2 => leaf 1 (EMPTY)
        let back: i16 = -1; // -1 => leaf 0 (SOLID)
        lumps[5].extend_from_slice(&front.to_le_bytes());
        lumps[5].extend_from_slice(&back.to_le_bytes());
        for b in [-128i16, -128, -128, 128, 128, 128] {
            lumps[5].extend_from_slice(&b.to_le_bytes());
        }
        lumps[5].extend_from_slice(&0u16.to_le_bytes());
        lumps[5].extend_from_slice(&0u16.to_le_bytes());
    }

    // Clipnodes for hull 1 using planes 6..12.
    for k in 0..6usize {
        lumps[9].extend_from_slice(&((6 + k) as i32).to_le_bytes());
        let front: i16 = if k == 5 { CONTENTS_EMPTY as i16 } else { (k + 1) as i16 };
        let back: i16 = CONTENTS_SOLID as i16;
        lumps[9].extend_from_slice(&front.to_le_bytes());
        lumps[9].extend_from_slice(&back.to_le_bytes());
    }

    // 2 leafs: leaf 0 = SOLID, leaf 1 = EMPTY.
    for contents in [CONTENTS_SOLID, CONTENTS_EMPTY] {
        lumps[10].extend_from_slice(&contents.to_le_bytes());
        lumps[10].extend_from_slice(&(-1i32).to_le_bytes());
        for b in [-128i16, -128, -128, 128, 128, 128] {
            lumps[10].extend_from_slice(&b.to_le_bytes());
        }
        lumps[10].extend_from_slice(&0u16.to_le_bytes());
        lumps[10].extend_from_slice(&0u16.to_le_bytes());
        lumps[10].extend_from_slice(&[0u8; 4]);
    }

    // 1 submodel (worldspawn) with headnode = [0, 0, 0, 0].
    for v in [-128.0f32, -128.0, -128.0, 128.0, 128.0, 128.0, 0.0, 0.0, 0.0] {
        lumps[14].extend_from_slice(&v.to_le_bytes());
    }
    for h in [0i32, 0, 0, 0] {
        lumps[14].extend_from_slice(&h.to_le_bytes());
    }
    lumps[14].extend_from_slice(&1i32.to_le_bytes()); // visleafs
    lumps[14].extend_from_slice(&0i32.to_le_bytes()); // firstface
    lumps[14].extend_from_slice(&0i32.to_le_bytes()); // numfaces

    // Assemble BSP v29 header + lumps.
    let mut out = Vec::new();
    out.extend_from_slice(&BSP_VERSION.to_le_bytes());
    let mut ofs = 4 + HEADER_LUMPS * 8;
    for l in &lumps {
        out.extend_from_slice(&(ofs as i32).to_le_bytes());
        out.extend_from_slice(&(l.len() as i32).to_le_bytes());
        ofs += l.len();
    }
    for l in &lumps {
        out.extend_from_slice(l);
    }
    out
}

fn push_stmt(buf: &mut Vec<u8>, op: u16, a: i16, b: i16, c: i16) {
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&a.to_le_bytes());
    buf.extend_from_slice(&b.to_le_bytes());
    buf.extend_from_slice(&c.to_le_bytes());
}

fn push_def(buf: &mut Vec<u8>, dtype: u16, ofs: u16, s_name: i32) {
    buf.extend_from_slice(&dtype.to_le_bytes());
    buf.extend_from_slice(&ofs.to_le_bytes());
    buf.extend_from_slice(&s_name.to_le_bytes());
}

fn push_func(
    buf: &mut Vec<u8>,
    first_stmt: i32,
    parm_start: i32,
    locals: i32,
    s_name: i32,
    numparms: i32,
    parm_size: [u8; 8],
) {
    buf.extend_from_slice(&first_stmt.to_le_bytes());
    buf.extend_from_slice(&parm_start.to_le_bytes());
    buf.extend_from_slice(&locals.to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes()); // profile
    buf.extend_from_slice(&s_name.to_le_bytes());
    buf.extend_from_slice(&0i32.to_le_bytes()); // s_file
    buf.extend_from_slice(&numparms.to_le_bytes());
    buf.extend_from_slice(&parm_size);
}

// Build a valid QuakeC v6 progs.dat binary with bytecode functions and builtins.
pub fn build_synthetic_progs() -> Vec<u8> {
    let mut strings: Vec<u8> = vec![0];
    let mut add_str = |s: &str| -> i32 {
        let ofs = strings.len() as i32;
        strings.extend_from_slice(s.as_bytes());
        strings.push(0);
        ofs
    };

    let s_compute = add_str("compute_health");
    let s_helper = add_str("double_val");
    let s_bprint = add_str("bprint");
    let s_makevec = add_str("makevectors");
    let s_hello = add_str("Hello from QuakeC VM\n");
    let s_health_fld = add_str("health");
    let s_classname_fld = add_str("classname");
    let s_worldspawn = add_str("worldspawn");

    // Globals layout: 0..127 reserved/std; 128..160 scratch/constants.
    let mut globals: Vec<u32> = vec![0u32; 160];
    globals[128] = 10.0f32.to_bits(); // const 10.0
    globals[129] = 2.0f32.to_bits(); // const 2.0
    globals[130] = 5.0f32.to_bits(); // const 5.0
    globals[131] = EV_HEALTH as u32; // field offset of health
    globals[132] = 2u32; // func idx 2 = double_val
    globals[133] = 3u32; // func idx 3 = bprint builtin (#23)
    globals[134] = s_hello as u32; // string offset
    globals[135] = 4u32; // func idx 4 = makevectors builtin (#1)
    // Angle vector [0, 90, 0] at globals[136..139].
    globals[136] = 0.0f32.to_bits();
    globals[137] = 90.0f32.to_bits();
    globals[138] = 0.0f32.to_bits();
    globals[139] = 7.0f32.to_bits(); // OP_STATE frame = 7
    globals[140] = 2u32; // OP_STATE think = func 2

    // Statements:
    // 0: OP_DONE (sentinel)
    // func 1 ("compute_health"), first_statement = 1:
    //   1: OP_ADD_F g[128] + g[130] -> OFS_PARM0 (15.0)
    //   2: OP_CALL1 g[132] (double_val) -> OFS_RETURN = 30.0
    //   3: OP_ADDRESS GL_SELF, g[131] (EV_HEALTH) -> g[142]
    //   4: OP_STOREP_F OFS_RETURN, g[142]  (self.health = 30.0)
    //   5: OP_LOAD_F GL_SELF, g[131] -> g[143] (read back self.health)
    //   6: OP_STORE_F g[134] -> OFS_PARM0 (hello string)
    //   7: OP_CALL1 g[133] (bprint)
    //   8: OP_STORE_V g[136] -> OFS_PARM0 ([0,90,0])
    //   9: OP_CALL1 g[135] (makevectors)
    //  10: OP_STATE g[139], g[140] (frame=7, think=2, nextthink=time+0.1)
    //  11: OP_RETURN g[143]
    // func 2 ("double_val"), first_statement = 12, parm_start=150, locals=1, numparms=1, parm_size=[1]:
    //  12: OP_MUL_F g[150] * g[129] -> g[151]
    //  13: OP_RETURN g[151]
    // func 5 ("worldspawn"), first_statement = 14:
    //  14: OP_DONE
    let mut stmts: Vec<u8> = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0);
    push_stmt(&mut stmts, OP_ADD_F, 128, 130, OFS_PARM0 as i16);
    push_stmt(&mut stmts, OP_CALL1, 132, 0, 0);
    push_stmt(&mut stmts, OP_ADDRESS, GL_SELF as i16, 131, 142);
    push_stmt(&mut stmts, OP_STOREP_F, OFS_RETURN as i16, 142, 0);
    push_stmt(&mut stmts, OP_LOAD_F, GL_SELF as i16, 131, 143);
    push_stmt(&mut stmts, OP_STORE_F, 134, OFS_PARM0 as i16, 0);
    push_stmt(&mut stmts, OP_CALL1, 133, 0, 0);
    push_stmt(&mut stmts, 32, 136, OFS_PARM0 as i16, 0); // OP_STORE_V
    push_stmt(&mut stmts, OP_CALL1, 135, 0, 0);
    push_stmt(&mut stmts, OP_STATE, 139, 140, 0);
    push_stmt(&mut stmts, OP_RETURN, 143, 0, 0);
    push_stmt(&mut stmts, OP_MUL_F, 150, 129, 151);
    push_stmt(&mut stmts, OP_RETURN, 151, 0, 0);
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0);
    let _ = OP_CALL0;

    let mut fielddefs: Vec<u8> = Vec::new();
    push_def(&mut fielddefs, EV_FLOAT, EV_HEALTH as u16, s_health_fld);
    push_def(&mut fielddefs, EV_STRING, EV_CLASSNAME as u16, s_classname_fld);

    let mut funcs: Vec<u8> = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]); // 0: empty
    push_func(&mut funcs, 1, 145, 2, s_compute, 0, [0; 8]); // 1: compute_health
    push_func(&mut funcs, 12, 150, 2, s_helper, 1, [1, 0, 0, 0, 0, 0, 0, 0]); // 2: double_val
    push_func(&mut funcs, -23, 0, 0, s_bprint, 1, [1, 0, 0, 0, 0, 0, 0, 0]); // 3: bprint
    push_func(&mut funcs, -1, 0, 0, s_makevec, 1, [3, 0, 0, 0, 0, 0, 0, 0]); // 4: makevectors
    push_func(&mut funcs, 14, 155, 0, s_worldspawn, 0, [0; 8]); // 5: worldspawn

    let mut globals_bytes: Vec<u8> = Vec::new();
    for g in &globals {
        globals_bytes.extend_from_slice(&g.to_le_bytes());
    }

    let ofs_statements = 60usize;
    let ofs_globaldefs = ofs_statements + stmts.len();
    let ofs_fielddefs = ofs_globaldefs;
    let ofs_functions = ofs_fielddefs + fielddefs.len();
    let ofs_strings = ofs_functions + funcs.len();
    let ofs_globals = ofs_strings + strings.len();

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(&PROG_VERSION.to_le_bytes());
    out.extend_from_slice(&PROGHEADER_CRC.to_le_bytes());
    out.extend_from_slice(&(ofs_statements as i32).to_le_bytes());
    out.extend_from_slice(&((stmts.len() / 8) as i32).to_le_bytes());
    out.extend_from_slice(&(ofs_globaldefs as i32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&(ofs_fielddefs as i32).to_le_bytes());
    out.extend_from_slice(&((fielddefs.len() / 8) as i32).to_le_bytes());
    out.extend_from_slice(&(ofs_functions as i32).to_le_bytes());
    out.extend_from_slice(&((funcs.len() / 36) as i32).to_le_bytes());
    out.extend_from_slice(&(ofs_strings as i32).to_le_bytes());
    out.extend_from_slice(&(strings.len() as i32).to_le_bytes());
    out.extend_from_slice(&(ofs_globals as i32).to_le_bytes());
    out.extend_from_slice(&(globals.len() as i32).to_le_bytes());
    out.extend_from_slice(&105i32.to_le_bytes());
    out.extend_from_slice(&stmts);
    out.extend_from_slice(&fielddefs);
    out.extend_from_slice(&funcs);
    out.extend_from_slice(&strings);
    out.extend_from_slice(&globals_bytes);
    out
}

#[test]
fn progs_v6_vm_executes_bytecode_calls_and_builtins() {
    let raw = build_synthetic_progs();
    let mut vm = ProgsVm::parse(&raw).expect("progs.dat v6 parse");
    assert_eq!(vm.version, PROG_VERSION);
    assert_eq!(vm.crc, PROGHEADER_CRC);

    let ent = vm.spawn_edict(1.0);
    assert!(ent >= 2);
    vm.set_global_i32(GL_SELF, ent as i32);
    vm.set_global_f32(GL_TIME, 4.0);

    let mut fx = BuiltinEffects::new();
    let fn_idx = vm.find_function("compute_health").expect("compute_health");
    assert!(vm.execute_program(fn_idx, &mut fx));

    // (10 + 5) * 2 = 30 written to self.health via OP_ADDRESS/OP_STOREP_F and returned.
    assert!((vm.get_global_f32(OFS_RETURN) - 30.0).abs() < 0.001);
    assert!((vm.edicts[ent].get_f32(EV_HEALTH) - 30.0).abs() < 0.001);
    // bprint captured text.
    assert_eq!(fx.prints.len(), 1);
    assert_eq!(fx.prints[0], "Hello from QuakeC VM\n");
    // makevectors([0, 90, 0]) -> v_forward ≈ [0, 1, 0].
    let fwd = vm.get_global_vec3(GL_V_FORWARD);
    assert!(fwd[0].abs() < 0.01 && (fwd[1] - 1.0).abs() < 0.01);
    // OP_STATE updated frame=7, think=2, nextthink=4.1.
    assert!((vm.edicts[ent].get_f32(EV_FRAME) - 7.0).abs() < 0.001);
    assert_eq!(vm.edicts[ent].get_i32(EV_THINK), 2);
    assert!((vm.edicts[ent].get_f32(EV_NEXTTHINK) - 4.1).abs() < 0.001);
}

#[test]
fn bsp_hull_collision_and_sv_physics_gravity_and_wall_clip() {
    let bsp_bytes = build_synthetic_bsp_box();
    let bsp = match BspModel::parse("maps/box.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse box bsp"),
    };

    // Center [0,0,0] is inside the 256x256x256 box (CONTENTS_EMPTY); outside [200,0,0] is SOLID.
    assert_eq!(hull_point_contents(&bsp, 0, 0, [0.0, 0.0, 0.0]), CONTENTS_EMPTY);
    assert_eq!(hull_point_contents(&bsp, 0, 0, [200.0, 0.0, 0.0]), CONTENTS_SOLID);

    // Trace from [0,0,0] to [+200,0,0] should stop right near +128 wall with normal [-1,0,0].
    let tr = trace_world_hull(&bsp, [0.0, 0.0, 0.0], [0.0; 3], [0.0; 3], [200.0, 0.0, 0.0]);
    assert!(tr.fraction < 1.0 && tr.fraction > 0.5);
    assert!((tr.endpos[0] - 128.0).abs() < 2.0);
    assert!(tr.plane_normal[0] < -0.9);

    // Set up a VM with a falling MOVETYPE_TOSS entity and a walking player.
    let mut vm = ProgsVm::empty();
    let box_ent = vm.spawn_edict(0.0);
    vm.edicts[box_ent].set_vec3(EV_ORIGIN, [0.0, 0.0, 0.0]);
    vm.edicts[box_ent].set_vec3(EV_MINS, [-8.0, -8.0, -8.0]);
    vm.edicts[box_ent].set_vec3(EV_MAXS, [8.0, 8.0, 8.0]);
    vm.edicts[box_ent].set_f32(EV_MOVETYPE, MOVETYPE_TOSS as f32);
    vm.edicts[box_ent].set_f32(EV_SOLID, SOLID_BBOX as f32);

    // Also test sv_move hitting the solid bbox entity before the back wall.
    let ent_tr = sv_move(&bsp, &vm, [-60.0, 0.0, 0.0], [0.0; 3], [0.0; 3], [60.0, 0.0, 0.0], MOVE_NORMAL, 1);
    assert_eq!(ent_tr.ent_idx, box_ent as i32);
    assert!(ent_tr.endpos[0] < -7.0 && ent_tr.endpos[0] > -10.0);

    // Run 1.5 seconds of gravity physics: the tossed entity should fall and land on floor (z = -128).
    let mut fx = BuiltinEffects::new();
    let params = PhysParams::standard();
    for _ in 0..90 {
        sv_physics(&bsp, &mut vm, &params, 1.0 / 60.0, &mut fx);
    }
    let landed_z = vm.edicts[box_ent].get_vec3(EV_ORIGIN)[2];
    let fl = vm.edicts[box_ent].get_f32(EV_FLAGS) as i32;
    assert!(landed_z <= -100.0 && landed_z >= -130.0);
    assert_ne!(fl & FL_ONGROUND, 0);

    // Test player movement & jumping with sv_client_think + sv_physics.
    vm.edicts[1].free = false;
    vm.edicts[1].set_vec3(EV_ORIGIN, [-40.0, 0.0, -100.0]);
    vm.edicts[1].set_vec3(EV_MINS, [-16.0, -16.0, -24.0]);
    vm.edicts[1].set_vec3(EV_MAXS, [16.0, 16.0, 32.0]);
    vm.edicts[1].set_f32(EV_MOVETYPE, MOVETYPE_WALK as f32);
    vm.edicts[1].set_f32(EV_SOLID, SOLID_SLIDEBOX as f32);
    vm.edicts[1].set_f32(EV_FLAGS, (FL_ONGROUND | FL_JUMPRELEASED) as f32);

    let mut cmd = UserCmd::zero();
    cmd.forwardmove = 200.0;
    cmd.buttons = 2; // jump
    sv_client_think(&bsp, &mut vm, 1, &cmd, &params, 1.0 / 60.0);
    let pvel = vm.edicts[1].get_vec3(EV_VELOCITY);
    assert!(pvel[0] > 10.0, "player should accelerate forward");
    assert!(pvel[2] > 200.0, "player should launch upward on jump");
}

#[test]
fn protocol_v15_codec_and_synthetic_demo_playback_are_deterministic() {
    // Verify MsgWriter / MsgReader round-trip for coords, angles, strings.
    let mut w = MsgWriter::new();
    w.write_byte(42);
    w.write_short(-1234);
    w.write_long(0x1234_5678);
    w.write_coord(64.5);
    w.write_angle(90.0);
    w.write_string("e1m1");

    let mut r = MsgReader::new(&w.bytes);
    assert_eq!(r.read_byte(), 42);
    assert_eq!(r.read_short(), -1234);
    assert_eq!(r.read_long(), 0x1234_5678);
    assert!((r.read_coord() - 64.5).abs() < 0.01);
    assert!((r.read_angle() - 90.0).abs() < 2.0);
    assert_eq!(r.read_string(), "e1m1");
    assert!(!r.badread);

    // Build a synthetic PAK containing maps/box.bsp, progs/ogre.mdl, and demo1.dem.
    let bsp_bytes = build_synthetic_bsp_room("wall", 180);
    let mdl_bytes = build_synthetic_mdl();

    // Packet 1: serverinfo + lightstyle + baseline + setview + signonnum=4.
    let mut pkt1 = MsgWriter::new();
    pkt1.write_byte(SVC_SERVERINFO);
    pkt1.write_long(PROTOCOL_VERSION);
    pkt1.write_byte(1); // maxclients
    pkt1.write_byte(0); // coop/single
    pkt1.write_string("Slipgate Complex");
    pkt1.write_string("maps/box.bsp");
    pkt1.write_string("progs/ogre.mdl");
    pkt1.write_string(""); // end models
    pkt1.write_string("weapons/shotgn2.wav");
    pkt1.write_string(""); // end sounds

    pkt1.write_byte(SVC_LIGHTSTYLE);
    pkt1.write_byte(0);
    pkt1.write_string("m");

    let mut b1 = EntityBaseline::zero();
    b1.modelindex = 2; // progs/ogre.mdl
    b1.origin = [48.0, 0.0, 0.0];
    write_entity_baseline(&mut pkt1, 2, &b1);
    pkt1.write_byte(SVC_SIGNONNUM);
    pkt1.write_byte(4);

    // Packet 2: time=0.25, clientdata (health=87, armor=50, ammo=19), delta entity move, explosion, centerprint.
    let mut pkt2 = MsgWriter::new();
    pkt2.write_byte(SVC_TIME);
    pkt2.write_float(0.25);
    pkt2.write_byte(SVC_CLIENTDATA);
    pkt2.write_short((SU_ONGROUND | SU_ARMOR | SU_WEAPON) as i16);
    pkt2.write_long(1); // items = IT_SHOTGUN
    pkt2.write_byte(50); // armor
    pkt2.write_byte(0); // weapon model
    pkt2.write_short(87); // health
    pkt2.write_byte(19); // ammo
    pkt2.write_byte(19); // shells
    pkt2.write_byte(0);
    pkt2.write_byte(0);
    pkt2.write_byte(0);
    pkt2.write_byte(1); // activeweapon
    let mut u2 = b1.clone_baseline();
    u2.origin = [52.0, 8.0, 0.0];
    write_entity_update(&mut pkt2, 2, &b1, &u2);
    pkt2.write_byte(SVC_TEMP_ENTITY);
    pkt2.write_byte(TE_EXPLOSION);
    pkt2.write_coord(32.0);
    pkt2.write_coord(0.0);
    pkt2.write_coord(0.0);
    pkt2.write_byte(SVC_CENTERPRINT);
    pkt2.write_string("DEMO PLAYBACK OK");

    // Assemble authentic .dem file: CD track header + framed packets.
    let mut dem: Vec<u8> = Vec::new();
    dem.extend_from_slice(b"-1\n");
    for (ang, payload) in [
        ([0.0f32, 0.0, 0.0], &pkt1.bytes),
        ([0.0f32, 12.0, 0.0], &pkt2.bytes),
    ] {
        dem.extend_from_slice(&(payload.len() as i32).to_le_bytes());
        dem.extend_from_slice(&ang[0].to_le_bytes());
        dem.extend_from_slice(&ang[1].to_le_bytes());
        dem.extend_from_slice(&ang[2].to_le_bytes());
        dem.extend_from_slice(payload);
    }

    let pak_bytes = build_synthetic_pak(&[
        ("maps/box.bsp", &bsp_bytes),
        ("progs/ogre.mdl", &mdl_bytes),
        ("demo1.dem", &dem),
    ]);
    let mut pak = PakFilesystem::new();
    assert!(pak.mount_pak(pak_bytes).is_ok());

    let run_demo = || -> (u32, i32, i32, u32, u32) {
        let mut world = QuakeWorld::new();
        let mut con = Console::new();
        let mut vid = Video::new(1);
        let mut gfx = GfxCache::new();
        assert!(world.start_demo("demo1", &pak, &mut con));
        for _ in 0..20 {
            let _ = world.step_demo_frame(1.0 / 60.0, &pak, &mut con);
        }
        world.render_scene(&mut vid, &mut gfx, 90.0, false);
        (
            fnv1a_32(&vid.frame),
            world.stats[STAT_HEALTH],
            world.stats[STAT_AMMO],
            world.last_render_stats.bsp_faces_drawn,
            world.last_render_stats.mdl_tris_drawn,
        )
    };

    let (h1, hp, ammo, faces, tris) = run_demo();
    let (h2, _, _, _, _) = run_demo();
    assert_eq!(h1, h2, "demo rendering must be bit-for-bit deterministic");
    assert_eq!(hp, 87);
    assert_eq!(ammo, 19);
    assert!(faces > 0, "demo world BSP must render");
    assert!(tris > 0, "demo entity MDL must render");

    let _ = CvarRegistry::new();
}
