use crate::bsp::{BspModel, BSP_VERSION, CONTENTS_EMPTY, CONTENTS_SOLID, HEADER_LUMPS};
use crate::mdl::{MdlModel, MDL_VERSION};
use crate::render::{
    render_bsp_world, render_mdl_entity, render_particles, render_spr_entity, CameraView, DLight,
    LightStyleTable, Particle, RenderStats,
};
use crate::spr::{SprModel, SPRITE_VERSION};
use crate::video::Video;

pub fn build_synthetic_bsp_room(tex_name: &str, light_val: u8) -> Vec<u8> {
    let mut lumps: [Vec<u8>; HEADER_LUMPS] = Default::default();

    // LUMP 0: entities
    lumps[0] = b"{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"info_player_start\"\n\"origin\" \"0 0 0\"\n}\n\0".to_vec();

    // LUMP 1: planes: plane 0 is X = 128 facing -X (normal = [-1, 0, 0], dist = -128)
    // and plane 1 is X = 0 separating leaf 1 (front, x >= 0) and leaf 2 (back, x < 0).
    let push_plane = |buf: &mut Vec<u8>, n: [f32; 3], dist: f32, ptype: i32| {
        buf.extend_from_slice(&n[0].to_le_bytes());
        buf.extend_from_slice(&n[1].to_le_bytes());
        buf.extend_from_slice(&n[2].to_le_bytes());
        buf.extend_from_slice(&dist.to_le_bytes());
        buf.extend_from_slice(&ptype.to_le_bytes());
    };
    push_plane(&mut lumps[1], [-1.0, 0.0, 0.0], -128.0, 3);
    push_plane(&mut lumps[1], [1.0, 0.0, 0.0], -64.0, 0);

    // LUMP 2: textures (1 miptex)
    let is_sky = tex_name.starts_with("sky");
    let tw: u32 = if is_sky { 256 } else { 16 };
    let th: u32 = if is_sky { 128 } else { 16 };
    let mut tex_lump = Vec::new();
    tex_lump.extend_from_slice(&1i32.to_le_bytes());
    tex_lump.extend_from_slice(&8i32.to_le_bytes()); // offset of miptex 0
    let mut name_buf = [0u8; 16];
    let nb = tex_name.as_bytes();
    name_buf[..nb.len().min(15)].copy_from_slice(&nb[..nb.len().min(15)]);
    tex_lump.extend_from_slice(&name_buf);
    tex_lump.extend_from_slice(&tw.to_le_bytes());
    tex_lump.extend_from_slice(&th.to_le_bytes());
    tex_lump.extend_from_slice(&40u32.to_le_bytes());
    tex_lump.extend_from_slice(&0u32.to_le_bytes());
    tex_lump.extend_from_slice(&0u32.to_le_bytes());
    tex_lump.extend_from_slice(&0u32.to_le_bytes());
    for y in 0..th {
        for x in 0..tw {
            let color = if is_sky {
                if x < 128 {
                    if ((x * 3 + y) & 31) < 8 { 200 } else { 0 }
                } else {
                    120
                }
            } else {
                80 + (((x ^ y) & 7) as u8) * 10
            };
            tex_lump.push(color);
        }
    }
    lumps[2] = tex_lump;

    // LUMP 3: vertices (a large wall quad at X = 128, Y in [-96..96], Z in [-64..64])
    let verts: [[f32; 3]; 4] = [
        [128.0, -96.0, -64.0],
        [128.0, 96.0, -64.0],
        [128.0, 96.0, 64.0],
        [128.0, -96.0, 64.0],
    ];
    for v in &verts {
        lumps[3].extend_from_slice(&v[0].to_le_bytes());
        lumps[3].extend_from_slice(&v[1].to_le_bytes());
        lumps[3].extend_from_slice(&v[2].to_le_bytes());
    }

    // LUMP 4: visibility (RLE: leaf 1 sees bit 0 = leaf 1, bit 1 = 0)
    lumps[4] = vec![0x01, 0x02];

    // LUMP 5: nodes (node 0 splits on plane 1: front = leaf 1 (-2), back = leaf 2 (-3))
    lumps[5].extend_from_slice(&1u32.to_le_bytes()); // planenum
    lumps[5].extend_from_slice(&(-2i16).to_le_bytes());
    lumps[5].extend_from_slice(&(-3i16).to_le_bytes());
    for v in [-200i16, -200, -200, 200, 200, 200] {
        lumps[5].extend_from_slice(&v.to_le_bytes());
    }
    lumps[5].extend_from_slice(&0u16.to_le_bytes());
    lumps[5].extend_from_slice(&1u16.to_le_bytes());

    // LUMP 6: texinfo (s = Y, t = Z)
    let ti_s = [0.0f32, 1.0, 0.0, 0.0];
    let ti_t = [0.0f32, 0.0, 1.0, 0.0];
    for f in ti_s.iter().chain(ti_t.iter()) {
        lumps[6].extend_from_slice(&f.to_le_bytes());
    }
    lumps[6].extend_from_slice(&0i32.to_le_bytes()); // miptex 0
    let tflags: i32 = if is_sky || tex_name.starts_with('*') { 1 } else { 0 };
    lumps[6].extend_from_slice(&tflags.to_le_bytes());

    // LUMP 12: edges (edge 0 unused, edges 1..4 form quad)
    let edges: [[u16; 2]; 5] = [[0, 0], [0, 1], [1, 2], [2, 3], [3, 0]];
    for e in &edges {
        lumps[12].extend_from_slice(&e[0].to_le_bytes());
        lumps[12].extend_from_slice(&e[1].to_le_bytes());
    }

    // LUMP 13: surfedges
    for se in [1i32, 2, 3, 4] {
        lumps[13].extend_from_slice(&se.to_le_bytes());
    }

    // LUMP 7: faces (1 face)
    lumps[7].extend_from_slice(&0u16.to_le_bytes()); // planenum 0
    lumps[7].extend_from_slice(&0i16.to_le_bytes()); // side 0
    lumps[7].extend_from_slice(&0i32.to_le_bytes()); // firstedge
    lumps[7].extend_from_slice(&4i16.to_le_bytes()); // numedges
    lumps[7].extend_from_slice(&0i16.to_le_bytes()); // texinfo
    lumps[7].extend_from_slice(&[0u8, 255, 255, 255]); // style 0 only
    lumps[7].extend_from_slice(&0i32.to_le_bytes()); // lightofs 0

    // LUMP 8: lighting (17x17 samples of `light_val`)
    lumps[8] = vec![light_val; 17 * 17];

    // LUMP 9: clipnodes (1 clipnode: X >= 128 solid, else empty)
    lumps[9].extend_from_slice(&0u32.to_le_bytes()); // plane 0 (normal -X, dist -128 -> -x+128>=0 => x<=128)
    lumps[9].extend_from_slice(&(CONTENTS_EMPTY as i16).to_le_bytes());
    lumps[9].extend_from_slice(&(CONTENTS_SOLID as i16).to_le_bytes());

    // LUMP 10: leafs (leaf 0 solid, leaf 1 empty with face 0, leaf 2 empty with no faces)
    let push_leaf = |buf: &mut Vec<u8>, contents: i32, visofs: i32, firstms: u16, numms: u16| {
        buf.extend_from_slice(&contents.to_le_bytes());
        buf.extend_from_slice(&visofs.to_le_bytes());
        for v in [-200i16, -200, -200, 200, 200, 200] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf.extend_from_slice(&firstms.to_le_bytes());
        buf.extend_from_slice(&numms.to_le_bytes());
        buf.extend_from_slice(&[0u8; 4]);
    };
    push_leaf(&mut lumps[10], CONTENTS_SOLID, -1, 0, 0);
    push_leaf(&mut lumps[10], CONTENTS_EMPTY, 0, 0, 1);
    push_leaf(&mut lumps[10], CONTENTS_EMPTY, 1, 0, 0);

    // LUMP 11: marksurfaces
    lumps[11].extend_from_slice(&0u16.to_le_bytes());

    // LUMP 14: submodels (world submodel 0)
    for f in [-200.0f32, -200.0, -200.0, 200.0, 200.0, 200.0, 0.0, 0.0, 0.0] {
        lumps[14].extend_from_slice(&f.to_le_bytes());
    }
    for hn in [0i32, 0, 0, 0] {
        lumps[14].extend_from_slice(&hn.to_le_bytes());
    }
    lumps[14].extend_from_slice(&2i32.to_le_bytes()); // visleafs
    lumps[14].extend_from_slice(&0i32.to_le_bytes()); // firstface
    lumps[14].extend_from_slice(&1i32.to_le_bytes()); // numfaces

    // Assemble BSP header + lumps
    let mut out = Vec::new();
    out.extend_from_slice(&BSP_VERSION.to_le_bytes());
    let mut ofs = 4 + HEADER_LUMPS * 8;
    let mut headers = Vec::new();
    for l in &lumps {
        headers.push((ofs as u32, l.len() as u32));
        ofs += l.len();
    }
    for (o, len) in headers {
        out.extend_from_slice(&o.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
    }
    for l in &lumps {
        out.extend_from_slice(l);
    }
    out
}

pub fn build_synthetic_mdl() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"IDPO");
    out.extend_from_slice(&MDL_VERSION.to_le_bytes());
    for f in [1.0f32, 1.0, 1.0] {
        out.extend_from_slice(&f.to_le_bytes()); // scale
    }
    for f in [-16.0f32, -16.0, -16.0] {
        out.extend_from_slice(&f.to_le_bytes()); // scale_origin
    }
    out.extend_from_slice(&32.0f32.to_le_bytes()); // boundingradius
    for f in [0.0f32, 0.0, 0.0] {
        out.extend_from_slice(&f.to_le_bytes()); // eyeposition
    }
    out.extend_from_slice(&1i32.to_le_bytes()); // numskins
    out.extend_from_slice(&8i32.to_le_bytes()); // skinwidth
    out.extend_from_slice(&8i32.to_le_bytes()); // skinheight
    out.extend_from_slice(&3i32.to_le_bytes()); // numverts
    out.extend_from_slice(&1i32.to_le_bytes()); // numtris
    out.extend_from_slice(&1i32.to_le_bytes()); // numframes
    out.extend_from_slice(&0i32.to_le_bytes()); // synctype
    out.extend_from_slice(&0i32.to_le_bytes()); // flags
    out.extend_from_slice(&10.0f32.to_le_bytes()); // size

    // Skin 0 (single, 8x8 color 192)
    out.extend_from_slice(&0i32.to_le_bytes());
    out.resize(out.len() + 64, 192u8);

    // 3 stverts
    for (s, t) in [(0i32, 0i32), (7, 0), (4, 7)] {
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&s.to_le_bytes());
        out.extend_from_slice(&t.to_le_bytes());
    }

    // 1 triangle
    out.extend_from_slice(&1i32.to_le_bytes()); // facesfront
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&1i32.to_le_bytes());
    out.extend_from_slice(&2i32.to_le_bytes());

    // Frame 0 (single)
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&[0u8, 0, 0, 0]); // bboxmin
    out.extend_from_slice(&[32u8, 32, 32, 0]); // bboxmax
    let mut fname = [0u8; 16];
    fname[..5].copy_from_slice(b"stand");
    out.extend_from_slice(&fname);
    // 3 pose verts (triangle facing -X)
    out.extend_from_slice(&[16u8, 0, 0, 5]);
    out.extend_from_slice(&[16u8, 32, 0, 5]);
    out.extend_from_slice(&[16u8, 16, 32, 5]);
    out
}

