// Quake 1x-4x software 3D renderer:
// - Front-to-back BSP v29 PVS/frustum traversal, animated +0..+9 textures
// - Pre-baked per-face lightmaps combining 4 animated lightstyles + projected dynamic lights
// - Exact scanline edge-walking rasterizer with authentic Quake 16-pixel affine span subdivision
// - Power-of-two bitmask texture wrapping & 256-entry LUT sinusoidal water/lava warp (`*`)
// - Dual-layer scrolling sky (`sky*`), Alias MDL Gouraud triangles (`ANORMS`), SPR & particles

use crate::bsp::{BspFace, BspMipTex, BspModel, TEX_SPECIAL};
use crate::mdl::{MdlModel, ANORMS};
use crate::qmath::{
    angle_vectors, clamp_f32, clamp_i32, vec3_add, vec3_dot, vec3_sub, wrap_mod_i32, DEG2RAD,
};
use crate::spr::SprModel;
use crate::video::{Video, TRANSPARENT_COLOR};

pub const MAX_LIGHTSTYLES: usize = 64;
const NEAR_CLIP_Z: f32 = 4.0;
const MAX_POLY_VERTS: usize = 32;
const SPAN_STEP: i32 = 16;
const MAX_LM_DIM: usize = 32;
const MAX_LM_CELLS: usize = MAX_LM_DIM * MAX_LM_DIM;

// Precomputed 256-entry turbulence sine table: 8.0 * sin(i * 2*pi / 256) (WinQuake d_scan.c).
const TURB_SIN: [f32; 256] = [
    0.0000, 0.1963, 0.3925, 0.5885, 0.7841, 0.9793, 1.1738, 1.3677,
    1.5607, 1.7528, 1.9438, 2.1337, 2.3223, 2.5095, 2.6951, 2.8792,
    3.0615, 3.2419, 3.4204, 3.5969, 3.7712, 3.9432, 4.1128, 4.2800,
    4.4446, 4.6065, 4.7656, 4.9219, 5.0751, 5.2254, 5.3725, 5.5163,
    5.6569, 5.7940, 5.9276, 6.0577, 6.1841, 6.3068, 6.4257, 6.5407,
    6.6518, 6.7588, 6.8618, 6.9607, 7.0554, 7.1458, 7.2319, 7.3137,
    7.3910, 7.4639, 7.5324, 7.5962, 7.6555, 7.7102, 7.7603, 7.8056,
    7.8463, 7.8822, 7.9134, 7.9398, 7.9615, 7.9783, 7.9904, 7.9976,
    8.0000, 7.9976, 7.9904, 7.9783, 7.9615, 7.9398, 7.9134, 7.8822,
    7.8463, 7.8056, 7.7603, 7.7102, 7.6555, 7.5962, 7.5324, 7.4639,
    7.3910, 7.3137, 7.2319, 7.1458, 7.0554, 6.9607, 6.8618, 6.7588,
    6.6518, 6.5407, 6.4257, 6.3068, 6.1841, 6.0577, 5.9276, 5.7940,
    5.6569, 5.5163, 5.3725, 5.2254, 5.0751, 4.9219, 4.7656, 4.6065,
    4.4446, 4.2800, 4.1128, 3.9432, 3.7712, 3.5969, 3.4204, 3.2419,
    3.0615, 2.8792, 2.6951, 2.5095, 2.3223, 2.1337, 1.9438, 1.7528,
    1.5607, 1.3677, 1.1738, 0.9793, 0.7841, 0.5885, 0.3925, 0.1963,
    0.0000, -0.1963, -0.3925, -0.5885, -0.7841, -0.9793, -1.1738, -1.3677,
    -1.5607, -1.7528, -1.9438, -2.1337, -2.3223, -2.5095, -2.6951, -2.8792,
    -3.0615, -3.2419, -3.4204, -3.5969, -3.7712, -3.9432, -4.1128, -4.2800,
    -4.4446, -4.6065, -4.7656, -4.9219, -5.0751, -5.2254, -5.3725, -5.5163,
    -5.6569, -5.7940, -5.9276, -6.0577, -6.1841, -6.3068, -6.4257, -6.5407,
    -6.6518, -6.7588, -6.8618, -6.9607, -7.0554, -7.1458, -7.2319, -7.3137,
    -7.3910, -7.4639, -7.5324, -7.5962, -7.6555, -7.7102, -7.7603, -7.8056,
    -7.8463, -7.8822, -7.9134, -7.9398, -7.9615, -7.9783, -7.9904, -7.9976,
    -8.0000, -7.9976, -7.9904, -7.9783, -7.9615, -7.9398, -7.9134, -7.8822,
    -7.8463, -7.8056, -7.7603, -7.7102, -7.6555, -7.5962, -7.5324, -7.4639,
    -7.3910, -7.3137, -7.2319, -7.1458, -7.0554, -6.9607, -6.8618, -6.7588,
    -6.6518, -6.5407, -6.4257, -6.3068, -6.1841, -6.0577, -5.9276, -5.7940,
    -5.6569, -5.5163, -5.3725, -5.2254, -5.0751, -4.9219, -4.7656, -4.6065,
    -4.4446, -4.2800, -4.1128, -3.9432, -3.7712, -3.5969, -3.4204, -3.2419,
    -3.0615, -2.8792, -2.6951, -2.5095, -2.3223, -2.1337, -1.9438, -1.7528,
    -1.5607, -1.3677, -1.1738, -0.9793, -0.7841, -0.5885, -0.3925, -0.1963,
];

pub struct DLight {
    pub origin: [f32; 3],
    pub radius: f32,
    pub die: f32,
}

pub struct Particle {
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub color: u8,
    pub die: f32,
    pub ramp: f32,
}

pub struct CameraView {
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub forward: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub fov_x: f32,
    pub proj_x: f32,
    pub proj_y: f32,
    pub cx: f32,
    pub cy: f32,
    pub view_h: usize,
    pub time: f32,
    pub fullbright: bool,
}

impl CameraView {
    pub fn build(
        origin: [f32; 3],
        angles: [f32; 3],
        fov_x: f32,
        width: usize,
        view_h: usize,
        time: f32,
        fullbright: bool,
    ) -> CameraView {
        let (forward, right, up) = angle_vectors(angles);
        let clamped_fov = if fov_x < 40.0 {
            40.0
        } else if fov_x > 140.0 {
            140.0
        } else {
            fov_x
        };
        let half_rad = (clamped_fov * 0.5) * DEG2RAD;
        let tan_half = half_rad.tan().max(0.1);
        let w = width as f32;
        let h = view_h as f32;
        let proj_x = (w * 0.5) / tan_half;
        // Quake uses 4:3 visual aspect on 320x200 (pixel aspect 1.2x).
        let proj_y = proj_x * 1.2 * (h / (w * 0.625)).max(0.25);
        CameraView {
            origin: origin,
            angles: angles,
            forward: forward,
            right: right,
            up: up,
            fov_x: clamped_fov,
            proj_x: proj_x,
            proj_y: proj_y,
            cx: w * 0.5,
            cy: h * 0.5,
            view_h: view_h,
            time: time,
            fullbright: fullbright,
        }
    }

    pub fn world_to_cam(&self, p: [f32; 3]) -> [f32; 3] {
        let d = vec3_sub(p, self.origin);
        [
            vec3_dot(d, self.right),
            vec3_dot(d, self.up),
            vec3_dot(d, self.forward),
        ]
    }
}

pub struct LightStyleTable {
    pub values: [i32; MAX_LIGHTSTYLES],
    pub patterns: Vec<String>,
}

impl LightStyleTable {
    pub fn new() -> LightStyleTable {
        let mut patterns: Vec<String> = Vec::new();
        let mut i: usize = 0;
        while i < MAX_LIGHTSTYLES {
            patterns.push(String::from("m"));
            i = i + 1;
        }
        LightStyleTable {
            values: [264; MAX_LIGHTSTYLES],
            patterns: patterns,
        }
    }

    pub fn set_style(&mut self, idx: usize, pattern: &str) {
        if idx < self.patterns.len() {
            self.patterns[idx] = String::from(pattern);
        }
    }

    pub fn animate(&mut self, time: f32) {
        let frame_idx = (time * 10.0) as usize;
        let mut j: usize = 0;
        while j < MAX_LIGHTSTYLES {
            let pat = self.patterns[j].as_bytes();
            if pat.is_empty() {
                self.values[j] = 256;
            } else {
                let ch = pat[frame_idx % pat.len()];
                let delta = if ch >= b'a' { (ch - b'a') as i32 } else { 12 };
                self.values[j] = delta * 22;
            }
            j = j + 1;
        }
    }
}

