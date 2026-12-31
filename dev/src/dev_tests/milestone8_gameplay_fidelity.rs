// Milestone 8: Retail gameplay & visual fidelity tests:
// - Monster AI (SV_CheckBottom, SV_movestep, SV_MoveToGoal, PVS PF_checkclient, PF_aim)
// - MOVETYPE_PUSH elevator rider carrying & EV_BLOCKED crushing revert
// - QuakeC Write* -> SVC_TEMP_ENTITY dispatch (explosions + 3D lightning beams)
// - R_LightPoint BSP lightmap + DLight sampling for MDL entities
// - changelevel parm1..parm16 carry-over + full cheats (give/notarget/fly)

use crate::bsp::{BspModel, BSP_VERSION, CONTENTS_EMPTY, CONTENTS_SOLID, HEADER_LUMPS};
use crate::console::Console;
use crate::cvar::CvarRegistry;
use crate::pak::PakFilesystem;
use crate::physics::{
    link_edict_bounds, sv_check_bottom, sv_move_to_goal, sv_physics, PhysParams, UserCmd,
    FL_MONSTER, FL_NOTARGET, FL_ONGROUND, MOVETYPE_FLY, MOVETYPE_PUSH, MOVETYPE_STEP,
    MOVETYPE_WALK, SOLID_BBOX, SOLID_BSP, SOLID_SLIDEBOX,
};
use crate::progs::{
    BuiltinEffects, ProgsVm, EV_ANGLES, EV_ARMORVALUE, EV_BLOCKED, EV_ENEMY, EV_FLAGS,
    EV_GOALENTITY, EV_GROUNDENTITY, EV_HEALTH, EV_IDEAL_YAW, EV_ITEMS, EV_LTIME, EV_MAXS, EV_MINS,
    EV_MOVETYPE, EV_NEXTTHINK, EV_ORIGIN, EV_SOLID, EV_TAKEDAMAGE, EV_VELOCITY, EV_YAW_SPEED,
    GL_PARM1, GL_PLAYERPRETHINK, GL_PUTCLIENTINSERVER, GL_SELF, GL_SETCHANGEPARMS, GL_V_FORWARD,
    OFS_PARM0, OFS_PARM1, OFS_RETURN, OP_CALL0, OP_CALL1, OP_CALL2, OP_DONE, OP_LOAD_F, OP_STORE_F,
    OP_STOREP_F, OP_ADDRESS, PROGHEADER_CRC, PROG_VERSION,
};
use crate::protocol::{IT_LIGHTNING, SVC_TEMP_ENTITY, TE_EXPLOSION, TE_LIGHTNING1};
use crate::quake::QuakeEngine;
use crate::render::{sample_light_point, DLight, LightStyleTable};
use crate::video::Video;
use crate::wad::GfxCache;
use crate::world::QuakeWorld;

