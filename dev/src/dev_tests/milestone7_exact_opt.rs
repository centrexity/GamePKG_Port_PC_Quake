// Milestone 7: Upstream id Tech 2 exactness & hot-path optimization verification + benchmarks.

use std::time::Instant;

use crate::bsp::{BspModel, BSP_VERSION, CONTENTS_EMPTY, CONTENTS_SOLID, HEADER_LUMPS};
use crate::mdl::{MdlModel, MDL_VERSION};
use crate::progs::{
    BuiltinEffects, ProgsVm, EV_ANGLES, EV_LTIME, EV_MAXS, EV_MINS, EV_MODEL, EV_MOVETYPE,
    EV_NEXTTHINK, EV_ORIGIN, EV_SIZE, EV_SOLID, EV_SPAWNFLAGS, EV_THINK, EV_VELOCITY, GL_SELF,
    GL_TIME, OFS_PARM0, OFS_PARM1, OFS_RETURN, OP_CALL1, OP_CALL2, OP_DONE, OP_EQ_S, OP_NE_S,
    OP_NOT_S, OP_RETURN, OP_STORE_F, OP_STORE_S, PROGHEADER_CRC, PROG_VERSION,
};
use crate::physics::{
    sv_move, sv_physics, PhysParams, MOVE_NORMAL, MOVETYPE_PUSH, SOLID_BSP,
};
use crate::render::{
    render_bsp_world_with_scratch, render_mdl_entity, render_particles, render_spr_entity,
    CameraView, DLight, LightStyleTable, Particle, RenderStats,
};
use crate::sound::{SoundMixer, WavSample};
use crate::spr::{SprModel, SPRITE_VERSION};
use crate::video::Video;
use crate::world::{QuakeWorld, EF_BRIGHTLIGHT, EF_DIMLIGHT};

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

fn push_miptex(name: &str, fill: u8) -> Vec<u8> {
    let mut mt = Vec::new();
    let mut nb = [0u8; 16];
    let raw = name.as_bytes();
    for i in 0..raw.len().min(15) {
        nb[i] = raw[i];
    }
    mt.extend_from_slice(&nb);
    push_u32(&mut mt, 16);
    push_u32(&mut mt, 16);
    push_u32(&mut mt, 40);
    push_u32(&mut mt, 40 + 256);
    push_u32(&mut mt, 40 + 256 + 64);
    push_u32(&mut mt, 40 + 256 + 64 + 16);
    for _ in 0..(256 + 64 + 16 + 4) {
        mt.push(fill);
    }
    mt
}

