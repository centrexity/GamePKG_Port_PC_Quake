// Quake 1x-4x software 3D renderer:
// - BSP v29 PVS/frustum traversal, animated lightstyles, dynamic lights
// - Perspective-correct Z-buffered BSP polygon rasterizer
// - Dual-layer scrolling sky (`sky*`) and sinusoidal turbulent water/lava warp (`*`)
// - Alias MDL Gouraud-shaded triangle rasterizer (`ANORMS` + seam UV handling)
// - Camera-aligned SPR billboard sprites and Z-buffered particles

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

fn sample_face_lightmap(
    bsp: &BspModel,
    face: &BspFace,
    styles: &LightStyleTable,
    dlights: &[DLight],
    world_pos: [f32; 3],
    s_coord: f32,
    t_coord: f32,
    fullbright: bool,
) -> usize {
    if fullbright {
        return 0;
    }
    let mut intensity: f32 = 0.0;
    if face.lightofs >= 0 && !bsp.lighting.is_empty() {
        let ls = clamp_f32(
            (s_coord - (face.texturemins[0] as f32)) / 16.0,
            0.0,
            (face.light_w.saturating_sub(1)) as f32,
        );
        let lt = clamp_f32(
            (t_coord - (face.texturemins[1] as f32)) / 16.0,
            0.0,
            (face.light_h.saturating_sub(1)) as f32,
        );
        let s0 = ls as usize;
        let t0 = lt as usize;
        let s1 = if s0 + 1 < face.light_w { s0 + 1 } else { s0 };
        let t1 = if t0 + 1 < face.light_h { t0 + 1 } else { t0 };
        let frac_s = ls - (s0 as f32);
        let frac_t = lt - (t0 as f32);
        let map_size = face.light_w * face.light_h;

        let mut m: usize = 0;
        while m < 4 {
            let st = face.styles[m];
            if st == 255 {
                break;
            }
            let base = (face.lightofs as usize) + m * map_size;
            if base + map_size <= bsp.lighting.len() {
                let c00 = bsp.lighting[base + t0 * face.light_w + s0] as f32;
                let c10 = bsp.lighting[base + t0 * face.light_w + s1] as f32;
                let c01 = bsp.lighting[base + t1 * face.light_w + s0] as f32;
                let c11 = bsp.lighting[base + t1 * face.light_w + s1] as f32;
                let top = c00 + (c10 - c00) * frac_s;
                let bot = c01 + (c11 - c01) * frac_s;
                let val = top + (bot - top) * frac_t;
                let scale = if (st as usize) < MAX_LIGHTSTYLES {
                    (styles.values[st as usize] as f32) / 256.0
                } else {
                    1.0
                };
                intensity = intensity + val * scale;
            }
            m = m + 1;
        }
    } else {
        intensity = 160.0;
    }

    // Add dynamic lights.
    let mut di: usize = 0;
    while di < dlights.len() {
        let dl = &dlights[di];
        if dl.radius > 0.0 {
            let dx = world_pos[0] - dl.origin[0];
            let dy = world_pos[1] - dl.origin[1];
            let dz = world_pos[2] - dl.origin[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist < dl.radius {
                intensity = intensity + (dl.radius - dist);
            }
        }
        di = di + 1;
    }

    // Map Quake lightmap brightness [0..255+] to colormap row [63..0].
    let norm = clamp_f32(intensity / 255.0, 0.0, 1.0);
    let lvl = ((1.0 - norm) * 63.0) as usize;
    if lvl > 63 { 63 } else { lvl }
}

fn sample_bsp_texel(tex: &BspMipTex, u: f32, v: f32, time: f32) -> u8 {
    if tex.pixels.is_empty() || tex.width == 0 || tex.height == 0 {
        return 0;
    }
    if tex.is_turb {
        // Authentic Quake sinusoidal water/lava/slime warp.
        let warp_u = u + ((v * 0.049 + time * 1.6).sin()) * 8.0;
        let warp_v = v + ((u * 0.049 + time * 1.6).sin()) * 8.0;
        let iu = wrap_mod_i32(warp_u.floor() as i32, tex.width as i32) as usize;
        let iv = wrap_mod_i32(warp_v.floor() as i32, tex.height as i32) as usize;
        return tex.pixels[iv * (tex.width as usize) + iu];
    }
    let iu = wrap_mod_i32(u.floor() as i32, tex.width as i32) as usize;
    let iv = wrap_mod_i32(v.floor() as i32, tex.height as i32) as usize;
    tex.pixels[iv * (tex.width as usize) + iu]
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
    let s_front = wrap_mod_i32((dx + time * 16.0).floor() as i32, 128) as usize;
    let t_front = wrap_mod_i32((dy + time * 16.0).floor() as i32, 128) as usize;
    let front_pix = tex.pixels[t_front * (tex.width as usize) + s_front];
    if front_pix != 0 {
        return front_pix;
    }
    let s_back = wrap_mod_i32((dx + time * 8.0).floor() as i32, 128) as usize;
    let t_back = wrap_mod_i32((dy + time * 8.0).floor() as i32, 128) as usize;
    tex.pixels[t_back * (tex.width as usize) + 128 + s_back]
}

fn rasterize_bsp_triangle(
    video: &mut Video,
    cam: &CameraView,
    bsp: &BspModel,
    face: &BspFace,
    tex: &BspMipTex,
    styles: &LightStyleTable,
    dlights: &[DLight],
    v0: &ScreenVert,
    v1: &ScreenVert,
    v2: &ScreenVert,
) {
    let w = video.width as i32;
    let h = cam.view_h as i32;

    let min_xf = v0.sx.min(v1.sx).min(v2.sx);
    let max_xf = v0.sx.max(v1.sx).max(v2.sx);
    let min_yf = v0.sy.min(v1.sy).min(v2.sy);
    let max_yf = v0.sy.max(v1.sy).max(v2.sy);

    let min_x = clamp_i32(min_xf.floor() as i32, 0, w - 1);
    let max_x = clamp_i32(max_xf.ceil() as i32, 0, w - 1);
    let min_y = clamp_i32(min_yf.floor() as i32, 0, h - 1);
    let max_y = clamp_i32(max_yf.ceil() as i32, 0, h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }

    let area = (v1.sx - v0.sx) * (v2.sy - v0.sy) - (v1.sy - v0.sy) * (v2.sx - v0.sx);
    if area.abs() < 0.0001 {
        return;
    }
    let inv_area = 1.0 / area;

    let is_sky = tex.is_sky;
    let is_special = is_sky || tex.is_turb || ((bsp.texinfos[face.texinfo].flags & TEX_SPECIAL) != 0);

    let mut y = min_y;
    while y <= max_y {
        let py = (y as f32) + 0.5;
        let row_ofs = (y as usize) * video.width;
        let mut x = min_x;
        while x <= max_x {
            let px = (x as f32) + 0.5;
            let w0 = ((v1.sx - px) * (v2.sy - py) - (v1.sy - py) * (v2.sx - px)) * inv_area;
            let w1 = ((v2.sx - px) * (v0.sy - py) - (v2.sy - py) * (v0.sx - px)) * inv_area;
            let w2 = 1.0 - w0 - w1;

            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let inv_z = w0 * v0.inv_z + w1 * v1.inv_z + w2 * v2.inv_z;
                let idx = row_ofs + (x as usize);
                if inv_z > video.zbuf[idx] {
                    video.zbuf[idx] = inv_z;
                    let z = 1.0 / inv_z;
                    let color = if is_sky {
                        let wp = [
                            (w0 * v0.wx_over_z + w1 * v1.wx_over_z + w2 * v2.wx_over_z) * z,
                            (w0 * v0.wy_over_z + w1 * v1.wy_over_z + w2 * v2.wy_over_z) * z,
                            (w0 * v0.wz_over_z + w1 * v1.wz_over_z + w2 * v2.wz_over_z) * z,
                        ];
                        sample_sky_texel(tex, cam.origin, wp, cam.time)
                    } else {
                        let u = (w0 * v0.u_over_z + w1 * v1.u_over_z + w2 * v2.u_over_z) * z;
                        let v = (w0 * v0.v_over_z + w1 * v1.v_over_z + w2 * v2.v_over_z) * z;
                        let texel = sample_bsp_texel(tex, u, v, cam.time);
                        if is_special {
                            texel
                        } else {
                            let wp = [
                                (w0 * v0.wx_over_z + w1 * v1.wx_over_z + w2 * v2.wx_over_z) * z,
                                (w0 * v0.wy_over_z + w1 * v1.wy_over_z + w2 * v2.wy_over_z) * z,
                                (w0 * v0.wz_over_z + w1 * v1.wz_over_z + w2 * v2.wz_over_z) * z,
                            ];
                            let lvl = sample_face_lightmap(
                                bsp,
                                face,
                                styles,
                                dlights,
                                wp,
                                u,
                                v,
                                cam.fullbright,
                            );
                            video.shade_color(texel, lvl)
                        }
                    };
                    video.frame[idx] = color;
                }
            }
            x = x + 1;
        }
        y = y + 1;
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
    let tex = &bsp.textures[ti.miptex];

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
    let mut k: usize = 0;
    while k < clen {
        projected[k] = project_vert(&clipped[k], cam);
        k = k + 1;
    }

    let mut tri: usize = 1;
    while tri + 1 < clen {
        rasterize_bsp_triangle(
            video,
            cam,
            bsp,
            face,
            tex,
            styles,
            dlights,
            &projected[0],
            &projected[tri],
            &projected[tri + 1],
        );
        tri = tri + 1;
    }
    stats.bsp_faces_drawn = stats.bsp_faces_drawn + 1;
}

pub fn render_bsp_world(
    video: &mut Video,
    cam: &CameraView,
    bsp: &BspModel,
    styles: &LightStyleTable,
    dlights: &[DLight],
    stats: &mut RenderStats,
) {
    if bsp.faces.is_empty() {
        return;
    }
    let view_leaf = bsp.point_in_leaf(cam.origin);
    let pvs = bsp.leaf_pvs(view_leaf);
    let mut drawn: Vec<u8> = Vec::new();
    drawn.resize(bsp.faces.len(), 0u8);

    // Traverse visible leaves in PVS and draw their marksurfaces.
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
    let w = video.width as i32;
    let h = cam.view_h as i32;
    let min_x = clamp_i32(v0.sx.min(v1.sx).min(v2.sx).floor() as i32, 0, w - 1);
    let max_x = clamp_i32(v0.sx.max(v1.sx).max(v2.sx).ceil() as i32, 0, w - 1);
    let min_y = clamp_i32(v0.sy.min(v1.sy).min(v2.sy).floor() as i32, 0, h - 1);
    let max_y = clamp_i32(v0.sy.max(v1.sy).max(v2.sy).ceil() as i32, 0, h - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let area = (v1.sx - v0.sx) * (v2.sy - v0.sy) - (v1.sy - v0.sy) * (v2.sx - v0.sx);
    if area.abs() < 0.0001 {
        return;
    }
    let inv_area = 1.0 / area;

    let mut y = min_y;
    while y <= max_y {
        let py = (y as f32) + 0.5;
        let row_ofs = (y as usize) * video.width;
        let mut x = min_x;
        while x <= max_x {
            let px = (x as f32) + 0.5;
            let w0 = ((v1.sx - px) * (v2.sy - py) - (v1.sy - py) * (v2.sx - px)) * inv_area;
            let w1 = ((v2.sx - px) * (v0.sy - py) - (v2.sy - py) * (v0.sx - px)) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let inv_z = w0 * v0.inv_z + w1 * v1.inv_z + w2 * v2.inv_z;
                let idx = row_ofs + (x as usize);
                if inv_z > video.zbuf[idx] {
                    video.zbuf[idx] = inv_z;
                    let z = 1.0 / inv_z;
                    let u = clamp_f32(
                        (w0 * v0.u_over_z + w1 * v1.u_over_z + w2 * v2.u_over_z) * z,
                        0.0,
                        (sw - 1) as f32,
                    ) as usize;
                    let v = clamp_f32(
                        (w0 * v0.v_over_z + w1 * v1.v_over_z + w2 * v2.v_over_z) * z,
                        0.0,
                        (sh - 1) as f32,
                    ) as usize;
                    let lvl = clamp_f32(
                        (w0 * v0.l_over_z + w1 * v1.l_over_z + w2 * v2.l_over_z) * z,
                        0.0,
                        63.0,
                    ) as usize;
                    let texel = skin[v * sw + u];
                    video.frame[idx] = video.shade_color(texel, lvl);
                }
            }
            x = x + 1;
        }
        y = y + 1;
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