fn push_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_i32(buf: &mut Vec<u8>, v: i32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_i16(buf: &mut Vec<u8>, v: i16) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_stmt(stmts: &mut Vec<u8>, op: u16, a: i16, b: i16, c: i16) {
    push_u16(stmts, op);
    push_i16(stmts, a);
    push_i16(stmts, b);
    push_i16(stmts, c);
}

fn push_func(
    funcs: &mut Vec<u8>,
    first_stmt: i32,
    parm_start: i32,
    locals: i32,
    s_name: i32,
    numparms: i32,
    parm_size: [u8; 8],
) {
    push_i32(funcs, first_stmt);
    push_i32(funcs, parm_start);
    push_i32(funcs, locals);
    push_i32(funcs, 0);
    push_i32(funcs, s_name);
    push_i32(funcs, 0);
    push_i32(funcs, numparms);
    funcs.extend_from_slice(&parm_size);
}

fn build_synthetic_pak(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(b"PACK");
    push_i32(&mut data, 0);
    push_i32(&mut data, 0);
    let mut entries = Vec::new();
    for (name, bytes) in files {
        let ofs = data.len() as i32;
        data.extend_from_slice(bytes);
        entries.push((*name, ofs, bytes.len() as i32));
    }
    let dir_ofs = data.len() as i32;
    let dir_len = (entries.len() * 64) as i32;
    for (name, ofs, len) in entries {
        let mut nb = [0u8; 56];
        let raw = name.as_bytes();
        for i in 0..raw.len().min(55) {
            nb[i] = raw[i];
        }
        data.extend_from_slice(&nb);
        push_i32(&mut data, ofs);
        push_i32(&mut data, len);
    }
    data[4..8].copy_from_slice(&dir_ofs.to_le_bytes());
    data[8..12].copy_from_slice(&dir_len.to_le_bytes());
    data
}

fn build_lit_box_bsp(floor_light: u8) -> Vec<u8> {
    let ent_text = b"{\"classname\" \"worldspawn\"}\n{\"classname\" \"info_player_start\" \"origin\" \"-64 0 -100\"}\n\0";
    let mut planes = Vec::new();
    // Planes 0..5: hull 0 visual/point box [-128..128]^3
    // Planes 6..11: hull 1 qbsp-expanded box for [-16,-16,-24]..[16,16,32] -> [-112..112] x [-112..112] x [-104..96]
    let plane_defs: [([f32; 3], f32, i32); 12] = [
        ([-1.0, 0.0, 0.0], -128.0, 3),
        ([1.0, 0.0, 0.0], -128.0, 0),
        ([0.0, -1.0, 0.0], -128.0, 4),
        ([0.0, 1.0, 0.0], -128.0, 1),
        ([0.0, 0.0, -1.0], -128.0, 5),
        ([0.0, 0.0, 1.0], -128.0, 2),
        ([-1.0, 0.0, 0.0], -112.0, 3),
        ([1.0, 0.0, 0.0], -112.0, 0),
        ([0.0, -1.0, 0.0], -112.0, 4),
        ([0.0, 1.0, 0.0], -112.0, 1),
        ([0.0, 0.0, -1.0], -96.0, 5),
        ([0.0, 0.0, 1.0], -104.0, 2),
    ];
    for (n, d, ty) in &plane_defs {
        push_f32(&mut planes, n[0]);
        push_f32(&mut planes, n[1]);
        push_f32(&mut planes, n[2]);
        push_f32(&mut planes, *d);
        push_i32(&mut planes, *ty);
    }

    let mut mt = Vec::new();
    let mut nb = [0u8; 16];
    nb[0..4].copy_from_slice(b"wall");
    mt.extend_from_slice(&nb);
    push_u32(&mut mt, 16);
    push_u32(&mut mt, 16);
    push_u32(&mut mt, 40);
    push_u32(&mut mt, 40 + 256);
    push_u32(&mut mt, 40 + 256 + 64);
    push_u32(&mut mt, 40 + 256 + 64 + 16);
    for _ in 0..(256 + 64 + 16 + 4) {
        mt.push(100);
    }
    let mut textures = Vec::new();
    push_i32(&mut textures, 1);
    push_i32(&mut textures, 8);
    textures.extend_from_slice(&mt);

    let verts: [[f32; 3]; 8] = [
        [128.0, -128.0, -128.0],
        [128.0, 128.0, -128.0],
        [128.0, 128.0, 128.0],
        [128.0, -128.0, 128.0],
        [-128.0, -128.0, -128.0],
        [-128.0, 128.0, -128.0],
        [-128.0, 128.0, 128.0],
        [-128.0, -128.0, 128.0],
    ];
    let mut vertices = Vec::new();
    for v in &verts {
        push_f32(&mut vertices, v[0]);
        push_f32(&mut vertices, v[1]);
        push_f32(&mut vertices, v[2]);
    }

    let edge_pairs: [[u16; 2]; 13] = [
        [0, 0],
        [0, 1], [1, 2], [2, 3], [3, 0],
        [4, 5], [5, 6], [6, 7], [7, 4],
        [0, 4], [1, 5], [2, 6], [3, 7],
    ];
    let mut edges = Vec::new();
    for e in &edge_pairs {
        push_u16(&mut edges, e[0]);
        push_u16(&mut edges, e[1]);
    }

    let surfedge_ids: [i32; 24] = [
        1, 2, 3, 4,
        -8, -7, -6, -5,
        10, 6, -11, -2,
        -9, -4, 12, 8,
        -12, -3, 11, 7,
        9, 5, -10, -1,
    ];
    let mut surfedges = Vec::new();
    for se in &surfedge_ids {
        push_i32(&mut surfedges, *se);
    }

    let mut texinfos = Vec::new();
    // 0: YZ wall, 1: XY floor/ceiling
    let ti_defs: [([[f32; 4]; 2], i32, i32); 2] = [
        ([[0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], 0, 0),
        ([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]], 0, 0),
    ];
    for (vecs, mt_idx, fl) in &ti_defs {
        for r in 0..2 {
            for c in 0..4 {
                push_f32(&mut texinfos, vecs[r][c]);
            }
        }
        push_i32(&mut texinfos, *mt_idx);
        push_i32(&mut texinfos, *fl);
    }

    let lighting = vec![floor_light; 289];
    let mut faces = Vec::new();
    for i in 0..6i16 {
        push_i16(&mut faces, i);
        push_i16(&mut faces, 0);
        push_i32(&mut faces, (i as i32) * 4);
        push_i16(&mut faces, 4);
        push_i16(&mut faces, if i >= 4 { 1 } else { 0 });
        faces.extend_from_slice(&[0, 255, 255, 255]);
        push_i32(&mut faces, 0);
    }

    let mut nodes = Vec::new();
    for i in 0..6 {
        push_i32(&mut nodes, i as i32);
        let front: i16 = if i < 5 { (i + 1) as i16 } else { -2 };
        push_i16(&mut nodes, front);
        push_i16(&mut nodes, -1);
        push_i16(&mut nodes, -128);
        push_i16(&mut nodes, -128);
        push_i16(&mut nodes, -128);
        push_i16(&mut nodes, 128);
        push_i16(&mut nodes, 128);
        push_i16(&mut nodes, 128);
        push_u16(&mut nodes, i as u16);
        push_u16(&mut nodes, 1);
    }

    // Hull 1 clipnodes use expanded planes 6..11 (qbsp hull 1).
    let mut clipnodes = Vec::new();
    for i in 0..6 {
        push_i32(&mut clipnodes, (6 + i) as i32);
        let front: i16 = if i < 5 { (i + 1) as i16 } else { CONTENTS_EMPTY as i16 };
        push_i16(&mut clipnodes, front);
        push_i16(&mut clipnodes, CONTENTS_SOLID as i16);
    }

    let mut leafs = Vec::new();
    push_i32(&mut leafs, CONTENTS_SOLID);
    push_i32(&mut leafs, -1);
    for _ in 0..6 {
        push_i16(&mut leafs, 0);
    }
    push_u16(&mut leafs, 0);
    push_u16(&mut leafs, 0);
    leafs.extend_from_slice(&[0u8; 4]);

    push_i32(&mut leafs, CONTENTS_EMPTY);
    push_i32(&mut leafs, 0);
    push_i16(&mut leafs, -128);
    push_i16(&mut leafs, -128);
    push_i16(&mut leafs, -128);
    push_i16(&mut leafs, 128);
    push_i16(&mut leafs, 128);
    push_i16(&mut leafs, 128);
    push_u16(&mut leafs, 0);
    push_u16(&mut leafs, 6);
    leafs.extend_from_slice(&[0u8; 4]);

    let mut marksurfaces = Vec::new();
    for f in 0u16..6u16 {
        push_u16(&mut marksurfaces, f);
    }
    let visibility = vec![0x01u8];

    let mut models = Vec::new();
    for c in [-128.0f32, -128.0, -128.0, 128.0, 128.0, 128.0, 0.0, 0.0, 0.0] {
        push_f32(&mut models, c);
    }
    push_i32(&mut models, 0);
    push_i32(&mut models, 0);
    push_i32(&mut models, 0);
    push_i32(&mut models, 0);
    push_i32(&mut models, 1);
    push_i32(&mut models, 0);
    push_i32(&mut models, 6);

    let lumps: [&[u8]; HEADER_LUMPS] = [
        ent_text,
        &planes,
        &textures,
        &vertices,
        &visibility,
        &nodes,
        &texinfos,
        &faces,
        &lighting,
        &clipnodes,
        &leafs,
        &marksurfaces,
        &edges,
        &surfedges,
        &models,
    ];
    let mut out = Vec::new();
    push_i32(&mut out, BSP_VERSION);
    let mut ofs = 4 + HEADER_LUMPS * 8;
    for l in &lumps {
        push_i32(&mut out, ofs as i32);
        push_i32(&mut out, l.len() as i32);
        ofs += l.len();
    }
    for l in &lumps {
        out.extend_from_slice(l);
    }
    out
}

fn assemble_progs(
    stmts: &[u8],
    funcs: &[u8],
    strings: &[u8],
    globals: &[i32],
) -> Vec<u8> {
    let mut gbytes = Vec::new();
    for g in globals {
        push_i32(&mut gbytes, *g);
    }
    let ofs_stmts = 60usize;
    let ofs_funcs = ofs_stmts + stmts.len();
    let ofs_strs = ofs_funcs + funcs.len();
    let ofs_globs = ofs_strs + strings.len();

    let mut raw = Vec::new();
    push_i32(&mut raw, PROG_VERSION);
    push_i32(&mut raw, PROGHEADER_CRC);
    push_i32(&mut raw, ofs_stmts as i32);
    push_i32(&mut raw, (stmts.len() / 8) as i32);
    push_i32(&mut raw, ofs_funcs as i32);
    push_i32(&mut raw, 0);
    push_i32(&mut raw, ofs_funcs as i32);
    push_i32(&mut raw, 0);
    push_i32(&mut raw, ofs_funcs as i32);
    push_i32(&mut raw, (funcs.len() / 36) as i32);
    push_i32(&mut raw, ofs_strs as i32);
    push_i32(&mut raw, strings.len() as i32);
    push_i32(&mut raw, ofs_globs as i32);
    push_i32(&mut raw, globals.len() as i32);
    push_i32(&mut raw, 105);
    raw.extend_from_slice(stmts);
    raw.extend_from_slice(funcs);
    raw.extend_from_slice(strings);
    raw.extend_from_slice(&gbytes);
    raw
}

#[test]
fn sv_check_bottom_and_movetogoal_steer_around_obstacle() {
    let bsp_bytes = build_lit_box_bsp(200);
    let bsp = match BspModel::parse("maps/nav.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse nav bsp"),
    };

    let mut vm = ProgsVm::empty();
    let mut fx = BuiltinEffects::new();

    // Monster at [-60, 0, -104] (feet at z=-128 on BSP floor).
    let mon = vm.spawn_edict(0.0);
    vm.edicts[mon].set_vec3(EV_ORIGIN, [-60.0, 0.0, -104.0]);
    vm.edicts[mon].set_vec3(EV_MINS, [-16.0, -16.0, -24.0]);
    vm.edicts[mon].set_vec3(EV_MAXS, [16.0, 16.0, 32.0]);
    vm.edicts[mon].set_f32(EV_SOLID, SOLID_SLIDEBOX as f32);
    vm.edicts[mon].set_f32(EV_MOVETYPE, MOVETYPE_STEP as f32);
    vm.edicts[mon].set_f32(EV_FLAGS, (FL_MONSTER | FL_ONGROUND) as f32);
    vm.edicts[mon].set_f32(EV_IDEAL_YAW, 0.0);
    vm.edicts[mon].set_f32(EV_YAW_SPEED, 45.0);
    link_edict_bounds(&mut vm, mon);

    // Footing check: on floor -> true; floating high in midair -> false.
    assert!(sv_check_bottom(&bsp, &vm, mon));
    vm.edicts[mon].set_vec3(EV_ORIGIN, [-60.0, 0.0, 40.0]);
    assert!(!sv_check_bottom(&bsp, &vm, mon));
    vm.edicts[mon].set_vec3(EV_ORIGIN, [-60.0, 0.0, -104.0]);
    link_edict_bounds(&mut vm, mon);

    // Solid pillar obstacle directly ahead at [-20, 0, -104].
    let pillar = vm.spawn_edict(0.0);
    vm.edicts[pillar].set_vec3(EV_ORIGIN, [-20.0, 0.0, -104.0]);
    vm.edicts[pillar].set_vec3(EV_MINS, [-12.0, -12.0, -24.0]);
    vm.edicts[pillar].set_vec3(EV_MAXS, [12.0, 12.0, 32.0]);
    vm.edicts[pillar].set_f32(EV_SOLID, SOLID_BBOX as f32);
    link_edict_bounds(&mut vm, pillar);

    // Goal behind the pillar at [60, 0, -104].
    let goal = vm.spawn_edict(0.0);
    vm.edicts[goal].set_vec3(EV_ORIGIN, [60.0, 0.0, -104.0]);
    vm.edicts[goal].set_vec3(EV_MINS, [-8.0, -8.0, -8.0]);
    vm.edicts[goal].set_vec3(EV_MAXS, [8.0, 8.0, 8.0]);
    link_edict_bounds(&mut vm, goal);

    vm.edicts[mon].set_i32(EV_GOALENTITY, goal as i32);
    vm.edicts[mon].set_i32(EV_ENEMY, goal as i32);

    for _ in 0..40 {
        sv_move_to_goal(&bsp, &mut vm, mon, 10.0, &mut fx);
    }
    let final_org = vm.edicts[mon].get_vec3(EV_ORIGIN);
    assert!(
        final_org[0] > -20.0,
        "monster should steer around pillar past x=-20, got {:?}",
        final_org
    );
}