struct BakedLightmap {
    levels: [u8; MAX_LM_CELLS],
    w: usize,
    h: usize,
    w_max: f32,
    h_max: f32,
    texmin_s: f32,
    texmin_t: f32,
    uniform: bool,
    uniform_lvl: usize,
}

impl BakedLightmap {
    fn uniform_level(lvl: usize) -> BakedLightmap {
        let clamped = if lvl > 63 { 63 } else { lvl };
        BakedLightmap {
            levels: [clamped as u8; MAX_LM_CELLS],
            w: 1,
            h: 1,
            w_max: 0.0,
            h_max: 0.0,
            texmin_s: 0.0,
            texmin_t: 0.0,
            uniform: true,
            uniform_lvl: clamped,
        }
    }
}

// Pre-bake a BSP face's lightmap once per face (WinQuake r_light.c R_BuildLightMap + R_AddDynamicLights),
// combining all 4 animated lightstyles and any intersecting dynamic lights onto the 16-texel grid.
fn bake_face_lightmap(
    bsp: &BspModel,
    face: &BspFace,
    model_offset: [f32; 3],
    styles: &LightStyleTable,
    dlights: &[DLight],
    fullbright: bool,
) -> BakedLightmap {
    if fullbright {
        return BakedLightmap::uniform_level(0);
    }

    let lm_w = if face.light_w == 0 {
        1
    } else if face.light_w > MAX_LM_DIM {
        MAX_LM_DIM
    } else {
        face.light_w
    };
    let lm_h = if face.light_h == 0 {
        1
    } else if face.light_h > MAX_LM_DIM {
        MAX_LM_DIM
    } else {
        face.light_h
    };
    let cells = lm_w * lm_h;
    let plane = &bsp.planes[face.planenum];

    // Quick reject: see if any dynamic light touches this face's plane.
    let mut any_dlight = false;
    let mut di: usize = 0;
    while di < dlights.len() {
        let dl = &dlights[di];
        if dl.radius > 0.0 {
            let rel = vec3_sub(dl.origin, model_offset);
            let pdist = plane.dot_point(rel).abs();
            if pdist < dl.radius {
                any_dlight = true;
                break;
            }
        }
        di = di + 1;
    }

    if (face.lightofs < 0 || bsp.lighting.is_empty()) && !any_dlight {
        return BakedLightmap::uniform_level(23);
    }

    let mut accum = [0.0f32; MAX_LM_CELLS];
    if face.lightofs >= 0 && !bsp.lighting.is_empty() {
        let src_w = face.light_w.max(1);
        let src_map_size = src_w * face.light_h.max(1);
        let mut m: usize = 0;
        while m < 4 {
            let st = face.styles[m];
            if st == 255 {
                break;
            }
            let base = (face.lightofs as usize) + m * src_map_size;
            if base + src_map_size <= bsp.lighting.len() {
                let scale = if (st as usize) < MAX_LIGHTSTYLES {
                    (styles.values[st as usize] as f32) / 256.0
                } else {
                    1.0
                };
                let mut ty: usize = 0;
                while ty < lm_h {
                    let dst_row = ty * lm_w;
                    let src_row = base + ty * src_w;
                    let mut tx: usize = 0;
                    while tx < lm_w {
                        accum[dst_row + tx] =
                            accum[dst_row + tx] + (bsp.lighting[src_row + tx] as f32) * scale;
                        tx = tx + 1;
                    }
                    ty = ty + 1;
                }
            }
            m = m + 1;
        }
    } else {
        let mut idx: usize = 0;
        while idx < cells {
            accum[idx] = 160.0;
            idx = idx + 1;
        }
    }

    // Fold intersecting dynamic lights onto the face's 16-texel lightmap grid.
    if any_dlight {
        let ti = &bsp.texinfos[face.texinfo];
        let mut dl_i: usize = 0;
        while dl_i < dlights.len() {
            let dl = &dlights[dl_i];
            if dl.radius > 0.0 {
                let rel = vec3_sub(dl.origin, model_offset);
                let signed_dist = plane.dot_point(rel);
                let rad = dl.radius - signed_dist.abs();
                if rad > 0.0 {
                    let impact = [
                        rel[0] - plane.normal[0] * signed_dist,
                        rel[1] - plane.normal[1] * signed_dist,
                        rel[2] - plane.normal[2] * signed_dist,
                    ];
                    let local_s = impact[0] * ti.vecs[0][0]
                        + impact[1] * ti.vecs[0][1]
                        + impact[2] * ti.vecs[0][2]
                        + ti.vecs[0][3]
                        - (face.texturemins[0] as f32);
                    let local_t = impact[0] * ti.vecs[1][0]
                        + impact[1] * ti.vecs[1][1]
                        + impact[2] * ti.vecs[1][2]
                        + ti.vecs[1][3]
                        - (face.texturemins[1] as f32);
                    let rad_sq = rad * rad;
                    let mut ty: usize = 0;
                    while ty < lm_h {
                        let dt = ((ty * 16) as f32) - local_t;
                        let dt_sq = dt * dt;
                        if dt_sq < rad_sq {
                            let row = ty * lm_w;
                            let mut tx: usize = 0;
                            while tx < lm_w {
                                let ds = ((tx * 16) as f32) - local_s;
                                let d_sq = ds * ds + dt_sq;
                                if d_sq < rad_sq {
                                    accum[row + tx] = accum[row + tx] + (rad - d_sq.sqrt());
                                }
                                tx = tx + 1;
                            }
                        }
                        ty = ty + 1;
                    }
                }
            }
            dl_i = dl_i + 1;
        }
    }

    let mut out = BakedLightmap {
        levels: [0u8; MAX_LM_CELLS],
        w: lm_w,
        h: lm_h,
        w_max: (lm_w.saturating_sub(1)) as f32,
        h_max: (lm_h.saturating_sub(1)) as f32,
        texmin_s: face.texturemins[0] as f32,
        texmin_t: face.texturemins[1] as f32,
        uniform: false,
        uniform_lvl: 0,
    };

    let mut min_lvl: u8 = 63;
    let mut max_lvl: u8 = 0;
    let mut idx: usize = 0;
    while idx < cells {
        let norm = clamp_f32(accum[idx] * (1.0 / 255.0), 0.0, 1.0);
        let raw_lvl = ((1.0 - norm) * 63.0) as u8;
        let lvl = if raw_lvl > 63 { 63 } else { raw_lvl };
        out.levels[idx] = lvl;
        if lvl < min_lvl {
            min_lvl = lvl;
        }
        if lvl > max_lvl {
            max_lvl = lvl;
        }
        idx = idx + 1;
    }

    if min_lvl == max_lvl {
        out.uniform = true;
        out.uniform_lvl = min_lvl as usize;
    }
    out
}

fn sample_baked_lightmap(lm: &BakedLightmap, u: f32, v: f32) -> usize {
    if lm.uniform {
        return lm.uniform_lvl;
    }
    let ls = clamp_f32((u - lm.texmin_s) * 0.0625, 0.0, lm.w_max);
    let lt = clamp_f32((v - lm.texmin_t) * 0.0625, 0.0, lm.h_max);
    let s0 = ls as usize;
    let t0 = lt as usize;
    let s1 = if s0 + 1 < lm.w { s0 + 1 } else { s0 };
    let t1 = if t0 + 1 < lm.h { t0 + 1 } else { t0 };
    let frac_s = ls - (s0 as f32);
    let frac_t = lt - (t0 as f32);
    let r0 = t0 * lm.w;
    let r1 = t1 * lm.w;
    let c00 = lm.levels[r0 + s0] as f32;
    let c10 = lm.levels[r0 + s1] as f32;
    let c01 = lm.levels[r1 + s0] as f32;
    let c11 = lm.levels[r1 + s1] as f32;
    let top_v = c00 + (c10 - c00) * frac_s;
    let bot_v = c01 + (c11 - c01) * frac_s;
    let res = (top_v + (bot_v - top_v) * frac_t) as usize;
    if res > 63 { 63 } else { res }
}

struct ClipVert {
    cam: [f32; 3],
    u: f32,
    v: f32,
    light: f32,
    world: [f32; 3],
}

impl ClipVert {
    fn zero() -> ClipVert {
        ClipVert {
            cam: [0.0, 0.0, 0.0],
            u: 0.0,
            v: 0.0,
            light: 0.0,
            world: [0.0, 0.0, 0.0],
        }
    }
}

struct ScreenVert {
    sx: f32,
    sy: f32,
    inv_z: f32,
    u_over_z: f32,
    v_over_z: f32,
    l_over_z: f32,
    wx_over_z: f32,
    wy_over_z: f32,
    wz_over_z: f32,
}