pub fn build_synthetic_spr() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"IDSP");
    out.extend_from_slice(&SPRITE_VERSION.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes()); // type
    out.extend_from_slice(&16.0f32.to_le_bytes()); // radius
    out.extend_from_slice(&16i32.to_le_bytes()); // width
    out.extend_from_slice(&16i32.to_le_bytes()); // height
    out.extend_from_slice(&1i32.to_le_bytes()); // numframes
    out.extend_from_slice(&0.0f32.to_le_bytes()); // beamlength
    out.extend_from_slice(&0i32.to_le_bytes()); // synctype
    // Frame 0 (single)
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&(-8i32).to_le_bytes()); // origin x
    out.extend_from_slice(&8i32.to_le_bytes()); // origin y
    out.extend_from_slice(&16i32.to_le_bytes());
    out.extend_from_slice(&16i32.to_le_bytes());
    for y in 0..16 {
        for x in 0..16 {
            let c = if x == 0 || y == 0 { 255 } else { 240 };
            out.push(c);
        }
    }
    out
}

#[test]
fn bsp_v29_parse_pvs_and_lightmap_rendering() {
    let raw_bright = build_synthetic_bsp_room("wall01", 250);
    let raw_dark = build_synthetic_bsp_room("wall01", 40);
    let bsp_bright = BspModel::parse("maps/test.bsp", &raw_bright).ok().expect("parse bright bsp");
    let bsp_dark = BspModel::parse("maps/test.bsp", &raw_dark).ok().expect("parse dark bsp");

    assert_eq!(bsp_bright.point_in_leaf([0.0, 0.0, 0.0]), 1);
    assert_eq!(bsp_bright.point_in_leaf([-100.0, 0.0, 0.0]), 2);
    let pvs1 = bsp_bright.leaf_pvs(1);
    assert!(BspModel::pvs_leaf_visible(&pvs1, 1));
    assert!(!BspModel::pvs_leaf_visible(&pvs1, 2));

    let mut styles = LightStyleTable::new();
    styles.animate(0.0);

    let mut vid_bright = Video::new(1);
    vid_bright.clear(0);
    vid_bright.clear_zbuf();
    let cam = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 200, 0.0, false);
    let mut stats = RenderStats::zero();
    render_bsp_world(&mut vid_bright, &cam, &bsp_bright, &styles, &[], &mut stats);
    assert_eq!(stats.bsp_faces_drawn, 1);

    let mut vid_dark = Video::new(1);
    vid_dark.clear(0);
    vid_dark.clear_zbuf();
    let mut stats_dark = RenderStats::zero();
    render_bsp_world(&mut vid_dark, &cam, &bsp_dark, &styles, &[], &mut stats_dark);

    let center_idx = 100 * 320 + 160;
    assert!(vid_bright.frame[center_idx] > vid_dark.frame[center_idx]);

    // Dynamic light brightens the dark wall.
    let mut vid_dlight = Video::new(1);
    vid_dlight.clear(0);
    vid_dlight.clear_zbuf();
    let dl = [DLight {
        origin: [120.0, 0.0, 0.0],
        radius: 200.0,
        die: 10.0,
    }];
    let mut stats_dl = RenderStats::zero();
    render_bsp_world(&mut vid_dlight, &cam, &bsp_dark, &styles, &dl, &mut stats_dl);
    assert!(vid_dlight.frame[center_idx] > vid_dark.frame[center_idx]);
}