fn assemble_bsp(lumps: [&[u8]; HEADER_LUMPS]) -> Vec<u8> {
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

fn build_bsp_with_animated_textures_and_submodel() -> Vec<u8> {
    let ent_text = b"{\"classname\" \"worldspawn\"}\n\0";

    // Planes 0..5: world box [-128..128]^3 (inward normals).
    // Planes 6..11: submodel *1 solid box [-16..16]^3 (outward normals for clipnodes).
    let mut planes = Vec::new();
    let plane_defs: [([f32; 3], f32, i32); 12] = [
        ([-1.0, 0.0, 0.0], -128.0, 3), // 0: +X wall (x <= 128 is front)
        ([1.0, 0.0, 0.0], -128.0, 0),  // 1: -X wall (x >= -128 is front)
        ([0.0, -1.0, 0.0], -128.0, 4), // 2: +Y wall
        ([0.0, 1.0, 0.0], -128.0, 1),  // 3: -Y wall
        ([0.0, 0.0, -1.0], -128.0, 5), // 4: +Z ceiling
        ([0.0, 0.0, 1.0], -128.0, 2),  // 5: -Z floor
        ([1.0, 0.0, 0.0], 16.0, 0),    // 6: x > 16 empty
        ([-1.0, 0.0, 0.0], 16.0, 3),   // 7: x < -16 empty
        ([0.0, 1.0, 0.0], 16.0, 1),    // 8: y > 16 empty
        ([0.0, -1.0, 0.0], 16.0, 4),   // 9: y < -16 empty
        ([0.0, 0.0, 1.0], 16.0, 2),    // 10: z > 16 empty
        ([0.0, 0.0, -1.0], 16.0, 5),   // 11: z < -16 empty
    ];
    for (n, d, ty) in &plane_defs {
        push_f32(&mut planes, n[0]);
        push_f32(&mut planes, n[1]);
        push_f32(&mut planes, n[2]);
        push_f32(&mut planes, *d);
        push_i32(&mut planes, *ty);
    }

    // Textures: +0tile (40), +1tile (120), +2tile (200), wall (90), *water (150)
    let mts = [
        push_miptex("+0tile", 40),
        push_miptex("+1tile", 120),
        push_miptex("+2tile", 200),
        push_miptex("wall", 90),
        push_miptex("*water", 150),
    ];
    let mut textures = Vec::new();
    push_i32(&mut textures, mts.len() as i32);
    let mut cur_ofs = 4 + mts.len() * 4;
    for mt in &mts {
        push_i32(&mut textures, cur_ofs as i32);
        cur_ofs += mt.len();
    }
    for mt in &mts {
        textures.extend_from_slice(mt);
    }

    // 8 box corners for [-128..128]^3
    let verts_arr: [[f32; 3]; 8] = [
        [128.0, -128.0, -128.0], // 0
        [128.0, 128.0, -128.0],  // 1
        [128.0, 128.0, 128.0],   // 2
        [128.0, -128.0, 128.0],  // 3
        [-128.0, -128.0, -128.0], // 4
        [-128.0, 128.0, -128.0],  // 5
        [-128.0, 128.0, 128.0],   // 6
        [-128.0, -128.0, 128.0],  // 7
    ];
    let mut vertices = Vec::new();
    for v in &verts_arr {
        push_f32(&mut vertices, v[0]);
        push_f32(&mut vertices, v[1]);
        push_f32(&mut vertices, v[2]);
    }

    // 12 edges (index 0 unused)
    let edge_pairs: [[u16; 2]; 13] = [
        [0, 0],
        [0, 1], [1, 2], [2, 3], [3, 0], // +X face (edges 1..4)
        [4, 5], [5, 6], [6, 7], [7, 4], // -X face (edges 5..8)
        [0, 4], [1, 5], [2, 6], [3, 7], // connecting edges 9..12
    ];
    let mut edges = Vec::new();
    for e in &edge_pairs {
        push_u16(&mut edges, e[0]);
        push_u16(&mut edges, e[1]);
    }

    // 6 faces (4 surfedges each = 24 surfedges)
    let surfedge_ids: [i32; 24] = [
        1, 2, 3, 4,       // Face 0: +X wall (+0tile)
        -8, -7, -6, -5,   // Face 1: -X wall (wall)
        10, 6, -11, -2,   // Face 2: +Y wall (wall)
        -9, -4, 12, 8,    // Face 3: -Y wall (wall)
        -12, -3, 11, 7,   // Face 4: +Z ceiling (wall)
        9, 5, -10, -1,    // Face 5: -Z floor (*water)
    ];
    let mut surfedges = Vec::new();
    for se in &surfedge_ids {
        push_i32(&mut surfedges, *se);
    }

    // Texinfo 0 (+0tile on YZ plane), Texinfo 1 (wall on XZ/YZ), Texinfo 2 (*water on XY)
    let mut texinfos = Vec::new();
    let ti_defs: [([[f32; 4]; 2], i32, i32); 3] = [
        ([[0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], 0, 0),
        ([[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]], 3, 0),
        ([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]], 4, 1),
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

    // Lightmap: uniform bright 255 for all faces (17x17 = 289 bytes).
    let lighting = vec![255u8; 289];

    let face_defs: [(i16, i32, i16); 6] = [
        (0, 0, 0),  // +X (+0tile)
        (1, 4, 1),  // -X
        (2, 8, 1),  // +Y
        (3, 12, 1), // -Y
        (4, 16, 1), // +Z
        (5, 20, 2), // -Z (*water)
    ];
    let mut faces = Vec::new();
    for (pnum, firste, ti) in &face_defs {
        push_i16(&mut faces, *pnum);
        push_i16(&mut faces, 0); // side
        push_i32(&mut faces, *firste);
        push_i16(&mut faces, 4); // numedges
        push_i16(&mut faces, *ti);
        faces.extend_from_slice(&[0, 255, 255, 255]);
        push_i32(&mut faces, 0);
    }

    // World BSP nodes 0..6 (world box) + submodel *1 BSP nodes 6..12 (solid box [-16..16]^3).
    let mut nodes = Vec::new();
    for i in 0..6 {
        push_i32(&mut nodes, i as i32); // planenum
        let front_child: i16 = if i < 5 { (i + 1) as i16 } else { -2 }; // !1 == -2 -> leaf 1 (EMPTY)
        let back_child: i16 = -1; // !0 == -1 -> leaf 0 (SOLID)
        push_i16(&mut nodes, front_child);
        push_i16(&mut nodes, back_child);
        push_i16(&mut nodes, -128);
        push_i16(&mut nodes, -128);
        push_i16(&mut nodes, -128);
        push_i16(&mut nodes, 128);
        push_i16(&mut nodes, 128);
        push_i16(&mut nodes, 128);
        push_u16(&mut nodes, 0);
        push_u16(&mut nodes, 0);
    }
    for i in 0..6 {
        push_i32(&mut nodes, (6 + i) as i32); // outward box plane
        let front_child: i16 = -2; // leaf 1 (EMPTY)
        let back_child: i16 = if i < 5 { (6 + i + 1) as i16 } else { -1 }; // leaf 0 (SOLID)
        push_i16(&mut nodes, front_child);
        push_i16(&mut nodes, back_child);
        push_i16(&mut nodes, -16);
        push_i16(&mut nodes, -16);
        push_i16(&mut nodes, -16);
        push_i16(&mut nodes, 16);
        push_i16(&mut nodes, 16);
        push_i16(&mut nodes, 16);
        push_u16(&mut nodes, 0);
        push_u16(&mut nodes, 0);
    }

    // Clipnodes:
    // 0..5: world box (inside empty, outside solid)
    // 6..11: submodel *1 solid box [-16..16]^3 (front = EMPTY, back = next clipnode -> SOLID)
    let mut clipnodes = Vec::new();
    for i in 0..6 {
        push_i32(&mut clipnodes, i as i32);
        let front: i16 = if i < 5 { (i + 1) as i16 } else { CONTENTS_EMPTY as i16 };
        let back: i16 = CONTENTS_SOLID as i16;
        push_i16(&mut clipnodes, front);
        push_i16(&mut clipnodes, back);
    }
    for i in 0..6 {
        push_i32(&mut clipnodes, (6 + i) as i32);
        let front: i16 = CONTENTS_EMPTY as i16;
        let back: i16 = if i < 5 { (6 + i + 1) as i16 } else { CONTENTS_SOLID as i16 };
        push_i16(&mut clipnodes, front);
        push_i16(&mut clipnodes, back);
    }

    // Leafs: leaf 0 = SOLID, leaf 1 = EMPTY with marksurfaces 0..6
    let mut leafs = Vec::new();
    // leaf 0
    push_i32(&mut leafs, CONTENTS_SOLID);
    push_i32(&mut leafs, -1);
    for _ in 0..6 {
        push_i16(&mut leafs, 0);
    }
    push_u16(&mut leafs, 0);
    push_u16(&mut leafs, 0);
    leafs.extend_from_slice(&[0u8; 4]);
    // leaf 1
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

    // Submodels: *0 world, *1 door [-16..16]^3 with headnode [6, 6, 6, 6]
    let mut models = Vec::new();
    // *0
    for c in [-128.0f32, -128.0, -128.0, 128.0, 128.0, 128.0, 0.0, 0.0, 0.0] {
        push_f32(&mut models, c);
    }
    push_i32(&mut models, 0); // headnode[0] (nodes[0])
    push_i32(&mut models, 0); // headnode[1] (clipnodes[0])
    push_i32(&mut models, 0); // headnode[2]
    push_i32(&mut models, 0); // headnode[3]
    push_i32(&mut models, 1); // visleafs
    push_i32(&mut models, 0); // firstface
    push_i32(&mut models, 6); // numfaces
    // *1
    for c in [-16.0f32, -16.0, -16.0, 16.0, 16.0, 16.0, 0.0, 0.0, 0.0] {
        push_f32(&mut models, c);
    }
    push_i32(&mut models, 6); // headnode[0] -> clipnodes[6]
    push_i32(&mut models, 6); // headnode[1] -> clipnodes[6]
    push_i32(&mut models, 6); // headnode[2]
    push_i32(&mut models, 6); // headnode[3]
    push_i32(&mut models, 0); // visleafs
    push_i32(&mut models, 0); // firstface
    push_i32(&mut models, 0); // numfaces

    assemble_bsp([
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
    ])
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

fn build_synthetic_mdl_cube() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"IDPO");
    push_i32(&mut out, MDL_VERSION);
    push_f32(&mut out, 0.2);
    push_f32(&mut out, 0.2);
    push_f32(&mut out, 0.2);
    push_f32(&mut out, -16.0);
    push_f32(&mut out, -16.0);
    push_f32(&mut out, -16.0);
    push_f32(&mut out, 32.0);
    push_f32(&mut out, 0.0);
    push_f32(&mut out, 0.0);
    push_f32(&mut out, 0.0);
    push_i32(&mut out, 1); // numskins
    push_i32(&mut out, 16); // skinwidth
    push_i32(&mut out, 16); // skinheight
    push_i32(&mut out, 4); // numverts
    push_i32(&mut out, 2); // numtris
    push_i32(&mut out, 1); // numframes
    push_i32(&mut out, 0);
    push_i32(&mut out, 0);
    push_f32(&mut out, 16.0);

    // 1 single skin
    push_i32(&mut out, 0);
    for _ in 0..(16 * 16) {
        out.push(200);
    }
    // 4 stverts
    let st = [(0, 0), (15, 0), (15, 15), (0, 15)];
    for (s, t) in st {
        push_i32(&mut out, 0);
        push_i32(&mut out, s);
        push_i32(&mut out, t);
    }
    // 2 triangles
    for tri in [[0, 1, 2], [0, 2, 3]] {
        push_i32(&mut out, 1);
        push_i32(&mut out, tri[0]);
        push_i32(&mut out, tri[1]);
        push_i32(&mut out, tri[2]);
    }
    // 1 single frame
    push_i32(&mut out, 0);
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&[160, 160, 160, 0]);
    let mut fname = [0u8; 16];
    fname[0..4].copy_from_slice(b"idle");
    out.extend_from_slice(&fname);
    let pv = [
        [80u8, 40, 40, 0],
        [80, 120, 40, 0],
        [80, 120, 120, 0],
        [80, 40, 120, 0],
    ];
    for v in pv {
        out.extend_from_slice(&v);
    }
    out
}