impl ScreenVert {
    fn zero() -> ScreenVert {
        ScreenVert {
            sx: 0.0,
            sy: 0.0,
            inv_z: 0.0,
            u_over_z: 0.0,
            v_over_z: 0.0,
            l_over_z: 0.0,
            wx_over_z: 0.0,
            wy_over_z: 0.0,
            wz_over_z: 0.0,
        }
    }
}

fn lerp_clip_vert(a: &ClipVert, b: &ClipVert, t: f32) -> ClipVert {
    ClipVert {
        cam: [
            a.cam[0] + (b.cam[0] - a.cam[0]) * t,
            a.cam[1] + (b.cam[1] - a.cam[1]) * t,
            a.cam[2] + (b.cam[2] - a.cam[2]) * t,
        ],
        u: a.u + (b.u - a.u) * t,
        v: a.v + (b.v - a.v) * t,
        light: a.light + (b.light - a.light) * t,
        world: [
            a.world[0] + (b.world[0] - a.world[0]) * t,
            a.world[1] + (b.world[1] - a.world[1]) * t,
            a.world[2] + (b.world[2] - a.world[2]) * t,
        ],
    }
}

fn lerp_screen_vert(a: &ScreenVert, b: &ScreenVert, t: f32) -> ScreenVert {
    ScreenVert {
        sx: a.sx + (b.sx - a.sx) * t,
        sy: a.sy + (b.sy - a.sy) * t,
        inv_z: a.inv_z + (b.inv_z - a.inv_z) * t,
        u_over_z: a.u_over_z + (b.u_over_z - a.u_over_z) * t,
        v_over_z: a.v_over_z + (b.v_over_z - a.v_over_z) * t,
        l_over_z: a.l_over_z + (b.l_over_z - a.l_over_z) * t,
        wx_over_z: a.wx_over_z + (b.wx_over_z - a.wx_over_z) * t,
        wy_over_z: a.wy_over_z + (b.wy_over_z - a.wy_over_z) * t,
        wz_over_z: a.wz_over_z + (b.wz_over_z - a.wz_over_z) * t,
    }
}

fn clip_poly_near(
    src: &[ClipVert],
    src_len: usize,
    dst: &mut [ClipVert; MAX_POLY_VERTS],
) -> usize {
    if src_len < 3 {
        return 0;
    }
    let mut out_len: usize = 0;
    let mut i: usize = 0;
    while i < src_len {
        let cur = &src[i];
        let nxt = &src[(i + 1) % src_len];
        let cur_in = cur.cam[2] >= NEAR_CLIP_Z;
        let nxt_in = nxt.cam[2] >= NEAR_CLIP_Z;
        if cur_in {
            if out_len < MAX_POLY_VERTS {
                dst[out_len] = ClipVert {
                    cam: cur.cam,
                    u: cur.u,
                    v: cur.v,
                    light: cur.light,
                    world: cur.world,
                };
                out_len = out_len + 1;
            }
        }
        if cur_in != nxt_in {
            let denom = nxt.cam[2] - cur.cam[2];
            if denom.abs() > 0.00001 && out_len < MAX_POLY_VERTS {
                let t = (NEAR_CLIP_Z - cur.cam[2]) / denom;
                dst[out_len] = lerp_clip_vert(cur, nxt, t);
                out_len = out_len + 1;
            }
        }
        i = i + 1;
    }
    out_len
}

fn project_vert(cv: &ClipVert, cam: &CameraView) -> ScreenVert {
    let inv_z = 1.0 / cv.cam[2];
    let sx = cam.cx + cv.cam[0] * inv_z * cam.proj_x;
    let sy = cam.cy - cv.cam[1] * inv_z * cam.proj_y;
    ScreenVert {
        sx: sx,
        sy: sy,
        inv_z: inv_z,
        u_over_z: cv.u * inv_z,
        v_over_z: cv.v * inv_z,
        l_over_z: cv.light * inv_z,
        wx_over_z: cv.world[0] * inv_z,
        wy_over_z: cv.world[1] * inv_z,
        wz_over_z: cv.world[2] * inv_z,
    }
}

pub struct RenderStats {
    pub bsp_faces_drawn: u32,
    pub mdl_tris_drawn: u32,
    pub sprites_drawn: u32,
    pub particles_drawn: u32,
}

impl RenderStats {
    pub fn zero() -> RenderStats {
        RenderStats {
            bsp_faces_drawn: 0,
            mdl_tris_drawn: 0,
            sprites_drawn: 0,
            particles_drawn: 0,
        }
    }
}

fn sample_sky_texel(tex: &BspMipTex, cam_org: [f32; 3], world_pos: [f32; 3], time: f32) -> u8 {
    if tex.pixels.is_empty() || tex.width < 256 || tex.height < 128 {
        return 32;
    }
    let mut dx = world_pos[0] - cam_org[0];
    let mut dy = world_pos[1] - cam_org[1];
    let dz = (world_pos[2] - cam_org[2]) * 3.0;
    let len = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
    let scale = (6.0 * 63.0) / len;
    dx = dx * scale;
    dy = dy * scale;

    // Front layer (left 128x128) scrolls at 16 px/sec, back layer (right 128x128) at 8 px/sec.
    let s_front = ((dx + time * 16.0).floor() as i32 as usize) & 127;
    let t_front = ((dy + time * 16.0).floor() as i32 as usize) & 127;
    let front_pix = tex.pixels[t_front * (tex.width as usize) + s_front];
    if front_pix != 0 {
        return front_pix;
    }
    let s_back = ((dx + time * 8.0).floor() as i32 as usize) & 127;
    let t_back = ((dy + time * 8.0).floor() as i32 as usize) & 127;
    tex.pixels[t_back * (tex.width as usize) + 128 + s_back]
}