#[test]
fn bsp_sky_and_water_warp_animate_over_time() {
    let raw_sky = build_synthetic_bsp_room("sky1", 255);
    let bsp_sky = BspModel::parse("maps/sky.bsp", &raw_sky).ok().expect("parse sky bsp");
    let styles = LightStyleTable::new();

    let mut v0 = Video::new(1);
    v0.clear(0);
    v0.clear_zbuf();
    let cam0 = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 200, 0.0, false);
    let mut s0 = RenderStats::zero();
    render_bsp_world(&mut v0, &cam0, &bsp_sky, &styles, &[], &mut s0);

    let mut v1 = Video::new(1);
    v1.clear(0);
    v1.clear_zbuf();
    let cam1 = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 320, 200, 0.37, false);
    let mut s1 = RenderStats::zero();
    render_bsp_world(&mut v1, &cam1, &bsp_sky, &styles, &[], &mut s1);
    assert_ne!(crate::qmath::fnv1a_32(&v0.frame), crate::qmath::fnv1a_32(&v1.frame));

    let raw_water = build_synthetic_bsp_room("*water1", 255);
    let bsp_water = BspModel::parse("maps/water.bsp", &raw_water).ok().expect("parse water bsp");
    let mut w0 = Video::new(1);
    w0.clear(0);
    w0.clear_zbuf();
    render_bsp_world(&mut w0, &cam0, &bsp_water, &styles, &[], &mut s0);
    let mut w1 = Video::new(1);
    w1.clear(0);
    w1.clear_zbuf();
    render_bsp_world(&mut w1, &cam1, &bsp_water, &styles, &[], &mut s1);
    assert_ne!(crate::qmath::fnv1a_32(&w0.frame), crate::qmath::fnv1a_32(&w1.frame));
}