#[test]
fn checkclient_pvs_notarget_and_aim_vertical_autoaim() {
    let bsp_bytes = build_lit_box_bsp(200);
    let bsp = match BspModel::parse("maps/aim.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse aim bsp"),
    };

    // Progs: func 1 calls checkclient() (-17); func 2 calls aim(self, 1000) (-44).
    let mut strings = vec![0u8];
    let add_str = |tbl: &mut Vec<u8>, s: &str| -> i32 {
        let ofs = tbl.len() as i32;
        tbl.extend_from_slice(s.as_bytes());
        tbl.push(0);
        ofs
    };
    let s_f1 = add_str(&mut strings, "run_check");
    let s_f2 = add_str(&mut strings, "run_aim");
    let s_cc = add_str(&mut strings, "checkclient");
    let s_aim = add_str(&mut strings, "aim");

    let mut globals = vec![0i32; 140];
    globals[100] = 3; // func 3 = checkclient
    globals[101] = 4; // func 4 = aim
    globals[102] = 1000.0f32.to_bits() as i32;

    let mut stmts = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 0
    // func 1 at 1:
    push_stmt(&mut stmts, OP_CALL0, 100, 0, 0); // 1
    push_stmt(&mut stmts, OP_DONE, OFS_RETURN as i16, 0, 0); // 2
    // func 2 at 3:
    push_stmt(&mut stmts, OP_STORE_F, GL_SELF as i16, OFS_PARM0 as i16, 0); // 3
    push_stmt(&mut stmts, OP_STORE_F, 102, OFS_PARM1 as i16, 0); // 4
    push_stmt(&mut stmts, OP_CALL2, 101, 0, 0); // 5
    push_stmt(&mut stmts, OP_DONE, OFS_RETURN as i16, 0, 0); // 6

    let mut funcs = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]);
    push_func(&mut funcs, 1, 120, 0, s_f1, 0, [0; 8]);
    push_func(&mut funcs, 3, 122, 0, s_f2, 0, [0; 8]);
    push_func(&mut funcs, -17, 0, 0, s_cc, 0, [0; 8]);
    push_func(&mut funcs, -44, 0, 0, s_aim, 2, [1, 1, 0, 0, 0, 0, 0, 0]);

    let raw = assemble_progs(&stmts, &funcs, &strings, &globals);
    let mut vm = ProgsVm::parse(&raw).expect("parse progs");
    let mut fx = BuiltinEffects::new();

    // Player at [-60, 0, -40]
    vm.edicts[1].free = false;
    vm.num_edicts = 2;
    vm.edicts[1].set_vec3(EV_ORIGIN, [-60.0, 0.0, -40.0]);
    vm.edicts[1].set_vec3(EV_MINS, [-16.0, -16.0, -24.0]);
    vm.edicts[1].set_vec3(EV_MAXS, [16.0, 16.0, 32.0]);
    link_edict_bounds(&mut vm, 1);

    // Enemy at [60, 0, +16] (feet at -8, above player's flat horizontal eye line at z=-20)
    let foe = vm.spawn_edict(0.0);
    vm.edicts[foe].set_vec3(EV_ORIGIN, [60.0, 0.0, 16.0]);
    vm.edicts[foe].set_vec3(EV_MINS, [-16.0, -16.0, -24.0]);
    vm.edicts[foe].set_vec3(EV_MAXS, [16.0, 16.0, 32.0]);
    vm.edicts[foe].set_f32(EV_SOLID, SOLID_SLIDEBOX as f32);
    vm.edicts[foe].set_f32(EV_TAKEDAMAGE, 2.0);
    link_edict_bounds(&mut vm, foe);

    // PF_checkclient sees player when FL_NOTARGET is off, hides player when FL_NOTARGET is on.
    vm.set_global_i32(GL_SELF, foe as i32);
    assert!(vm.execute_program_with_bsp(1, &mut fx, Some(&bsp)));
    assert_eq!(vm.get_global_i32(OFS_RETURN), 1);

    vm.edicts[1].set_f32(EV_FLAGS, FL_NOTARGET as f32);
    assert!(vm.execute_program_with_bsp(1, &mut fx, Some(&bsp)));
    assert_eq!(vm.get_global_i32(OFS_RETURN), 0);

    // PF_aim tilts upward toward elevated enemy when looking flat along +X.
    vm.set_global_i32(GL_SELF, 1);
    vm.set_global_vec3(GL_V_FORWARD, [1.0, 0.0, 0.0]);
    assert!(vm.execute_program_with_bsp(2, &mut fx, Some(&bsp)));
    let aimed = vm.get_global_vec3(OFS_RETURN);
    assert!(
        aimed[2] > 0.05,
        "PF_aim should tilt z upward toward elevated foe, got {:?}",
        aimed
    );
}