fn draw_bsp_span(
    video: &mut Video,
    cam: &CameraView,
    tex: &BspMipTex,
    lm: &BakedLightmap,
    is_sky: bool,
    is_special: bool,
    y: i32,
    left: &ScreenVert,
    right: &ScreenVert,
) {
    let (l, r) = if left.sx <= right.sx {
        (left, right)
    } else {
        (right, left)
    };
    let dx = r.sx - l.sx;
    if dx < 0.0001 {
        return;
    }
    let w = video.width as i32;
    let x0 = clamp_i32((l.sx - 0.5).ceil() as i32, 0, w);
    let x1 = clamp_i32((r.sx - 0.5).ceil() as i32, 0, w);
    if x0 >= x1 {
        return;
    }

    let row_ofs = (y as usize) * video.width;
    let inv_dx = 1.0 / dx;
    let d_iz = (r.inv_z - l.inv_z) * inv_dx;
    let prestep = ((x0 as f32) + 0.5) - l.sx;
    let mut cur_iz = l.inv_z + d_iz * prestep;

    if is_sky {
        let d_wx = (r.wx_over_z - l.wx_over_z) * inv_dx;
        let d_wy = (r.wy_over_z - l.wy_over_z) * inv_dx;
        let d_wz = (r.wz_over_z - l.wz_over_z) * inv_dx;
        let mut cur_wx = l.wx_over_z + d_wx * prestep;
        let mut cur_wy = l.wy_over_z + d_wy * prestep;
        let mut cur_wz = l.wz_over_z + d_wz * prestep;
        let mut z0 = if cur_iz > 0.000001 { 1.0 / cur_iz } else { 1.0 };
        let mut wx0 = cur_wx * z0;
        let mut wy0 = cur_wy * z0;
        let mut wz0 = cur_wz * z0;
        let mut x = x0;
        while x < x1 {
            let rem = x1 - x;
            let step_n = if rem > SPAN_STEP { SPAN_STEP } else { rem };
            let step_f = step_n as f32;
            let end_iz = cur_iz + d_iz * step_f;
            let end_wx = cur_wx + d_wx * step_f;
            let end_wy = cur_wy + d_wy * step_f;
            let end_wz = cur_wz + d_wz * step_f;
            let z1 = if end_iz > 0.000001 { 1.0 / end_iz } else { z0 };
            let wx1 = end_wx * z1;
            let wy1 = end_wy * z1;
            let wz1 = end_wz * z1;
            let inv_step = 1.0 / step_f;
            let dwx = (wx1 - wx0) * inv_step;
            let dwy = (wy1 - wy0) * inv_step;
            let dwz = (wz1 - wz0) * inv_step;
            let mut iz = cur_iz;
            let mut wx = wx0;
            let mut wy = wy0;
            let mut wz = wz0;
            let mut k: i32 = 0;
            while k < step_n {
                let idx = row_ofs + ((x + k) as usize);
                if iz > video.zbuf[idx] {
                    video.zbuf[idx] = iz;
                    video.frame[idx] = sample_sky_texel(tex, cam.origin, [wx, wy, wz], cam.time);
                }
                iz = iz + d_iz;
                wx = wx + dwx;
                wy = wy + dwy;
                wz = wz + dwz;
                k = k + 1;
            }
            cur_iz = end_iz;
            cur_wx = end_wx;
            cur_wy = end_wy;
            cur_wz = end_wz;
            z0 = z1;
            wx0 = wx1;
            wy0 = wy1;
            wz0 = wz1;
            x = x + step_n;
        }
        return;
    }

    if tex.pixels.is_empty() || tex.width == 0 || tex.height == 0 {
        return;
    }

    let tex_pixels = &tex.pixels;
    let tex_w = tex.width as usize;
    let tex_wi = tex.width as i32;
    let tex_hi = tex.height as i32;
    let w_mask = tex.w_mask;
    let h_mask = tex.h_mask;
    let is_pot = tex.is_pot;
    let is_turb = tex.is_turb;
    let has_cmap = video.colormap.len() >= 16384;
    let turb_phase = (cam.time * 65.19) as i32;

    let d_uz = (r.u_over_z - l.u_over_z) * inv_dx;
    let d_vz = (r.v_over_z - l.v_over_z) * inv_dx;
    let mut cur_uz = l.u_over_z + d_uz * prestep;
    let mut cur_vz = l.v_over_z + d_vz * prestep;
    let mut z0 = if cur_iz > 0.000001 { 1.0 / cur_iz } else { 1.0 };
    let mut u0 = cur_uz * z0;
    let mut v0 = cur_vz * z0;

    let mut x = x0;
    while x < x1 {
        let rem = x1 - x;
        let step_n = if rem > SPAN_STEP { SPAN_STEP } else { rem };
        let step_f = step_n as f32;
        let end_iz = cur_iz + d_iz * step_f;
        let end_uz = cur_uz + d_uz * step_f;
        let end_vz = cur_vz + d_vz * step_f;
        let z1 = if end_iz > 0.000001 { 1.0 / end_iz } else { z0 };
        let u1 = end_uz * z1;
        let v1 = end_vz * z1;
        let inv_step = 1.0 / step_f;
        let du = (u1 - u0) * inv_step;
        let dv = (v1 - v0) * inv_step;

        let mut iz = cur_iz;
        let mut u = u0;
        let mut v = v0;

        if is_turb {
            let mut k: i32 = 0;
            while k < step_n {
                let idx = row_ofs + ((x + k) as usize);
                if iz > video.zbuf[idx] {
                    video.zbuf[idx] = iz;
                    let ui = u.floor() as i32;
                    let vi = v.floor() as i32;
                    let wu = u + TURB_SIN[((vi * 2 + turb_phase) as usize) & 255];
                    let wv = v + TURB_SIN[((ui * 2 + turb_phase) as usize) & 255];
                    let iu = if is_pot {
                        (wu.floor() as i32 as usize) & w_mask
                    } else {
                        wrap_mod_i32(wu.floor() as i32, tex_wi) as usize
                    };
                    let iv = if is_pot {
                        (wv.floor() as i32 as usize) & h_mask
                    } else {
                        wrap_mod_i32(wv.floor() as i32, tex_hi) as usize
                    };
                    video.frame[idx] = tex_pixels[iv * tex_w + iu];
                }
                iz = iz + d_iz;
                u = u + du;
                v = v + dv;
                k = k + 1;
            }
        } else if is_special {
            let mut k: i32 = 0;
            while k < step_n {
                let idx = row_ofs + ((x + k) as usize);
                if iz > video.zbuf[idx] {
                    video.zbuf[idx] = iz;
                    let iu = if is_pot {
                        (u.floor() as i32 as usize) & w_mask
                    } else {
                        wrap_mod_i32(u.floor() as i32, tex_wi) as usize
                    };
                    let iv = if is_pot {
                        (v.floor() as i32 as usize) & h_mask
                    } else {
                        wrap_mod_i32(v.floor() as i32, tex_hi) as usize
                    };
                    video.frame[idx] = tex_pixels[iv * tex_w + iu];
                }
                iz = iz + d_iz;
                u = u + du;
                v = v + dv;
                k = k + 1;
            }
        } else if lm.uniform && is_pot && has_cmap {
            let cmap_base = lm.uniform_lvl << 8;
            let mut k: i32 = 0;
            while k < step_n {
                let idx = row_ofs + ((x + k) as usize);
                if iz > video.zbuf[idx] {
                    video.zbuf[idx] = iz;
                    let iu = (u.floor() as i32 as usize) & w_mask;
                    let iv = (v.floor() as i32 as usize) & h_mask;
                    let texel = tex_pixels[iv * tex_w + iu] as usize;
                    video.frame[idx] = video.colormap[cmap_base + texel];
                }
                iz = iz + d_iz;
                u = u + du;
                v = v + dv;
                k = k + 1;
            }
        } else if is_pot && has_cmap {
            let mut k: i32 = 0;
            while k < step_n {
                let idx = row_ofs + ((x + k) as usize);
                if iz > video.zbuf[idx] {
                    video.zbuf[idx] = iz;
                    let iu = (u.floor() as i32 as usize) & w_mask;
                    let iv = (v.floor() as i32 as usize) & h_mask;
                    let texel = tex_pixels[iv * tex_w + iu] as usize;
                    let lvl = sample_baked_lightmap(lm, u, v);
                    video.frame[idx] = video.colormap[(lvl << 8) + texel];
                }
                iz = iz + d_iz;
                u = u + du;
                v = v + dv;
                k = k + 1;
            }
        } else {
            let mut k: i32 = 0;
            while k < step_n {
                let idx = row_ofs + ((x + k) as usize);
                if iz > video.zbuf[idx] {
                    video.zbuf[idx] = iz;
                    let iu = if is_pot {
                        (u.floor() as i32 as usize) & w_mask
                    } else {
                        wrap_mod_i32(u.floor() as i32, tex_wi) as usize
                    };
                    let iv = if is_pot {
                        (v.floor() as i32 as usize) & h_mask
                    } else {
                        wrap_mod_i32(v.floor() as i32, tex_hi) as usize
                    };
                    let texel = tex_pixels[iv * tex_w + iu];
                    let lvl = sample_baked_lightmap(lm, u, v);
                    video.frame[idx] = video.shade_color(texel, lvl);
                }
                iz = iz + d_iz;
                u = u + du;
                v = v + dv;
                k = k + 1;
            }
        }

        cur_iz = end_iz;
        cur_uz = end_uz;
        cur_vz = end_vz;
        z0 = z1;
        u0 = u1;
        v0 = v1;
        x = x + step_n;
    }
}

fn rasterize_bsp_triangle(
    video: &mut Video,
    cam: &CameraView,
    tex: &BspMipTex,
    lm: &BakedLightmap,
    is_sky: bool,
    is_special: bool,
    v0: &ScreenVert,
    v1: &ScreenVert,
    v2: &ScreenVert,
) {
    let h = cam.view_h as i32;
    if h <= 0 || video.width == 0 {
        return;
    }

    // Sort triangle vertices by sy ascending: top_v.sy <= mid_v.sy <= bot_v.sy.
    let mut a = v0;
    let mut b = v1;
    let mut c = v2;
    if b.sy < a.sy {
        let tmp = a;
        a = b;
        b = tmp;
    }
    if c.sy < b.sy {
        let tmp = b;
        b = c;
        c = tmp;
    }
    if b.sy < a.sy {
        let tmp = a;
        a = b;
        b = tmp;
    }

    let total_h = c.sy - a.sy;
    if total_h < 0.001 || c.sy < 0.0 || a.sy >= (h as f32) {
        return;
    }

    // Upper half: [a.sy .. b.sy)
    let upper_h = b.sy - a.sy;
    if upper_h > 0.0001 {
        let y0 = clamp_i32((a.sy - 0.5).ceil() as i32, 0, h);
        let y1 = clamp_i32((b.sy - 0.5).ceil() as i32, 0, h);
        let inv_total = 1.0 / total_h;
        let inv_upper = 1.0 / upper_h;
        let mut y = y0;
        while y < y1 {
            let py = (y as f32) + 0.5;
            let t_long = clamp_f32((py - a.sy) * inv_total, 0.0, 1.0);
            let t_short = clamp_f32((py - a.sy) * inv_upper, 0.0, 1.0);
            let e_long = lerp_screen_vert(a, c, t_long);
            let e_short = lerp_screen_vert(a, b, t_short);
            draw_bsp_span(video, cam, tex, lm, is_sky, is_special, y, &e_long, &e_short);
            y = y + 1;
        }
    }

    // Lower half: [b.sy .. c.sy)
    let lower_h = c.sy - b.sy;
    if lower_h > 0.0001 {
        let y0 = clamp_i32((b.sy - 0.5).ceil() as i32, 0, h);
        let y1 = clamp_i32((c.sy - 0.5).ceil() as i32, 0, h);
        let inv_total = 1.0 / total_h;
        let inv_lower = 1.0 / lower_h;
        let mut y = y0;
        while y < y1 {
            let py = (y as f32) + 0.5;
            let t_long = clamp_f32((py - a.sy) * inv_total, 0.0, 1.0);
            let t_short = clamp_f32((py - b.sy) * inv_lower, 0.0, 1.0);
            let e_long = lerp_screen_vert(a, c, t_long);
            let e_short = lerp_screen_vert(b, c, t_short);
            draw_bsp_span(video, cam, tex, lm, is_sky, is_special, y, &e_long, &e_short);
            y = y + 1;
        }
    }
}