fn build_synthetic_spr_quad() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"IDSP");
    push_i32(&mut out, SPRITE_VERSION);
    push_i32(&mut out, 2);
    push_f32(&mut out, 16.0);
    push_i32(&mut out, 16);
    push_i32(&mut out, 16);
    push_i32(&mut out, 1);
    push_f32(&mut out, 0.0);
    push_i32(&mut out, 0);
    push_i32(&mut out, 0);
    push_i32(&mut out, -8);
    push_i32(&mut out, 8);
    push_i32(&mut out, 16);
    push_i32(&mut out, 16);
    for _ in 0..(16 * 16) {
        out.push(230);
    }
    out
}

#[test]
fn bsp_animated_textures_cycle_at_5hz_and_render_distinct_frames() {
    let bsp_bytes = build_bsp_with_animated_textures_and_submodel();
    let bsp = match BspModel::parse("maps/anim.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("failed to parse anim bsp"),
    };

    assert_eq!(bsp.textures[0].anim_seq, vec![0, 1, 2]);
    assert_eq!(bsp.textures[1].anim_seq, vec![0, 1, 2]);
    assert_eq!(bsp.textures[2].anim_seq, vec![0, 1, 2]);
    assert!(bsp.textures[3].anim_seq.is_empty());

    assert_eq!(bsp.animated_texture_idx(0, 0.0), 0);
    assert_eq!(bsp.animated_texture_idx(0, 0.21), 1);
    assert_eq!(bsp.animated_texture_idx(0, 0.41), 2);
    assert_eq!(bsp.animated_texture_idx(0, 0.61), 0);

    let styles = LightStyleTable::new();
    let mut vid0 = Video::new(1);
    let mut vid1 = Video::new(1);
    let mut vid2 = Video::new(1);
    let mut scratch = Vec::new();
    let mut stats = RenderStats::zero();

    // Camera at origin looking toward +X face (+0tile -> +1tile -> +2tile).
    let cam0 = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 176, 0.0, true);
    let cam1 = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 176, 0.21, true);
    let cam2 = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 176, 0.41, true);

    render_bsp_world_with_scratch(&mut vid0, &cam0, &bsp, &styles, &[], &mut scratch, &mut stats);
    render_bsp_world_with_scratch(&mut vid1, &cam1, &bsp, &styles, &[], &mut scratch, &mut stats);
    render_bsp_world_with_scratch(&mut vid2, &cam2, &bsp, &styles, &[], &mut scratch, &mut stats);

    let center = 88 * 320 + 160;
    assert_eq!(vid0.frame[center], 40);
    assert_eq!(vid1.frame[center], 120);
    assert_eq!(vid2.frame[center], 200);
}