#[test]
fn movetype_push_elevator_carries_rider_and_triggers_blocked_on_crush() {
    let bsp_bytes = build_lit_box_bsp(200);
    let bsp = match BspModel::parse("maps/lift.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse lift bsp"),
    };

    // Progs with func 1 = lift_blocked() setting global[130] = 1.0
    let mut strings = vec![0u8];
    let s_blk = strings.len() as i32;
    strings.extend_from_slice(b"lift_blocked\0");
    let mut globals = vec![0i32; 140];
    globals[121] = 1.0f32.to_bits() as i32;
    let mut stmts = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0);
    push_stmt(&mut stmts, OP_STORE_F, 121, 130, 0);
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0);
    let mut funcs = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]);
    push_func(&mut funcs, 1, 135, 0, s_blk, 0, [0; 8]);

    let raw = assemble_progs(&stmts, &funcs, &strings, &globals);
    let mut vm = ProgsVm::parse(&raw).expect("parse progs");
    let mut fx = BuiltinEffects::new();

    // Elevator at [0, 0, -80], box [-32,-32,-8]..[32,32,8]
    let lift = vm.spawn_edict(0.0);
    vm.edicts[lift].set_vec3(EV_ORIGIN, [0.0, 0.0, -80.0]);
    vm.edicts[lift].set_vec3(EV_MINS, [-32.0, -32.0, -8.0]);
    vm.edicts[lift].set_vec3(EV_MAXS, [32.0, 32.0, 8.0]);
    vm.edicts[lift].set_f32(EV_SOLID, SOLID_BSP as f32);
    vm.edicts[lift].set_f32(EV_MOVETYPE, MOVETYPE_PUSH as f32);
    vm.edicts[lift].set_vec3(EV_VELOCITY, [0.0, 0.0, 80.0]);
    vm.edicts[lift].set_i32(EV_BLOCKED, 1);
    link_edict_bounds(&mut vm, lift);

    // Player standing on the elevator at [0, 0, -48] (feet at -72, top of lift at -72)
    vm.edicts[1].free = false;
    vm.edicts[1].set_vec3(EV_ORIGIN, [0.0, 0.0, -48.0]);
    vm.edicts[1].set_vec3(EV_MINS, [-16.0, -16.0, -24.0]);
    vm.edicts[1].set_vec3(EV_MAXS, [16.0, 16.0, 32.0]);
    vm.edicts[1].set_f32(EV_SOLID, SOLID_SLIDEBOX as f32);
    vm.edicts[1].set_f32(EV_MOVETYPE, MOVETYPE_WALK as f32);
    vm.edicts[1].set_f32(EV_FLAGS, FL_ONGROUND as f32);
    vm.edicts[1].set_i32(EV_GROUNDENTITY, lift as i32);
    link_edict_bounds(&mut vm, 1);

    let params = PhysParams::standard();
    sv_physics(&bsp, &mut vm, &params, 0.25, &mut fx);
    // Lift rose by +20 (to -60), carrying player by +20 (to -28)!
    assert!((vm.edicts[lift].get_vec3(EV_ORIGIN)[2] - (-60.0)).abs() < 0.01);
    assert!((vm.edicts[1].get_vec3(EV_ORIGIN)[2] - (-28.0)).abs() < 1.0);
    assert_eq!(vm.get_global_f32(130), 0.0);

    // Now move player near the ceiling (z = 92, head at 124) and push lift up by +20 into ceiling (z=128):
    vm.edicts[lift].set_vec3(EV_ORIGIN, [0.0, 0.0, 60.0]);
    link_edict_bounds(&mut vm, lift);
    vm.edicts[1].set_vec3(EV_ORIGIN, [0.0, 0.0, 92.0]);
    vm.edicts[1].set_f32(EV_FLAGS, FL_ONGROUND as f32);
    vm.edicts[1].set_i32(EV_GROUNDENTITY, lift as i32);
    link_edict_bounds(&mut vm, 1);

    let ltime_before = vm.edicts[lift].get_f32(EV_LTIME);
    sv_physics(&bsp, &mut vm, &params, 0.25, &mut fx);
    assert_eq!(vm.get_global_f32(130), 1.0, "EV_BLOCKED must fire when rider is crushed into ceiling");
    assert!((vm.edicts[lift].get_vec3(EV_ORIGIN)[2] - 60.0).abs() < 0.01, "blocked lift must revert");
    assert!((vm.edicts[lift].get_f32(EV_LTIME) - ltime_before).abs() < 0.001, "blocked lift must not advance ltime");
}