pub fn render_bsp_face(
    video: &mut Video,
    cam: &CameraView,
    bsp: &BspModel,
    face_idx: usize,
    model_offset: [f32; 3],
    styles: &LightStyleTable,
    dlights: &[DLight],
    stats: &mut RenderStats,
) {
    if face_idx >= bsp.faces.len() {
        return;
    }
    let face = &bsp.faces[face_idx];
    if face.numedges < 3 || face.texinfo >= bsp.texinfos.len() || face.planenum >= bsp.planes.len()
    {
        return;
    }
    // Plane back-face culling (respecting model_offset for brush submodels).
    let plane = &bsp.planes[face.planenum];
    let rel_eye = vec3_sub(cam.origin, model_offset);
    let dot = plane.dot_point(rel_eye);
    if (face.side == 0 && dot < -0.01) || (face.side != 0 && dot > 0.01) {
        return;
    }
    let ti = &bsp.texinfos[face.texinfo];
    if ti.miptex >= bsp.textures.len() {
        return;
    }
    let anim_tex_idx = bsp.animated_texture_idx(ti.miptex, cam.time);
    let tex = &bsp.textures[anim_tex_idx];

    let mut raw: [ClipVert; MAX_POLY_VERTS] = [
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
    ];
    let mut raw_len: usize = 0;
    let mut i: usize = 0;
    while i < face.numedges && raw_len < MAX_POLY_VERTS {
        if let Some(lv) = bsp.face_vertex(face.firstedge + i) {
            let wp = vec3_add(lv, model_offset);
            let cv = cam.world_to_cam(wp);
            let u = lv[0] * ti.vecs[0][0]
                + lv[1] * ti.vecs[0][1]
                + lv[2] * ti.vecs[0][2]
                + ti.vecs[0][3];
            let v = lv[0] * ti.vecs[1][0]
                + lv[1] * ti.vecs[1][1]
                + lv[2] * ti.vecs[1][2]
                + ti.vecs[1][3];
            raw[raw_len] = ClipVert {
                cam: cv,
                u: u,
                v: v,
                light: 0.0,
                world: wp,
            };
            raw_len = raw_len + 1;
        }
        i = i + 1;
    }
    if raw_len < 3 {
        return;
    }

    let mut clipped: [ClipVert; MAX_POLY_VERTS] = [
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
    ];
    let clen = clip_poly_near(&raw, raw_len, &mut clipped);
    if clen < 3 {
        return;
    }

    let mut projected: [ScreenVert; MAX_POLY_VERTS] = [
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
        ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
    ];
    let mut min_sx = 1.0e9f32;
    let mut max_sx = -1.0e9f32;
    let mut min_sy = 1.0e9f32;
    let mut max_sy = -1.0e9f32;
    let mut k: usize = 0;
    while k < clen {
        let pv = project_vert(&clipped[k], cam);
        if pv.sx < min_sx {
            min_sx = pv.sx;
        }
        if pv.sx > max_sx {
            max_sx = pv.sx;
        }
        if pv.sy < min_sy {
            min_sy = pv.sy;
        }
        if pv.sy > max_sy {
            max_sy = pv.sy;
        }
        projected[k] = pv;
        k = k + 1;
    }

    // Fast 2D screen-bounds reject before baking lightmap or rasterizing.
    if max_sx < 0.0 || min_sx >= (video.width as f32) || max_sy < 0.0 || min_sy >= (cam.view_h as f32) {
        return;
    }

    let is_sky = tex.is_sky;
    let is_special = is_sky || tex.is_turb || ((ti.flags & TEX_SPECIAL) != 0);
    let lm = if is_special {
        BakedLightmap::uniform_level(0)
    } else {
        bake_face_lightmap(bsp, face, model_offset, styles, dlights, cam.fullbright)
    };

    let mut tri: usize = 1;
    while tri + 1 < clen {
        rasterize_bsp_triangle(
            video,
            cam,
            tex,
            &lm,
            is_sky,
            is_special,
            &projected[0],
            &projected[tri],
            &projected[tri + 1],
        );
        tri = tri + 1;
    }
    stats.bsp_faces_drawn = stats.bsp_faces_drawn + 1;
}

fn aabb_in_front_of_camera(cam: &CameraView, mins: [f32; 3], maxs: [f32; 3]) -> bool {
    if maxs[0] <= mins[0] && maxs[1] <= mins[1] && maxs[2] <= mins[2] {
        return true;
    }
    let far_x = if cam.forward[0] >= 0.0 { maxs[0] } else { mins[0] };
    let far_y = if cam.forward[1] >= 0.0 { maxs[1] } else { mins[1] };
    let far_z = if cam.forward[2] >= 0.0 { maxs[2] } else { mins[2] };
    let z = (far_x - cam.origin[0]) * cam.forward[0]
        + (far_y - cam.origin[1]) * cam.forward[1]
        + (far_z - cam.origin[2]) * cam.forward[2];
    z >= NEAR_CLIP_Z
}

pub fn render_bsp_world_with_scratch(
    video: &mut Video,
    cam: &CameraView,
    bsp: &BspModel,
    styles: &LightStyleTable,
    dlights: &[DLight],
    drawn: &mut Vec<u8>,
    stats: &mut RenderStats,
) {
    if bsp.faces.is_empty() {
        return;
    }
    let view_leaf = bsp.point_in_leaf(cam.origin);
    let pvs = bsp.leaf_pvs(view_leaf);
    if drawn.len() != bsp.faces.len() {
        drawn.resize(bsp.faces.len(), 0u8);
    }
    drawn.fill(0u8);

    // Front-to-back BSP tree traversal maximizes early-Z rejection on occluded geometry.
    if !bsp.nodes.is_empty() && !bsp.submodels.is_empty() {
        let mut stack = [0i32; 128];
        let mut sp: usize = 1;
        stack[0] = bsp.submodels[0].headnode[0];

        while sp > 0 {
            sp = sp - 1;
            let node_id = stack[sp];
            if node_id < 0 {
                let leaf_idx = (!node_id) as usize;
                if leaf_idx > 0
                    && leaf_idx < bsp.leafs.len()
                    && BspModel::pvs_leaf_visible(&pvs, leaf_idx)
                {
                    let leaf = &bsp.leafs[leaf_idx];
                    if !aabb_in_front_of_camera(cam, leaf.mins, leaf.maxs) {
                        continue;
                    }
                    let mut m: usize = 0;
                    while m < leaf.nummarksurfaces {
                        let ms_idx = leaf.firstmarksurface + m;
                        if ms_idx < bsp.marksurfaces.len() {
                            let fidx = bsp.marksurfaces[ms_idx] as usize;
                            if fidx < drawn.len() && drawn[fidx] == 0 {
                                drawn[fidx] = 1;
                                render_bsp_face(
                                    video,
                                    cam,
                                    bsp,
                                    fidx,
                                    [0.0, 0.0, 0.0],
                                    styles,
                                    dlights,
                                    stats,
                                );
                            }
                        }
                        m = m + 1;
                    }
                }
            } else {
                let ni = node_id as usize;
                if ni >= bsp.nodes.len() {
                    continue;
                }
                let node = &bsp.nodes[ni];
                if !aabb_in_front_of_camera(cam, node.mins, node.maxs) {
                    continue;
                }
                let dist = if node.planenum < bsp.planes.len() {
                    bsp.planes[node.planenum].dot_point(cam.origin)
                } else {
                    0.0
                };
                let near_side: usize = if dist >= 0.0 { 0 } else { 1 };
                let far_side: usize = 1 - near_side;
                if sp + 2 <= stack.len() {
                    // Push far child first so near child pops and renders first.
                    stack[sp] = node.children[far_side] as i32;
                    stack[sp + 1] = node.children[near_side] as i32;
                    sp = sp + 2;
                }
            }
        }
        return;
    }

    // Fallback linear leaf traversal for minimal node-less BSPs.
    let mut leaf_idx: usize = 1;
    while leaf_idx < bsp.leafs.len() {
        if BspModel::pvs_leaf_visible(&pvs, leaf_idx) {
            let leaf = &bsp.leafs[leaf_idx];
            let mut m: usize = 0;
            while m < leaf.nummarksurfaces {
                let ms_idx = leaf.firstmarksurface + m;
                if ms_idx < bsp.marksurfaces.len() {
                    let fidx = bsp.marksurfaces[ms_idx] as usize;
                    if fidx < drawn.len() && drawn[fidx] == 0 {
                        drawn[fidx] = 1;
                        render_bsp_face(
                            video,
                            cam,
                            bsp,
                            fidx,
                            [0.0, 0.0, 0.0],
                            styles,
                            dlights,
                            stats,
                        );
                    }
                }
                m = m + 1;
            }
        }
        leaf_idx = leaf_idx + 1;
    }
}