#[test]
fn mdl_spr_and_particles_render_with_zbuffer_occlusion() {
    let mdl = MdlModel::parse("progs/test.mdl", &build_synthetic_mdl())
        .ok()
        .expect("parse mdl");
    let spr = SprModel::parse("progs/test.spr", &build_synthetic_spr())
        .ok()
        .expect("parse spr");

    let mut vid = Video::new(2);
    vid.clear(0);
    vid.clear_zbuf();
    let cam = CameraView::build([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 90.0, 640, 400, 0.0, false);
    let mut stats = RenderStats::zero();

    // Place MDL at x=64 and SPR behind it at x=120, then SPR in front at x=32.
    render_mdl_entity(&mut vid, &cam, &mdl, [64.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0, 0, 0.8, &mut stats);
    assert_eq!(stats.mdl_tris_drawn, 1);
    let center = 200 * 640 + 320;
    let mdl_color = vid.frame[center];
    assert!(mdl_color > 0);

    // Behind MDL: Z-buffer occludes it at center.
    render_spr_entity(&mut vid, &cam, &spr, [120.0, 0.0, 0.0], 0, &mut stats);
    assert_eq!(vid.frame[center], mdl_color);

    // In front of MDL: overwrites center with sprite color 240.
    render_spr_entity(&mut vid, &cam, &spr, [32.0, 0.0, 0.0], 0, &mut stats);
    assert_eq!(vid.frame[center], 240);

    let parts = [Particle {
        origin: [20.0, 0.0, 0.0],
        velocity: [0.0, 0.0, 0.0],
        color: 251,
        die: 1.0,
        ramp: 0.0,
    }];
    render_particles(&mut vid, &cam, &parts, &mut stats);
    assert_eq!(stats.particles_drawn, 1);
    assert_eq!(vid.frame[center], 251);
}