#[test]
fn quakec_write_temp_entity_dispatches_explosions_and_renders_lightning_beam() {
    let bsp_bytes = build_lit_box_bsp(200);

    // Progs: PlayerPreThink writes SVC_TEMP_ENTITY + TE_EXPLOSION and TE_LIGHTNING1 via WriteByte/Short/Coord!
    let mut strings = vec![0u8];
    let add_str = |tbl: &mut Vec<u8>, s: &str| -> i32 {
        let ofs = tbl.len() as i32;
        tbl.extend_from_slice(s.as_bytes());
        tbl.push(0);
        ofs
    };
    let s_pre = add_str(&mut strings, "prethink");
    let s_wb = add_str(&mut strings, "WriteByte");
    let s_ws = add_str(&mut strings, "WriteShort");
    let s_wc = add_str(&mut strings, "WriteCoord");

    let mut globals = vec![0i32; 160];
    globals[GL_PLAYERPRETHINK] = 1; // func 1
    globals[100] = 2; // WriteByte (-52)
    globals[101] = 3; // WriteShort (-54)
    globals[102] = 4; // WriteCoord (-56)
    globals[103] = 0.0f32.to_bits() as i32; // MSG_BROADCAST = 0
    globals[104] = (SVC_TEMP_ENTITY as f32).to_bits() as i32;
    globals[105] = (TE_EXPLOSION as f32).to_bits() as i32;
    globals[106] = (TE_LIGHTNING1 as f32).to_bits() as i32;
    globals[107] = 1.0f32.to_bits() as i32; // ent = 1
    globals[108] = 16.0f32.to_bits() as i32; // start x = 16
    globals[109] = 96.0f32.to_bits() as i32; // end x = 96
    globals[110] = (-78.0f32).to_bits() as i32; // z = -78 (eye height at player z=-100)

    let mut stmts = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 0
    // Helper macro-free emitter for Write*(0, val_slot)
    let emit_w = |s: &mut Vec<u8>, fn_slot: i16, val_slot: i16| {
        push_stmt(s, OP_STORE_F, 103, OFS_PARM0 as i16, 0);
        push_stmt(s, OP_STORE_F, val_slot, OFS_PARM1 as i16, 0);
        push_stmt(s, OP_CALL2, fn_slot, 0, 0);
    };
    // Emit TE_EXPLOSION at (96, 0, -78)
    emit_w(&mut stmts, 100, 104);
    emit_w(&mut stmts, 100, 105);
    emit_w(&mut stmts, 102, 109);
    emit_w(&mut stmts, 102, 103);
    emit_w(&mut stmts, 102, 110);
    // Emit TE_LIGHTNING1 ent=1 from (16, 0, -78) to (96, 0, -78)
    emit_w(&mut stmts, 100, 104);
    emit_w(&mut stmts, 100, 106);
    emit_w(&mut stmts, 101, 107);
    emit_w(&mut stmts, 102, 108);
    emit_w(&mut stmts, 102, 103);
    emit_w(&mut stmts, 102, 110);
    emit_w(&mut stmts, 102, 109);
    emit_w(&mut stmts, 102, 103);
    emit_w(&mut stmts, 102, 110);
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0);

    let mut funcs = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]);
    push_func(&mut funcs, 1, 140, 0, s_pre, 0, [0; 8]);
    push_func(&mut funcs, -52, 0, 0, s_wb, 2, [1, 1, 0, 0, 0, 0, 0, 0]);
    push_func(&mut funcs, -54, 0, 0, s_ws, 2, [1, 1, 0, 0, 0, 0, 0, 0]);
    push_func(&mut funcs, -56, 0, 0, s_wc, 2, [1, 1, 0, 0, 0, 0, 0, 0]);

    let progs_raw = assemble_progs(&stmts, &funcs, &strings, &globals);
    let pak_bytes = build_synthetic_pak(&[
        ("maps/beam.bsp", &bsp_bytes),
        ("progs.dat", &progs_raw),
    ]);
    let mut pak = PakFilesystem::new();
    assert!(pak.mount_pak(pak_bytes).is_ok());

    let cvars = CvarRegistry::new();
    let mut con = Console::new();
    let mut world = QuakeWorld::new();
    assert!(world.spawn_server("beam", &pak, &cvars, &mut con));

    let cmd = UserCmd::zero();
    world.step_server_frame(1.0 / 60.0, &cmd, &pak, &cvars, &mut con);

    assert!(!world.particles.is_empty(), "QuakeC TE_EXPLOSION must spawn particles");
    assert!(!world.dlights.is_empty(), "QuakeC TE_EXPLOSION must spawn dlight");
    assert_eq!(world.beams.len(), 1, "QuakeC TE_LIGHTNING1 must create active beam");

    let mut vid = Video::new(1);
    let mut gfx = GfxCache::new();
    world.render_scene(&mut vid, &mut gfx, 90.0, false);

    // Beam draws white core (254) / electric blue (244) pixels in view!
    let beam_pixels = vid.frame.iter().filter(|&&c| c == 254 || c == 244).count();
    assert!(beam_pixels > 0, "rendered scene must contain visible lightning beam pixels");
}