pub fn render_bsp_world(
    video: &mut Video,
    cam: &CameraView,
    bsp: &BspModel,
    styles: &LightStyleTable,
    dlights: &[DLight],
    stats: &mut RenderStats,
) {
    let mut drawn: Vec<u8> = Vec::new();
    render_bsp_world_with_scratch(video, cam, bsp, styles, dlights, &mut drawn, stats);
}

pub fn render_bsp_submodel(
    video: &mut Video,
    cam: &CameraView,
    bsp: &BspModel,
    submodel_idx: usize,
    origin: [f32; 3],
    styles: &LightStyleTable,
    dlights: &[DLight],
    stats: &mut RenderStats,
) {
    if submodel_idx >= bsp.submodels.len() {
        return;
    }
    let sm = &bsp.submodels[submodel_idx];
    let mut f: usize = 0;
    while f < sm.numfaces {
        render_bsp_face(
            video,
            cam,
            bsp,
            sm.firstface + f,
            origin,
            styles,
            dlights,
            stats,
        );
        f = f + 1;
    }
}

pub fn render_mdl_entity(
    video: &mut Video,
    cam: &CameraView,
    mdl: &MdlModel,
    origin: [f32; 3],
    angles: [f32; 3],
    frame_idx: usize,
    skin_idx: usize,
    ambient_light: f32,
    stats: &mut RenderStats,
) {
    let pose = match mdl.select_pose(frame_idx, cam.time) {
        Some(p) => p,
        None => return,
    };
    let skin = match mdl.select_skin(skin_idx, cam.time) {
        Some(s) => s,
        None => return,
    };
    // Quake alias entity orientation uses negated pitch.
    let (efwd, eright, eup) = angle_vectors([-angles[0], angles[1], angles[2]]);
    let light_dir = [0.45f32, 0.55f32, 0.70f32];
    let half_w = (mdl.skinwidth / 2) as f32;

    let mut ti: usize = 0;
    while ti < mdl.triangles.len() {
        let tri = &mdl.triangles[ti];
        let mut raw: [ClipVert; MAX_POLY_VERTS] = [
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ];
        let mut k: usize = 0;
        while k < 3 {
            let vi = tri.verts[k];
            let pv = &pose.verts[vi];
            let lp = mdl.vertex_position(pv);
            let wp = [
                origin[0] + lp[0] * efwd[0] - lp[1] * eright[0] + lp[2] * eup[0],
                origin[1] + lp[0] * efwd[1] - lp[1] * eright[1] + lp[2] * eup[1],
                origin[2] + lp[0] * efwd[2] - lp[1] * eright[2] + lp[2] * eup[2],
            ];
            let cv = cam.world_to_cam(wp);
            let st = &mdl.stverts[vi];
            let mut su = st.s as f32;
            if st.onseam && !tri.facesfront {
                su = su + half_w;
            }
            let tv = st.t as f32;
            let n = ANORMS[(pv.normal_idx as usize) % 162];
            let shade = clamp_f32(ambient_light + vec3_dot(n, light_dir) * 0.45, 0.1, 1.0);
            let lvl = if cam.fullbright {
                0.0
            } else {
                (1.0 - shade) * 63.0
            };
            raw[k] = ClipVert {
                cam: cv,
                u: su,
                v: tv,
                light: lvl,
                world: wp,
            };
            k = k + 1;
        }

        let mut clipped: [ClipVert; MAX_POLY_VERTS] = [
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
            ClipVert::zero(), ClipVert::zero(), ClipVert::zero(), ClipVert::zero(),
        ];
        let clen = clip_poly_near(&raw, 3, &mut clipped);
        if clen >= 3 {
            let mut proj: [ScreenVert; MAX_POLY_VERTS] = [
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
                ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(), ScreenVert::zero(),
            ];
            let mut pk: usize = 0;
            while pk < clen {
                proj[pk] = project_vert(&clipped[pk], cam);
                pk = pk + 1;
            }
            let mut f: usize = 1;
            while f + 1 < clen {
                rasterize_mdl_triangle(
                    video,
                    cam,
                    skin,
                    mdl.skinwidth,
                    mdl.skinheight,
                    &proj[0],
                    &proj[f],
                    &proj[f + 1],
                );
                stats.mdl_tris_drawn = stats.mdl_tris_drawn + 1;
                f = f + 1;
            }
        }
        ti = ti + 1;
    }
}

fn draw_mdl_span(
    video: &mut Video,
    skin: &[u8],
    sw: usize,
    sh: usize,
    y: i32,
    left: &ScreenVert,
    right: &ScreenVert,
) {
    let (l, r) = if left.sx <= right.sx {
        (left, right)
    } else {
        (right, left)
    };
    let dx = r.sx - l.sx;
    if dx < 0.0001 || sw == 0 || sh == 0 {
        return;
    }
    let w = video.width as i32;
    let x0 = clamp_i32((l.sx - 0.5).ceil() as i32, 0, w);
    let x1 = clamp_i32((r.sx - 0.5).ceil() as i32, 0, w);
    if x0 >= x1 {
        return;
    }

    let row_ofs = (y as usize) * video.width;
    let inv_dx = 1.0 / dx;
    let d_iz = (r.inv_z - l.inv_z) * inv_dx;
    let d_uz = (r.u_over_z - l.u_over_z) * inv_dx;
    let d_vz = (r.v_over_z - l.v_over_z) * inv_dx;
    let d_lz = (r.l_over_z - l.l_over_z) * inv_dx;
    let prestep = ((x0 as f32) + 0.5) - l.sx;

    let mut cur_iz = l.inv_z + d_iz * prestep;
    let mut cur_uz = l.u_over_z + d_uz * prestep;
    let mut cur_vz = l.v_over_z + d_vz * prestep;
    let mut cur_lz = l.l_over_z + d_lz * prestep;
    let mut z0 = if cur_iz > 0.000001 { 1.0 / cur_iz } else { 1.0 };
    let mut u0 = cur_uz * z0;
    let mut v0 = cur_vz * z0;
    let mut l0 = cur_lz * z0;

    let max_u = (sw - 1) as f32;
    let max_v = (sh - 1) as f32;
    let has_cmap = video.colormap.len() >= 16384;

    let mut x = x0;
    while x < x1 {
        let rem = x1 - x;
        let step_n = if rem > SPAN_STEP { SPAN_STEP } else { rem };
        let step_f = step_n as f32;
        let end_iz = cur_iz + d_iz * step_f;
        let end_uz = cur_uz + d_uz * step_f;
        let end_vz = cur_vz + d_vz * step_f;
        let end_lz = cur_lz + d_lz * step_f;
        let z1 = if end_iz > 0.000001 { 1.0 / end_iz } else { z0 };
        let u1 = end_uz * z1;
        let v1 = end_vz * z1;
        let l1 = end_lz * z1;
        let inv_step = 1.0 / step_f;
        let du = (u1 - u0) * inv_step;
        let dv = (v1 - v0) * inv_step;
        let dl = (l1 - l0) * inv_step;

        let mut iz = cur_iz;
        let mut u = u0;
        let mut v = v0;
        let mut lv = l0;
        let mut k: i32 = 0;
        while k < step_n {
            let idx = row_ofs + ((x + k) as usize);
            if iz > video.zbuf[idx] {
                video.zbuf[idx] = iz;
                let iu = clamp_f32(u, 0.0, max_u) as usize;
                let iv = clamp_f32(v, 0.0, max_v) as usize;
                let lvl = clamp_f32(lv, 0.0, 63.0) as usize;
                let texel = skin[iv * sw + iu];
                video.frame[idx] = if has_cmap {
                    video.colormap[(lvl << 8) + (texel as usize)]
                } else {
                    video.shade_color(texel, lvl)
                };
            }
            iz = iz + d_iz;
            u = u + du;
            v = v + dv;
            lv = lv + dl;
            k = k + 1;
        }

        cur_iz = end_iz;
        cur_uz = end_uz;
        cur_vz = end_vz;
        cur_lz = end_lz;
        z0 = z1;
        u0 = u1;
        v0 = v1;
        l0 = l1;
        x = x + step_n;
    }
}