#[test]
fn solid_bsp_submodel_setmodel_bounds_clipnode_trace_and_push_ltime() {
    let bsp_bytes = build_bsp_with_animated_textures_and_submodel();
    let bsp = match BspModel::parse("maps/door.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("failed to parse door bsp"),
    };

    // Build minimal progs.dat with:
    // func 1: init_door() -> setmodel(self, "*1")
    // func 2: builtin #3 (setmodel)
    // func 3: door_done() -> self.velocity = '0 0 0' (sets global[130] = 1.0 as flag)
    let mut strings = vec![0u8];
    let add_str = |tbl: &mut Vec<u8>, s: &str| -> i32 {
        let ofs = tbl.len() as i32;
        tbl.extend_from_slice(s.as_bytes());
        tbl.push(0);
        ofs
    };
    let s_init = add_str(&mut strings, "init_door");
    let s_setmodel = add_str(&mut strings, "setmodel");
    let s_done = add_str(&mut strings, "door_done");
    let s_star1 = add_str(&mut strings, "*1");

    let mut globals = vec![0i32; 160];
    globals[120] = s_star1;
    globals[121] = 1.0f32.to_bits() as i32;
    globals[122] = 2; // func 2 = setmodel

    let mut stmts = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 0
    // func 1 (init_door) starts at 1:
    push_stmt(&mut stmts, OP_STORE_F, GL_SELF as i16, OFS_PARM0 as i16, 0); // 1
    push_stmt(&mut stmts, OP_STORE_S, 120, OFS_PARM1 as i16, 0); // 2
    push_stmt(&mut stmts, OP_CALL2, 122, 0, 0); // 3
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 4
    // func 3 (door_done) starts at 5:
    push_stmt(&mut stmts, OP_STORE_F, 121, 130, 0); // 5: globals[130] = 1.0
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 6

    let mut funcs = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]);
    push_func(&mut funcs, 1, 140, 0, s_init, 0, [0; 8]);
    push_func(&mut funcs, -3, 0, 0, s_setmodel, 2, [1, 1, 0, 0, 0, 0, 0, 0]);
    push_func(&mut funcs, 5, 142, 0, s_done, 0, [0; 8]);

    let mut gbytes = Vec::new();
    for g in &globals {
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
    raw.extend_from_slice(&stmts);
    raw.extend_from_slice(&funcs);
    raw.extend_from_slice(&strings);
    raw.extend_from_slice(&gbytes);

    let mut vm = ProgsVm::parse(&raw).expect("progs parse");
    let mut fx = BuiltinEffects::new();
    fx.precached_models.push(String::new());
    fx.precached_models.push(String::from("maps/door.bsp"));
    fx.precached_models.push(String::from("*1"));

    let door = vm.spawn_edict(0.0);
    vm.edicts[door].set_vec3(EV_ORIGIN, [40.0, 0.0, 0.0]);
    vm.edicts[door].set_f32(EV_SOLID, SOLID_BSP as f32);
    vm.edicts[door].set_f32(EV_MOVETYPE, MOVETYPE_PUSH as f32);
    vm.set_global_i32(GL_SELF, door as i32);
    assert!(vm.execute_program_with_bsp(1, &mut fx, Some(&bsp)));

    // Verify PF_setmodel("*1") auto-populated mins/maxs/size from bsp.submodels[1].
    assert_eq!(vm.edicts[door].get_vec3(EV_MINS), [-16.0, -16.0, -16.0]);
    assert_eq!(vm.edicts[door].get_vec3(EV_MAXS), [16.0, 16.0, 16.0]);
    assert_eq!(vm.edicts[door].get_vec3(EV_SIZE), [32.0, 32.0, 32.0]);
    assert_eq!(vm.string_at(vm.edicts[door].get_i32(EV_MODEL)), "*1");

    // Trace from [0,0,0] toward [100,0,0]: must hit SOLID_BSP submodel *1 clipnode at x ≈ 24.0.
    let tr = sv_move(&bsp, &vm, [0.0, 0.0, 0.0], [0.0; 3], [0.0; 3], [100.0, 0.0, 0.0], MOVE_NORMAL, 1);
    assert_eq!(tr.ent_idx, door as i32);
    assert!((tr.endpos[0] - 24.0).abs() < 1.0, "expected hit near x=24, got {}", tr.endpos[0]);

    // Verify MOVETYPE_PUSH uses entity ltime (not global sv.time=50.0) and clamps final movetime!
    vm.set_global_f32(GL_TIME, 50.0);
    vm.edicts[door].set_f32(EV_LTIME, 0.0);
    vm.edicts[door].set_vec3(EV_VELOCITY, [0.0, 0.0, 100.0]);
    vm.edicts[door].set_f32(EV_NEXTTHINK, 0.5);
    vm.edicts[door].set_i32(EV_THINK, 3); // door_done

    let params = PhysParams::standard();
    sv_physics(&bsp, &mut vm, &params, 0.25, &mut fx);
    assert!((vm.edicts[door].get_f32(EV_LTIME) - 0.25).abs() < 0.001);
    assert!((vm.edicts[door].get_vec3(EV_ORIGIN)[2] - 25.0).abs() < 0.01);
    assert_eq!(vm.get_global_f32(130), 0.0, "door_done must NOT fire early when sv.time=50 but ltime=0.25");

    // Second step dt=0.30 overshoots nextthink=0.50 by 0.05; movetime must clamp to 0.25 (z=50.0)!
    sv_physics(&bsp, &mut vm, &params, 0.30, &mut fx);
    assert!((vm.edicts[door].get_f32(EV_LTIME) - 0.50).abs() < 0.001);
    assert!((vm.edicts[door].get_vec3(EV_ORIGIN)[2] - 50.0).abs() < 0.01);
    assert_eq!(vm.get_global_f32(130), 1.0, "door_done must fire exactly when ltime reaches nextthink");
}