#[test]
fn r_light_point_samples_bright_vs_dark_floor_and_dlight_boost() {
    let bright_bsp = match BspModel::parse("maps/bright.bsp", &build_lit_box_bsp(240)) {
        Ok(m) => m,
        Err(_) => panic!("parse bright bsp"),
    };
    let dark_bsp = match BspModel::parse("maps/dark.bsp", &build_lit_box_bsp(24)) {
        Ok(m) => m,
        Err(_) => panic!("parse dark bsp"),
    };

    let mut styles = LightStyleTable::new();
    styles.animate(0.0);

    let l_bright = sample_light_point(&bright_bsp, &styles, &[], [0.0, 0.0, -64.0]);
    let l_dark = sample_light_point(&dark_bsp, &styles, &[], [0.0, 0.0, -64.0]);
    assert!(l_bright > 0.85, "bright floor lightpoint expected >0.85, got {}", l_bright);
    assert!(l_dark < 0.25, "dark floor lightpoint expected <0.25, got {}", l_dark);

    let dlight = [DLight {
        origin: [0.0, 0.0, -64.0],
        radius: 250.0,
        die: 5.0,
    }];
    let l_dark_boosted = sample_light_point(&dark_bsp, &styles, &dlight, [0.0, 0.0, -64.0]);
    assert!(
        l_dark_boosted > l_dark + 0.35,
        "nearby dlight must brighten R_LightPoint: dark={} boosted={}",
        l_dark,
        l_dark_boosted
    );
}