fn rasterize_mdl_triangle(
    video: &mut Video,
    cam: &CameraView,
    skin: &[u8],
    sw: usize,
    sh: usize,
    v0: &ScreenVert,
    v1: &ScreenVert,
    v2: &ScreenVert,
) {
    let h = cam.view_h as i32;
    if h <= 0 || video.width == 0 {
        return;
    }
    let mut a = v0;
    let mut b = v1;
    let mut c = v2;
    if b.sy < a.sy {
        let tmp = a;
        a = b;
        b = tmp;
    }
    if c.sy < b.sy {
        let tmp = b;
        b = c;
        c = tmp;
    }
    if b.sy < a.sy {
        let tmp = a;
        a = b;
        b = tmp;
    }

    let total_h = c.sy - a.sy;
    if total_h < 0.001 || c.sy < 0.0 || a.sy >= (h as f32) {
        return;
    }

    let upper_h = b.sy - a.sy;
    if upper_h > 0.0001 {
        let y0 = clamp_i32((a.sy - 0.5).ceil() as i32, 0, h);
        let y1 = clamp_i32((b.sy - 0.5).ceil() as i32, 0, h);
        let inv_total = 1.0 / total_h;
        let inv_upper = 1.0 / upper_h;
        let mut y = y0;
        while y < y1 {
            let py = (y as f32) + 0.5;
            let t_long = clamp_f32((py - a.sy) * inv_total, 0.0, 1.0);
            let t_short = clamp_f32((py - a.sy) * inv_upper, 0.0, 1.0);
            let e_long = lerp_screen_vert(a, c, t_long);
            let e_short = lerp_screen_vert(a, b, t_short);
            draw_mdl_span(video, skin, sw, sh, y, &e_long, &e_short);
            y = y + 1;
        }
    }

    let lower_h = c.sy - b.sy;
    if lower_h > 0.0001 {
        let y0 = clamp_i32((b.sy - 0.5).ceil() as i32, 0, h);
        let y1 = clamp_i32((c.sy - 0.5).ceil() as i32, 0, h);
        let inv_total = 1.0 / total_h;
        let inv_lower = 1.0 / lower_h;
        let mut y = y0;
        while y < y1 {
            let py = (y as f32) + 0.5;
            let t_long = clamp_f32((py - a.sy) * inv_total, 0.0, 1.0);
            let t_short = clamp_f32((py - b.sy) * inv_lower, 0.0, 1.0);
            let e_long = lerp_screen_vert(a, c, t_long);
            let e_short = lerp_screen_vert(b, c, t_short);
            draw_mdl_span(video, skin, sw, sh, y, &e_long, &e_short);
            y = y + 1;
        }
    }
}

pub fn render_spr_entity(
    video: &mut Video,
    cam: &CameraView,
    spr: &SprModel,
    origin: [f32; 3],
    frame_idx: usize,
    stats: &mut RenderStats,
) {
    let fr = match spr.select_frame(frame_idx, cam.time) {
        Some(f) => f,
        None => return,
    };
    let cv = cam.world_to_cam(origin);
    if cv[2] < NEAR_CLIP_Z {
        return;
    }
    let inv_z = 1.0 / cv[2];
    let left_x = cam.cx + (cv[0] + (fr.origin_x as f32)) * inv_z * cam.proj_x;
    let right_x = cam.cx + (cv[0] + ((fr.origin_x + (fr.width as i32)) as f32)) * inv_z * cam.proj_x;
    let top_y = cam.cy - (cv[1] + (fr.origin_y as f32)) * inv_z * cam.proj_y;
    let bot_y = cam.cy - (cv[1] + ((fr.origin_y - (fr.height as i32)) as f32)) * inv_z * cam.proj_y;

    let w = video.width as i32;
    let h = cam.view_h as i32;
    let x0 = clamp_i32(left_x.floor() as i32, 0, w - 1);
    let x1 = clamp_i32(right_x.ceil() as i32, 0, w - 1);
    let y0 = clamp_i32(top_y.floor() as i32, 0, h - 1);
    let y1 = clamp_i32(bot_y.ceil() as i32, 0, h - 1);
    let span_x = (right_x - left_x).max(0.001);
    let span_y = (bot_y - top_y).max(0.001);

    let mut y = y0;
    while y <= y1 {
        let v = clamp_f32(
            ((((y as f32) + 0.5) - top_y) / span_y) * (fr.height as f32),
            0.0,
            (fr.height - 1) as f32,
        ) as usize;
        let row_ofs = (y as usize) * video.width;
        let mut x = x0;
        while x <= x1 {
            let u = clamp_f32(
                ((((x as f32) + 0.5) - left_x) / span_x) * (fr.width as f32),
                0.0,
                (fr.width - 1) as f32,
            ) as usize;
            let c = fr.pixels[v * fr.width + u];
            if c != TRANSPARENT_COLOR {
                let idx = row_ofs + (x as usize);
                if inv_z > video.zbuf[idx] {
                    video.zbuf[idx] = inv_z;
                    video.frame[idx] = c;
                }
            }
            x = x + 1;
        }
        y = y + 1;
    }
    stats.sprites_drawn = stats.sprites_drawn + 1;
}

pub fn render_particles(
    video: &mut Video,
    cam: &CameraView,
    particles: &[Particle],
    stats: &mut RenderStats,
) {
    let w = video.width as i32;
    let h = cam.view_h as i32;
    let mut i: usize = 0;
    while i < particles.len() {
        let p = &particles[i];
        let cv = cam.world_to_cam(p.origin);
        if cv[2] >= NEAR_CLIP_Z {
            let inv_z = 1.0 / cv[2];
            let sx = (cam.cx + cv[0] * inv_z * cam.proj_x) as i32;
            let sy = (cam.cy - cv[1] * inv_z * cam.proj_y) as i32;
            let rad = clamp_i32((inv_z * cam.proj_x * 0.6) as i32, 1, 4);
            let mut dy = 0;
            while dy < rad {
                let py = sy + dy;
                if py >= 0 && py < h {
                    let row_ofs = (py as usize) * video.width;
                    let mut dx = 0;
                    while dx < rad {
                        let px = sx + dx;
                        if px >= 0 && px < w {
                            let idx = row_ofs + (px as usize);
                            if inv_z > video.zbuf[idx] {
                                video.zbuf[idx] = inv_z;
                                video.frame[idx] = p.color;
                            }
                        }
                        dx = dx + 1;
                    }
                }
                dy = dy + 1;
            }
            stats.particles_drawn = stats.particles_drawn + 1;
        }
        i = i + 1;
    }
}

pub struct Beam {
    pub ent_idx: i32,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub die: f32,
    pub color: u8,
}

fn eval_face_lightmap_at(bsp: &BspModel, face: &BspFace, styles: &LightStyleTable, hit: [f32; 3]) -> Option<f32> {
    if face.texinfo >= bsp.texinfos.len() {
        return None;
    }
    let ti = &bsp.texinfos[face.texinfo];
    if (ti.flags & TEX_SPECIAL) != 0 {
        return None;
    }
    let s = (hit[0] * ti.vecs[0][0] + hit[1] * ti.vecs[0][1] + hit[2] * ti.vecs[0][2] + ti.vecs[0][3]) as i32;
    let t = (hit[0] * ti.vecs[1][0] + hit[1] * ti.vecs[1][1] + hit[2] * ti.vecs[1][2] + ti.vecs[1][3]) as i32;
    if s < face.texturemins[0]
        || t < face.texturemins[1]
        || s > face.texturemins[0] + face.extents[0]
        || t > face.texturemins[1] + face.extents[1]
    {
        return None;
    }
    if face.lightofs < 0 || bsp.lighting.is_empty() || face.light_w == 0 || face.light_h == 0 {
        return Some(160.0);
    }
    let ds = ((s - face.texturemins[0]) >> 4) as usize;
    let dt = ((t - face.texturemins[1]) >> 4) as usize;
    let cx = if ds >= face.light_w { face.light_w - 1 } else { ds };
    let cy = if dt >= face.light_h { face.light_h - 1 } else { dt };
    let map_size = face.light_w * face.light_h;
    let cell = cy * face.light_w + cx;

    let mut total = 0.0f32;
    let mut m: usize = 0;
    while m < 4 {
        let st = face.styles[m];
        if st == 255 {
            break;
        }
        let base = (face.lightofs as usize) + m * map_size;
        if base + cell < bsp.lighting.len() {
            let st_val = if (st as usize) < MAX_LIGHTSTYLES {
                (styles.values[st as usize] as f32) / 256.0
            } else {
                1.0
            };
            total = total + (bsp.lighting[base + cell] as f32) * st_val;
        }
        m = m + 1;
    }
    Some(total)
}