#[test]
fn spawnflags_filtering_and_live_droptofloor_during_bsp_entity_spawn() {
    let bsp_bytes = build_bsp_with_animated_textures_and_submodel();
    let bsp = match BspModel::parse("maps/sp.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse bsp"),
    };

    // Progs with `item_floor` calling builtin #34 (droptofloor) and `spawnflags`/`origin`/`classname` fielddefs.
    let mut strings = vec![0u8];
    let add_str = |tbl: &mut Vec<u8>, s: &str| -> i32 {
        let ofs = tbl.len() as i32;
        tbl.extend_from_slice(s.as_bytes());
        tbl.push(0);
        ofs
    };
    let s_item_floor = add_str(&mut strings, "item_floor");
    let s_droptofloor = add_str(&mut strings, "droptofloor");
    let s_f_classname = add_str(&mut strings, "classname");
    let s_f_origin = add_str(&mut strings, "origin");
    let s_f_spawnflags = add_str(&mut strings, "spawnflags");

    let mut globals = vec![0i32; 140];
    globals[120] = 2; // func 2 = droptofloor

    let mut stmts = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 0
    push_stmt(&mut stmts, OP_CALL1, 120, 0, 0); // 1: droptofloor()
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 2

    let mut fielddefs = Vec::new();
    let push_fdef = |fd: &mut Vec<u8>, ftype: u16, ofs: u16, sname: i32| {
        push_u16(fd, ftype);
        push_u16(fd, ofs);
        push_i32(fd, sname);
    };
    push_fdef(&mut fielddefs, 1, crate::progs::EV_CLASSNAME as u16, s_f_classname);
    push_fdef(&mut fielddefs, 3, EV_ORIGIN as u16, s_f_origin);
    push_fdef(&mut fielddefs, 2, EV_SPAWNFLAGS as u16, s_f_spawnflags);

    let mut funcs = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]);
    push_func(&mut funcs, 1, 130, 0, s_item_floor, 0, [0; 8]);
    push_func(&mut funcs, -34, 0, 0, s_droptofloor, 0, [0; 8]);

    let mut gbytes = Vec::new();
    for g in &globals {
        push_i32(&mut gbytes, *g);
    }
    let ofs_stmts = 60usize;
    let ofs_fdefs = ofs_stmts + stmts.len();
    let ofs_funcs = ofs_fdefs + fielddefs.len();
    let ofs_strs = ofs_funcs + funcs.len();
    let ofs_globs = ofs_strs + strings.len();

    let mut raw = Vec::new();
    push_i32(&mut raw, PROG_VERSION);
    push_i32(&mut raw, PROGHEADER_CRC);
    push_i32(&mut raw, ofs_stmts as i32);
    push_i32(&mut raw, (stmts.len() / 8) as i32);
    push_i32(&mut raw, ofs_fdefs as i32);
    push_i32(&mut raw, 0);
    push_i32(&mut raw, ofs_fdefs as i32);
    push_i32(&mut raw, (fielddefs.len() / 8) as i32);
    push_i32(&mut raw, ofs_funcs as i32);
    push_i32(&mut raw, (funcs.len() / 36) as i32);
    push_i32(&mut raw, ofs_strs as i32);
    push_i32(&mut raw, strings.len() as i32);
    push_i32(&mut raw, ofs_globs as i32);
    push_i32(&mut raw, globals.len() as i32);
    push_i32(&mut raw, 105);
    raw.extend_from_slice(&stmts);
    raw.extend_from_slice(&fielddefs);
    raw.extend_from_slice(&funcs);
    raw.extend_from_slice(&strings);
    raw.extend_from_slice(&gbytes);

    let ent_text = r#"
{ "classname" "worldspawn" }
{ "classname" "item_easy" "spawnflags" "512" "origin" "0 0 0" }
{ "classname" "item_hard" "spawnflags" "256" "origin" "0 0 0" }
{ "classname" "item_sp_only" "spawnflags" "2048" "origin" "0 0 0" }
{ "classname" "item_floor" "origin" "0 0 0" }
"#;

    // Skill 0 (Easy): worldspawn + item_easy + item_sp_only + item_floor = 4 (item_hard inhibited by 256).
    let mut vm_easy = ProgsVm::parse(&raw).expect("parse");
    let mut fx = BuiltinEffects::new();
    let n_easy = vm_easy.spawn_entities_from_bsp_text_with_bsp(ent_text, &mut fx, Some(&bsp), 0, false);
    assert_eq!(n_easy, 4);

    // Verify item_floor dropped onto the BSP floor at z = -128!
    let mut found_floor = false;
    for e in 2..vm_easy.num_edicts {
        if !vm_easy.edicts[e].free
            && vm_easy.string_at(vm_easy.edicts[e].get_i32(crate::progs::EV_CLASSNAME)) == "item_floor"
        {
            let z = vm_easy.edicts[e].get_vec3(EV_ORIGIN)[2];
            assert!(z < -120.0 && z >= -130.0, "droptofloor must drop item to floor z≈-128, got {}", z);
            found_floor = true;
        }
    }
    assert!(found_floor);

    // Deathmatch: worldspawn + item_easy + item_hard + item_floor = 4 (item_sp_only inhibited by 2048).
    let mut vm_dm = ProgsVm::parse(&raw).expect("parse");
    let n_dm = vm_dm.spawn_entities_from_bsp_text_with_bsp(ent_text, &mut fx, Some(&bsp), 1, true);
    assert_eq!(n_dm, 4);
}