#[test]
fn changelevel_preserves_spawn_parms_and_cheats_work() {
    let bsp_bytes = build_lit_box_bsp(200);

    // Progs:
    // func 1 (SetChangeParms): parm1 = self.health
    // func 2 (PutClientInServer): if parm1 > 0 -> self.health = parm1
    let mut strings = vec![0u8];
    let add_str = |tbl: &mut Vec<u8>, s: &str| -> i32 {
        let ofs = tbl.len() as i32;
        tbl.extend_from_slice(s.as_bytes());
        tbl.push(0);
        ofs
    };
    let s_scp = add_str(&mut strings, "SetChangeParms");
    let s_put = add_str(&mut strings, "PutClientInServer");

    let mut globals = vec![0i32; 160];
    globals[GL_SETCHANGEPARMS] = 1;
    globals[GL_PUTCLIENTINSERVER] = 2;
    globals[100] = EV_HEALTH as i32; // field offset of health

    let mut stmts = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 0
    // func 1 (SetChangeParms) at 1: parm1 = self.health
    push_stmt(&mut stmts, OP_LOAD_F, GL_SELF as i16, 100, GL_PARM1 as i16); // 1
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 2
    // func 2 (PutClientInServer) at 3: self.health = parm1 (if nonzero via simple copy when >0: test writes 175!)
    push_stmt(&mut stmts, OP_ADDRESS, GL_SELF as i16, 100, 110); // 3
    push_stmt(&mut stmts, OP_STOREP_F, GL_PARM1 as i16, 110, 0); // 4
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 5

    let mut funcs = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]);
    push_func(&mut funcs, 1, 140, 0, s_scp, 0, [0; 8]);
    push_func(&mut funcs, 3, 142, 0, s_put, 0, [0; 8]);

    let progs_raw = assemble_progs(&stmts, &funcs, &strings, &globals);
    let pak_bytes = build_synthetic_pak(&[
        ("maps/e1m1.bsp", &bsp_bytes),
        ("maps/e1m2.bsp", &bsp_bytes),
        ("progs.dat", &progs_raw),
    ]);

    let mut eng = QuakeEngine::init(vec![pak_bytes], 1);
    eng.exec_line("map e1m1");
    assert!(eng.world.server_active);

    // Exercise cheats: give h/a/8, notarget, fly
    eng.exec_line("give h 175");
    eng.exec_line("give a 80");
    eng.exec_line("give 8");
    eng.exec_line("notarget");
    eng.exec_line("fly");
    assert!((eng.world.vm.edicts[1].get_f32(EV_HEALTH) - 175.0).abs() < 0.01);
    assert!((eng.world.vm.edicts[1].get_f32(EV_ARMORVALUE) - 80.0).abs() < 0.01);
    assert_ne!((eng.world.vm.edicts[1].get_f32(EV_ITEMS) as u32) & IT_LIGHTNING, 0);
    assert_ne!((eng.world.vm.edicts[1].get_f32(EV_FLAGS) as i32) & FL_NOTARGET, 0);
    assert_eq!(eng.world.vm.edicts[1].get_f32(EV_MOVETYPE) as i32, MOVETYPE_FLY);

    // Console changelevel e1m2 must invoke SetChangeParms and carry parm1=175 into e1m2!
    eng.exec_line("changelevel e1m2");
    assert_eq!(eng.world.map_name, "e1m2");
    assert!(
        (eng.world.vm.edicts[1].get_f32(EV_HEALTH) - 175.0).abs() < 0.01,
        "parm1=175 must carry over across changelevel into e1m2, got {}",
        eng.world.vm.edicts[1].get_f32(EV_HEALTH)
    );
}