fn recursive_light_point(
    bsp: &BspModel,
    styles: &LightStyleTable,
    node_id: i32,
    start: [f32; 3],
    end: [f32; 3],
    depth: usize,
) -> Option<f32> {
    if node_id < 0 || depth > 64 {
        return None;
    }
    let ni = node_id as usize;
    if ni >= bsp.nodes.len() {
        return None;
    }
    let node = &bsp.nodes[ni];
    if node.planenum >= bsp.planes.len() {
        return None;
    }
    let plane = &bsp.planes[node.planenum];
    let front = plane.dot_point(start);
    let back = plane.dot_point(end);
    let side: usize = if front < 0.0 { 1 } else { 0 };
    if (back < 0.0) == (front < 0.0) {
        return recursive_light_point(bsp, styles, node.children[side] as i32, start, end, depth + 1);
    }

    let denom = front - back;
    let frac = if denom.abs() > 0.00001 {
        clamp_f32(front / denom, 0.0, 1.0)
    } else {
        0.0
    };
    let mid = [
        start[0] + (end[0] - start[0]) * frac,
        start[1] + (end[1] - start[1]) * frac,
        start[2] + (end[2] - start[2]) * frac,
    ];

    if let Some(hit_val) =
        recursive_light_point(bsp, styles, node.children[side] as i32, start, mid, depth + 1)
    {
        return Some(hit_val);
    }

    let mut f: usize = 0;
    while f < node.numfaces {
        let fidx = node.firstface + f;
        if fidx < bsp.faces.len() {
            if let Some(v) = eval_face_lightmap_at(bsp, &bsp.faces[fidx], styles, mid) {
                return Some(v);
            }
        }
        f = f + 1;
    }

    recursive_light_point(bsp, styles, node.children[1 - side] as i32, mid, end, depth + 1)
}

// Authentic WinQuake R_LightPoint (r_light.c): samples BSP floor lightmap + dynamic lights
// beneath an entity origin to drive Gouraud ambient shading in [0.15..1.0].
pub fn sample_light_point(
    bsp: &BspModel,
    styles: &LightStyleTable,
    dlights: &[DLight],
    origin: [f32; 3],
) -> f32 {
    if bsp.lighting.is_empty() {
        return 0.75;
    }
    let end = [origin[0], origin[1], origin[2] - 2048.0];
    let mut intensity_opt = if !bsp.nodes.is_empty() && !bsp.submodels.is_empty() {
        recursive_light_point(bsp, styles, bsp.submodels[0].headnode[0], origin, end, 0)
    } else {
        None
    };

    // Fallback for BSPs whose faces are attached on leaf marksurfaces rather than node faces.
    if intensity_opt.is_none() && !bsp.leafs.is_empty() {
        let leaf_idx = bsp.point_in_leaf(origin);
        if leaf_idx < bsp.leafs.len() {
            let leaf = &bsp.leafs[leaf_idx];
            let mut best_dz = 2049.0f32;
            let mut m: usize = 0;
            while m < leaf.nummarksurfaces {
                let ms = leaf.firstmarksurface + m;
                if ms < bsp.marksurfaces.len() {
                    let fidx = bsp.marksurfaces[ms] as usize;
                    if fidx < bsp.faces.len() {
                        let face = &bsp.faces[fidx];
                        if face.planenum < bsp.planes.len() {
                            let pl = &bsp.planes[face.planenum];
                            let nz = if face.side != 0 { -pl.normal[2] } else { pl.normal[2] };
                            if nz > 0.1 {
                                let d0 = pl.dot_point(origin);
                                let d1 = pl.dot_point(end);
                                if (d0 >= 0.0 && d1 <= 0.0) || (d0 <= 0.0 && d1 >= 0.0) {
                                    let den = d0 - d1;
                                    if den.abs() > 0.0001 {
                                        let frac = clamp_f32(d0 / den, 0.0, 1.0);
                                        let dz = frac * 2048.0;
                                        if dz < best_dz {
                                            let hit = [origin[0], origin[1], origin[2] - dz];
                                            if let Some(val) = eval_face_lightmap_at(bsp, face, styles, hit) {
                                                best_dz = dz;
                                                intensity_opt = Some(val);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                m = m + 1;
            }
        }
    }

    let mut intensity = match intensity_opt {
        Some(v) => v,
        None => 140.0,
    };

    let mut di: usize = 0;
    while di < dlights.len() {
        let dl = &dlights[di];
        if dl.radius > 0.0 {
            let dx = origin[0] - dl.origin[0];
            let dy = origin[1] - dl.origin[1];
            let dz = origin[2] - dl.origin[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist < dl.radius {
                intensity = intensity + (dl.radius - dist) * 0.6;
            }
        }
        di = di + 1;
    }

    clamp_f32(intensity / 255.0, 0.15, 1.0)
}

fn draw_beam_segment(
    video: &mut Video,
    cam: &CameraView,
    a_world: [f32; 3],
    b_world: [f32; 3],
    color: u8,
) {
    let mut ca = cam.world_to_cam(a_world);
    let mut cb = cam.world_to_cam(b_world);
    if ca[2] < NEAR_CLIP_Z && cb[2] < NEAR_CLIP_Z {
        return;
    }
    if ca[2] < NEAR_CLIP_Z {
        let t = (NEAR_CLIP_Z - ca[2]) / (cb[2] - ca[2]);
        ca = [
            ca[0] + (cb[0] - ca[0]) * t,
            ca[1] + (cb[1] - ca[1]) * t,
            NEAR_CLIP_Z,
        ];
    } else if cb[2] < NEAR_CLIP_Z {
        let t = (NEAR_CLIP_Z - cb[2]) / (ca[2] - cb[2]);
        cb = [
            cb[0] + (ca[0] - cb[0]) * t,
            cb[1] + (ca[1] - cb[1]) * t,
            NEAR_CLIP_Z,
        ];
    }

    let iz0 = 1.0 / ca[2];
    let iz1 = 1.0 / cb[2];
    let x0 = cam.cx + ca[0] * iz0 * cam.proj_x;
    let y0 = cam.cy - ca[1] * iz0 * cam.proj_y;
    let x1 = cam.cx + cb[0] * iz1 * cam.proj_x;
    let y1 = cam.cy - cb[1] * iz1 * cam.proj_y;

    let dx = x1 - x0;
    let dy = y1 - y0;
    let steps_f = dx.abs().max(dy.abs());
    let steps = if steps_f < 1.0 { 1 } else if steps_f > 2048.0 { 2048 } else { steps_f as i32 };
    let inv_s = 1.0 / (steps as f32);
    let w = video.width as i32;
    let h = cam.view_h as i32;

    let mut s: i32 = 0;
    while s <= steps {
        let t = (s as f32) * inv_s;
        let px = (x0 + dx * t) as i32;
        let py = (y0 + dy * t) as i32;
        let iz = iz0 + (iz1 - iz0) * t;
        let mut oy: i32 = 0;
        while oy < 2 {
            let cy = py + oy;
            if cy >= 0 && cy < h {
                let row_ofs = (cy as usize) * video.width;
                let mut ox: i32 = 0;
                while ox < 2 {
                    let cx = px + ox;
                    if cx >= 0 && cx < w {
                        let idx = row_ofs + (cx as usize);
                        if iz > video.zbuf[idx] {
                            video.zbuf[idx] = iz;
                            video.frame[idx] = if ox == 0 && oy == 0 { 254 } else { color };
                        }
                    }
                    ox = ox + 1;
                }
            }
            oy = oy + 1;
        }
        s = s + 1;
    }
}

pub fn render_beams(
    video: &mut Video,
    cam: &CameraView,
    beams: &[Beam],
    stats: &mut RenderStats,
) {
    let segs: usize = 8;
    let phase = (cam.time * 40.0) as i32;
    let mut bi: usize = 0;
    while bi < beams.len() {
        let bm = &beams[bi];
        let mut prev = bm.start;
        let mut k: usize = 1;
        while k <= segs {
            let t = (k as f32) / (segs as f32);
            let mut next = [
                bm.start[0] + (bm.end[0] - bm.start[0]) * t,
                bm.start[1] + (bm.end[1] - bm.start[1]) * t,
                bm.start[2] + (bm.end[2] - bm.start[2]) * t,
            ];
            if k < segs {
                let jx = TURB_SIN[(((k as i32) * 37 + phase) as usize) & 255] * 0.5;
                let jz = TURB_SIN[(((k as i32) * 73 + phase + 64) as usize) & 255] * 0.5;
                next[0] = next[0] + jx;
                next[2] = next[2] + jz;
            }
            draw_beam_segment(video, cam, prev, next, bm.color);
            prev = next;
            k = k + 1;
        }
        stats.particles_drawn = stats.particles_drawn + 1;
        bi = bi + 1;
    }
}