#[test]
fn cl_relink_entities_interpolation_angle_wrap_teleport_and_ef_dlights() {
    let mut world = QuakeWorld::new();
    world.server_active = false;
    world.cl_mtime = [2.0, 1.0];
    world.cl_time = 1.5; // frac = 0.5

    // Entity 2: smooth move + wrap-around yaw 350 -> 10 (shortest path is +20 deg -> 360.0) + EF_BRIGHTLIGHT|EF_DIMLIGHT
    world.entities[2].active = true;
    world.entities[2].msgtime = 2.0;
    world.entities[2].msg_origins = [[40.0, 20.0, 0.0], [0.0, 0.0, 0.0]];
    world.entities[2].msg_angles = [[0.0, 10.0, 0.0], [0.0, 350.0, 0.0]];
    world.entities[2].effects = EF_BRIGHTLIGHT | EF_DIMLIGHT;

    // Entity 3: teleport > 100 units (must snap directly to [200, 0, 0])
    world.entities[3].active = true;
    world.entities[3].msgtime = 2.0;
    world.entities[3].msg_origins = [[200.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
    world.entities[3].msg_angles = [[0.0, 90.0, 0.0], [0.0, 0.0, 0.0]];

    world.relink_entities();

    assert!((world.entities[2].origin[0] - 20.0).abs() < 0.001);
    assert!((world.entities[2].origin[1] - 10.0).abs() < 0.001);
    assert!((world.entities[2].angles[1] - 360.0).abs() < 0.001);
    assert_eq!(world.entities[3].origin, [200.0, 0.0, 0.0]);
    assert_eq!(world.entities[3].angles[1], 90.0);

    // Must have generated both EF_BRIGHTLIGHT (400) and EF_DIMLIGHT (200) in frame_dlights.
    assert_eq!(world.frame_dlights.len(), 2);
    assert!((world.frame_dlights[0].radius - 400.0).abs() < 0.01);
    assert!((world.frame_dlights[1].radius - 200.0).abs() < 0.01);
}

#[test]
fn progs_zero_alloc_string_ops_and_op_done_return_slot() {
    let mut strings = vec![0u8];
    let add_str = |tbl: &mut Vec<u8>, s: &str| -> i32 {
        let ofs = tbl.len() as i32;
        tbl.extend_from_slice(s.as_bytes());
        tbl.push(0);
        ofs
    };
    let s_fn = add_str(&mut strings, "test_str");
    let s_a1 = add_str(&mut strings, "quake");
    let s_a2 = add_str(&mut strings, "quake");
    let s_b = add_str(&mut strings, "id");

    let mut globals = vec![0i32; 140];
    globals[100] = s_a1;
    globals[101] = s_a2;
    globals[102] = s_b;
    globals[103] = 0; // empty string
    globals[104] = 99.0f32.to_bits() as i32;

    let mut stmts = Vec::new();
    push_stmt(&mut stmts, OP_DONE, 0, 0, 0); // 0
    push_stmt(&mut stmts, OP_EQ_S, 100, 101, 110); // 1: "quake" == "quake" -> 1.0
    push_stmt(&mut stmts, OP_EQ_S, 100, 102, 111); // 2: "quake" == "id" -> 0.0
    push_stmt(&mut stmts, OP_NE_S, 100, 102, 112); // 3: "quake" != "id" -> 1.0
    push_stmt(&mut stmts, OP_NOT_S, 103, 0, 113);  // 4: !"" -> 1.0
    push_stmt(&mut stmts, OP_NOT_S, 100, 0, 114);  // 5: !"quake" -> 0.0
    push_stmt(&mut stmts, OP_RETURN, 104, 0, 0);   // 6: return 99.0

    let mut funcs = Vec::new();
    push_func(&mut funcs, 0, 0, 0, 0, 0, [0; 8]);
    push_func(&mut funcs, 1, 130, 0, s_fn, 0, [0; 8]);

    let mut gbytes = Vec::new();
    for g in &globals {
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
    raw.extend_from_slice(&stmts);
    raw.extend_from_slice(&funcs);
    raw.extend_from_slice(&strings);
    raw.extend_from_slice(&gbytes);

    let mut vm = ProgsVm::parse(&raw).expect("parse");
    let mut fx = BuiltinEffects::new();
    assert!(vm.execute_program(1, &mut fx));
    assert_eq!(vm.get_global_f32(110), 1.0);
    assert_eq!(vm.get_global_f32(111), 0.0);
    assert_eq!(vm.get_global_f32(112), 1.0);
    assert_eq!(vm.get_global_f32(113), 1.0);
    assert_eq!(vm.get_global_f32(114), 0.0);
    assert!((vm.get_global_f32(OFS_RETURN) - 99.0).abs() < 0.001);
}

#[test]
fn benchmark_software_renderer_rgba_and_audio_frame_times() {
    let bsp_bytes = build_bsp_with_animated_textures_and_submodel();
    let bsp = match BspModel::parse("maps/bench.bsp", &bsp_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse bench bsp"),
    };
    let mdl_bytes = build_synthetic_mdl_cube();
    let mdl = match MdlModel::parse("progs/cube.mdl", &mdl_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse bench mdl"),
    };
    let spr_bytes = build_synthetic_spr_quad();
    let spr = match SprModel::parse("progs/spr.spr", &spr_bytes) {
        Ok(m) => m,
        Err(_) => panic!("parse bench spr"),
    };

    let mut styles = LightStyleTable::new();
    styles.animate(1.25);
    let dlights = [DLight {
        origin: [80.0, 16.0, 0.0],
        radius: 180.0,
        die: 10.0,
    }];
    let mut particles = Vec::new();
    for i in 0..32 {
        particles.push(Particle {
            origin: [60.0 + (i as f32), ((i as f32) - 16.0) * 2.0, ((i % 7) as f32) * 3.0],
            velocity: [0.0, 0.0, 0.0],
            color: 235,
            die: 10.0,
            ramp: 0.0,
        });
    }

    // Benchmark 1x (320x200), 2x (640x400), and 4x (1280x800).
    let mut scratch = Vec::new();
    for (scale, iters, max_us) in [(1usize, 100usize, 10_000u128), (2, 50, 20_000), (4, 20, 60_000)] {
        let mut vid = Video::new(scale);
        let mut rgba = vec![0u8; vid.width * vid.height * 4];
        let view_h = vid.height - 24 * scale;
        let cam = CameraView::build(
            [-40.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            90.0,
            vid.width,
            view_h,
            1.25,
            false,
        );
        let mut stats = RenderStats::zero();

        // Warm-up frame
        vid.clear_zbuf();
        render_bsp_world_with_scratch(&mut vid, &cam, &bsp, &styles, &dlights, &mut scratch, &mut stats);
        render_mdl_entity(&mut vid, &cam, &mdl, [56.0, -24.0, 0.0], [0.0, 30.0, 0.0], 0, 0, 0.7, &mut stats);
        render_spr_entity(&mut vid, &cam, &spr, [56.0, 24.0, 0.0], 0, &mut stats);
        render_particles(&mut vid, &cam, &particles, &mut stats);
        vid.to_rgba_slice(&mut rgba);

        let t0 = Instant::now();
        for _ in 0..iters {
            vid.clear_zbuf();
            render_bsp_world_with_scratch(&mut vid, &cam, &bsp, &styles, &dlights, &mut scratch, &mut stats);
            render_mdl_entity(&mut vid, &cam, &mdl, [56.0, -24.0, 0.0], [0.0, 30.0, 0.0], 0, 0, 0.7, &mut stats);
            render_spr_entity(&mut vid, &cam, &spr, [56.0, 24.0, 0.0], 0, &mut stats);
            render_particles(&mut vid, &cam, &particles, &mut stats);
        }
        let render_us = t0.elapsed().as_micros() / (iters as u128);

        let t1 = Instant::now();
        for _ in 0..iters {
            vid.to_rgba_slice(&mut rgba);
        }
        let rgba_us = t1.elapsed().as_micros() / (iters as u128);

        eprintln!(
            "[BENCH] {}x ({}x{}): render_3d={} us, simd_rgba8={} us, total={} us",
            scale,
            vid.width,
            vid.height,
            render_us,
            rgba_us,
            render_us + rgba_us
        );
        assert!(
            render_us + rgba_us < max_us,
            "scale {}x exceeded budget: {} us >= {} us",
            scale,
            render_us + rgba_us,
            max_us
        );
    }

    // Benchmark 48 kHz SIMD audio mixing (4 active looping channels, 800 stereo frames = 16.67ms).
    let mut mixer = SoundMixer::new();
    let sample_data: Vec<f32> = (0..1024).map(|i| ((i as f32) * 0.1).sin()).collect();
    let sfx = mixer.register_sample(WavSample {
        name: String::from("bench/loop.wav"),
        sample_rate: 11025,
        loop_start: Some(0),
        samples: sample_data,
    });
    for ch in 0..4 {
        mixer.start_sound(sfx, ch + 2, 1, [32.0 * (ch as f32), 16.0, 0.0], 0.8, 1.0, false);
    }
    let mut pcm = [0i16; 1600];
    let t_aud = Instant::now();
    for _ in 0..200 {
        mixer.mix_frames_simd(800, 0.8, &mut pcm);
    }
    let aud_us = t_aud.elapsed().as_micros() / 200;
    eprintln!("[BENCH] audio_simd_4ch_800f (48kHz 16.67ms chunk): {} us", aud_us);
    assert!(aud_us < 5_000, "audio mix too slow: {} us", aud_us);
}
