// Quake Alias Model (IDPO v6) loader and 162-entry vertex normal table
// (modelgen.h, anorms.h, model.c).

use crate::qmath::{cstr_from_fixed, read_f32_le, read_i32_le};

pub const MDL_VERSION: i32 = 6;
pub const ALIAS_ONSEAM: i32 = 0x0020;

pub enum MdlError {
    TOO_SMALL,
    BAD_MAGIC,
    BAD_VERSION,
    BAD_DATA,
}

pub struct MdlSkin {
    pub pixels: Vec<u8>,
}

pub struct MdlSkinGroup {
    pub intervals: Vec<f32>,
    pub skins: Vec<MdlSkin>,
}

pub struct MdlStVert {
    pub onseam: bool,
    pub s: i32,
    pub t: i32,
}

pub struct MdlTriangle {
    pub facesfront: bool,
    pub verts: [usize; 3],
}

pub struct MdlPoseVert {
    pub v: [u8; 3],
    pub normal_idx: u8,
}

pub struct MdlPoseFrame {
    pub name: String,
    pub bboxmin: [u8; 3],
    pub bboxmax: [u8; 3],
    pub verts: Vec<MdlPoseVert>,
}

pub struct MdlFrameGroup {
    pub intervals: Vec<f32>,
    pub frames: Vec<MdlPoseFrame>,
}

pub struct MdlModel {
    pub name: String,
    pub scale: [f32; 3],
    pub scale_origin: [f32; 3],
    pub boundingradius: f32,
    pub eyeposition: [f32; 3],
    pub skinwidth: usize,
    pub skinheight: usize,
    pub numverts: usize,
    pub numtris: usize,
    pub synctype: i32,
    pub flags: i32,
    pub skins: Vec<MdlSkinGroup>,
    pub stverts: Vec<MdlStVert>,
    pub triangles: Vec<MdlTriangle>,
    pub frames: Vec<MdlFrameGroup>,
}

impl MdlModel {
    pub fn parse(name: &str, data: &[u8]) -> Result<MdlModel, MdlError> {
        if data.len() < 84 {
            return Err(MdlError::TOO_SMALL);
        }
        if data[0] != b'I' || data[1] != b'D' || data[2] != b'P' || data[3] != b'O' {
            return Err(MdlError::BAD_MAGIC);
        }
        let version = read_i32_le(data, 4).unwrap_or(0);
        if version != MDL_VERSION {
            return Err(MdlError::BAD_VERSION);
        }
        let scale = [
            read_f32_le(data, 8).unwrap_or(1.0),
            read_f32_le(data, 12).unwrap_or(1.0),
            read_f32_le(data, 16).unwrap_or(1.0),
        ];
        let scale_origin = [
            read_f32_le(data, 20).unwrap_or(0.0),
            read_f32_le(data, 24).unwrap_or(0.0),
            read_f32_le(data, 28).unwrap_or(0.0),
        ];
        let boundingradius = read_f32_le(data, 32).unwrap_or(0.0);
        let eyeposition = [
            read_f32_le(data, 36).unwrap_or(0.0),
            read_f32_le(data, 40).unwrap_or(0.0),
            read_f32_le(data, 44).unwrap_or(0.0),
        ];
        let numskins = read_i32_le(data, 48).unwrap_or(0);
        let skinwidth = read_i32_le(data, 52).unwrap_or(0);
        let skinheight = read_i32_le(data, 56).unwrap_or(0);
        let numverts = read_i32_le(data, 60).unwrap_or(0);
        let numtris = read_i32_le(data, 64).unwrap_or(0);
        let numframes = read_i32_le(data, 68).unwrap_or(0);
        let synctype = read_i32_le(data, 72).unwrap_or(0);
        let flags = read_i32_le(data, 76).unwrap_or(0);

        if numskins < 0
            || skinwidth <= 0
            || skinheight <= 0
            || numverts <= 0
            || numtris <= 0
            || numframes <= 0
            || skinwidth > 2048
            || skinheight > 2048
        {
            return Err(MdlError::BAD_DATA);
        }

        let sw = skinwidth as usize;
        let sh = skinheight as usize;
        let skin_size = sw * sh;
        let nv = numverts as usize;
        let nt = numtris as usize;
        let nf = numframes as usize;
        let mut ofs: usize = 84;

        // Parse skins (single or group).
        let mut skins: Vec<MdlSkinGroup> = Vec::new();
        let mut si: usize = 0;
        while si < (numskins as usize) {
            let stype = match read_i32_le(data, ofs) {
                Some(v) => v,
                None => return Err(MdlError::BAD_DATA),
            };
            ofs = ofs + 4;
            if stype == 0 {
                if ofs + skin_size > data.len() {
                    return Err(MdlError::BAD_DATA);
                }
                let mut pix: Vec<u8> = Vec::new();
                pix.extend_from_slice(&data[ofs..ofs + skin_size]);
                ofs = ofs + skin_size;
                let mut group_skins: Vec<MdlSkin> = Vec::new();
                group_skins.push(MdlSkin { pixels: pix });
                let mut intervals: Vec<f32> = Vec::new();
                intervals.push(0.1);
                skins.push(MdlSkinGroup {
                    intervals: intervals,
                    skins: group_skins,
                });
            } else {
                let gcount = match read_i32_le(data, ofs) {
                    Some(v) if v > 0 => v as usize,
                    _ => return Err(MdlError::BAD_DATA),
                };
                ofs = ofs + 4;
                let mut intervals: Vec<f32> = Vec::new();
                let mut gi: usize = 0;
                while gi < gcount {
                    let iv = match read_f32_le(data, ofs) {
                        Some(v) => v,
                        None => return Err(MdlError::BAD_DATA),
                    };
                    ofs = ofs + 4;
                    intervals.push(iv);
                    gi = gi + 1;
                }
                let mut group_skins: Vec<MdlSkin> = Vec::new();
                let mut gs: usize = 0;
                while gs < gcount {
                    if ofs + skin_size > data.len() {
                        return Err(MdlError::BAD_DATA);
                    }
                    let mut pix: Vec<u8> = Vec::new();
                    pix.extend_from_slice(&data[ofs..ofs + skin_size]);
                    ofs = ofs + skin_size;
                    group_skins.push(MdlSkin { pixels: pix });
                    gs = gs + 1;
                }
                skins.push(MdlSkinGroup {
                    intervals: intervals,
                    skins: group_skins,
                });
            }
            si = si + 1;
        }

        // Parse stverts (12 bytes each).
        if ofs + nv * 12 > data.len() {
            return Err(MdlError::BAD_DATA);
        }
        let mut stverts: Vec<MdlStVert> = Vec::new();
        let mut vi: usize = 0;
        while vi < nv {
            let onseam = read_i32_le(data, ofs).unwrap_or(0) != 0;
            let s = read_i32_le(data, ofs + 4).unwrap_or(0);
            let t = read_i32_le(data, ofs + 8).unwrap_or(0);
            ofs = ofs + 12;
            stverts.push(MdlStVert {
                onseam: onseam,
                s: s,
                t: t,
            });
            vi = vi + 1;
        }

        // Parse triangles (16 bytes each).
        if ofs + nt * 16 > data.len() {
            return Err(MdlError::BAD_DATA);
        }
        let mut triangles: Vec<MdlTriangle> = Vec::new();
        let mut ti: usize = 0;
        while ti < nt {
            let facesfront = read_i32_le(data, ofs).unwrap_or(0) != 0;
            let v0 = read_i32_le(data, ofs + 4).unwrap_or(0).max(0) as usize;
            let v1 = read_i32_le(data, ofs + 8).unwrap_or(0).max(0) as usize;
            let v2 = read_i32_le(data, ofs + 12).unwrap_or(0).max(0) as usize;
            ofs = ofs + 16;
            if v0 >= nv || v1 >= nv || v2 >= nv {
                return Err(MdlError::BAD_DATA);
            }
            triangles.push(MdlTriangle {
                facesfront: facesfront,
                verts: [v0, v1, v2],
            });
            ti = ti + 1;
        }

        // Parse frames (single or group).
        let mut frames: Vec<MdlFrameGroup> = Vec::new();
        let mut fi: usize = 0;
        while fi < nf {
            let ftype = match read_i32_le(data, ofs) {
                Some(v) => v,
                None => return Err(MdlError::BAD_DATA),
            };
            ofs = ofs + 4;
            if ftype == 0 {
                let pose = parse_pose_frame(data, &mut ofs, nv)?;
                let mut fvec: Vec<MdlPoseFrame> = Vec::new();
                fvec.push(pose);
                let mut ivs: Vec<f32> = Vec::new();
                ivs.push(0.1);
                frames.push(MdlFrameGroup {
                    intervals: ivs,
                    frames: fvec,
                });
            } else {
                let gcount = match read_i32_le(data, ofs) {
                    Some(v) if v > 0 => v as usize,
                    _ => return Err(MdlError::BAD_DATA),
                };
                ofs = ofs + 4;
                // Skip group bboxmin (4) + bboxmax (4).
                if ofs + 8 > data.len() {
                    return Err(MdlError::BAD_DATA);
                }
                ofs = ofs + 8;
                let mut ivs: Vec<f32> = Vec::new();
                let mut gi: usize = 0;
                while gi < gcount {
                    let iv = match read_f32_le(data, ofs) {
                        Some(v) => v,
                        None => return Err(MdlError::BAD_DATA),
                    };
                    ofs = ofs + 4;
                    ivs.push(iv);
                    gi = gi + 1;
                }
                let mut fvec: Vec<MdlPoseFrame> = Vec::new();
                let mut gf: usize = 0;
                while gf < gcount {
                    fvec.push(parse_pose_frame(data, &mut ofs, nv)?);
                    gf = gf + 1;
                }
                frames.push(MdlFrameGroup {
                    intervals: ivs,
                    frames: fvec,
                });
            }
            fi = fi + 1;
        }

        Ok(MdlModel {
            name: String::from(name),
            scale: scale,
            scale_origin: scale_origin,
            boundingradius: boundingradius,
            eyeposition: eyeposition,
            skinwidth: sw,
            skinheight: sh,
            numverts: nv,
            numtris: nt,
            synctype: synctype,
            flags: flags,
            skins: skins,
            stverts: stverts,
            triangles: triangles,
            frames: frames,
        })
    }

    pub fn select_pose(&self, frame_idx: usize, time: f32) -> Option<&MdlPoseFrame> {
        if self.frames.is_empty() {
            return None;
        }
        let g = &self.frames[frame_idx % self.frames.len()];
        if g.frames.is_empty() {
            return None;
        }
        if g.frames.len() == 1 {
            return Some(&g.frames[0]);
        }
        let total = g.intervals[g.intervals.len() - 1];
        if total <= 0.0 {
            return Some(&g.frames[0]);
        }
        let target = time - (time / total).floor() * total;
        let mut i: usize = 0;
        while i + 1 < g.frames.len() {
            if g.intervals[i] > target {
                break;
            }
            i = i + 1;
        }
        Some(&g.frames[i])
    }

    pub fn select_skin(&self, skin_idx: usize, time: f32) -> Option<&[u8]> {
        if self.skins.is_empty() {
            return None;
        }
        let g = &self.skins[skin_idx % self.skins.len()];
        if g.skins.is_empty() {
            return None;
        }
        if g.skins.len() == 1 {
            return Some(&g.skins[0].pixels);
        }
        let total = g.intervals[g.intervals.len() - 1];
        if total <= 0.0 {
            return Some(&g.skins[0].pixels);
        }
        let target = time - (time / total).floor() * total;
        let mut i: usize = 0;
        while i + 1 < g.skins.len() {
            if g.intervals[i] > target {
                break;
            }
            i = i + 1;
        }
        Some(&g.skins[i].pixels)
    }

    pub fn vertex_position(&self, pv: &MdlPoseVert) -> [f32; 3] {
        [
            (pv.v[0] as f32) * self.scale[0] + self.scale_origin[0],
            (pv.v[1] as f32) * self.scale[1] + self.scale_origin[1],
            (pv.v[2] as f32) * self.scale[2] + self.scale_origin[2],
        ]
    }
}

fn parse_pose_frame(data: &[u8], ofs: &mut usize, nv: usize) -> Result<MdlPoseFrame, MdlError> {
    let need = 24 + nv * 4;
    if *ofs + need > data.len() {
        return Err(MdlError::BAD_DATA);
    }
    let b = *ofs;
    let bboxmin = [data[b], data[b + 1], data[b + 2]];
    let bboxmax = [data[b + 4], data[b + 5], data[b + 6]];
    let fname = cstr_from_fixed(&data[b + 8..b + 24]);
    let mut cur = b + 24;
    let mut verts: Vec<MdlPoseVert> = Vec::new();
    let mut i: usize = 0;
    while i < nv {
        verts.push(MdlPoseVert {
            v: [data[cur], data[cur + 1], data[cur + 2]],
            normal_idx: data[cur + 3],
        });
        cur = cur + 4;
        i = i + 1;
    }
    *ofs = cur;
    Ok(MdlPoseFrame {
        name: fname,
        bboxmin: bboxmin,
        bboxmax: bboxmax,
        verts: verts,
    })
}

// Authentic 162-entry Quake precomputed unit vertex normal table (anorms.h).
pub const ANORMS: [[f32; 3]; 162] = [
    [-0.525731, 0.000000, 0.850651],
    [-0.442863, 0.238856, 0.864188],
    [-0.295242, 0.000000, 0.955423],
    [-0.309017, 0.500000, 0.809017],
    [-0.162460, 0.262866, 0.951056],
    [0.000000, 0.000000, 1.000000],
    [0.000000, 0.850651, 0.525731],
    [-0.147621, 0.716567, 0.681718],
    [0.147621, 0.716567, 0.681718],
    [0.000000, 0.525731, 0.850651],
    [0.309017, 0.500000, 0.809017],
    [0.525731, 0.000000, 0.850651],
    [0.295242, 0.000000, 0.955423],
    [0.442863, 0.238856, 0.864188],
    [0.162460, 0.262866, 0.951056],
    [-0.681718, 0.147621, 0.716567],
    [-0.809017, 0.309017, 0.500000],
    [-0.587785, 0.425325, 0.688191],
    [-0.850651, 0.525731, 0.000000],
    [-0.864188, 0.442863, 0.238856],
    [-0.716567, 0.681718, 0.147621],
    [-0.688191, 0.587785, 0.425325],
    [-0.500000, 0.809017, 0.309017],
    [-0.238856, 0.864188, 0.442863],
    [-0.425325, 0.688191, 0.587785],
    [-0.716567, 0.681718, -0.147621],
    [-0.500000, 0.809017, -0.309017],
    [-0.525731, 0.850651, 0.000000],
    [0.000000, 0.850651, -0.525731],
    [-0.238856, 0.864188, -0.442863],
    [0.000000, 0.955423, -0.295242],
    [-0.262866, 0.951056, -0.162460],
    [0.000000, 1.000000, 0.000000],
    [0.000000, 0.955423, 0.295242],
    [-0.262866, 0.951056, 0.162460],
    [0.238856, 0.864188, 0.442863],
    [0.262866, 0.951056, 0.162460],
    [0.500000, 0.809017, 0.309017],
    [0.238856, 0.864188, -0.442863],
    [0.262866, 0.951056, -0.162460],
    [0.500000, 0.809017, -0.309017],
    [0.850651, 0.525731, 0.000000],
    [0.716567, 0.681718, 0.147621],
    [0.716567, 0.681718, -0.147621],
    [0.525731, 0.850651, 0.000000],
    [0.425325, 0.688191, 0.587785],
    [0.864188, 0.442863, 0.238856],
    [0.688191, 0.587785, 0.425325],
    [0.809017, 0.309017, 0.500000],
    [0.681718, 0.147621, 0.716567],
    [0.587785, 0.425325, 0.688191],
    [0.955423, 0.295242, 0.000000],
    [1.000000, 0.000000, 0.000000],
    [0.951056, 0.162460, 0.262866],
    [0.850651, -0.525731, 0.000000],
    [0.955423, -0.295242, 0.000000],
    [0.864188, -0.442863, 0.238856],
    [0.951056, -0.162460, 0.262866],
    [0.809017, -0.309017, 0.500000],
    [0.681718, -0.147621, 0.716567],
    [0.850651, 0.000000, 0.525731],
    [0.864188, 0.442863, -0.238856],
    [0.809017, 0.309017, -0.500000],
    [0.951056, 0.162460, -0.262866],
    [0.525731, 0.000000, -0.850651],
    [0.681718, 0.147621, -0.716567],
    [0.681718, -0.147621, -0.716567],
    [0.850651, 0.000000, -0.525731],
    [0.809017, -0.309017, -0.500000],
    [0.864188, -0.442863, -0.238856],
    [0.951056, -0.162460, -0.262866],
    [0.147621, 0.716567, -0.681718],
    [0.309017, 0.500000, -0.809017],
    [0.425325, 0.688191, -0.587785],
    [0.442863, 0.238856, -0.864188],
    [0.587785, 0.425325, -0.688191],
    [0.688191, 0.587785, -0.425325],
    [-0.147621, 0.716567, -0.681718],
    [-0.309017, 0.500000, -0.809017],
    [0.000000, 0.525731, -0.850651],
    [-0.525731, 0.000000, -0.850651],
    [-0.442863, 0.238856, -0.864188],
    [-0.295242, 0.000000, -0.955423],
    [-0.162460, 0.262866, -0.951056],
    [0.000000, 0.000000, -1.000000],
    [0.295242, 0.000000, -0.955423],
    [0.162460, 0.262866, -0.951056],
    [-0.442863, -0.238856, -0.864188],
    [-0.309017, -0.500000, -0.809017],
    [-0.162460, -0.262866, -0.951056],
    [0.000000, -0.850651, -0.525731],
    [-0.147621, -0.716567, -0.681718],
    [0.147621, -0.716567, -0.681718],
    [0.000000, -0.525731, -0.850651],
    [0.309017, -0.500000, -0.809017],
    [0.442863, -0.238856, -0.864188],
    [0.162460, -0.262866, -0.951056],
    [0.238856, -0.864188, -0.442863],
    [0.500000, -0.809017, -0.309017],
    [0.425325, -0.688191, -0.587785],
    [0.716567, -0.681718, -0.147621],
    [0.688191, -0.587785, -0.425325],
    [0.587785, -0.425325, -0.688191],
    [0.000000, -0.955423, -0.295242],
    [0.000000, -1.000000, 0.000000],
    [0.262866, -0.951056, -0.162460],
    [0.000000, -0.850651, 0.525731],
    [0.000000, -0.955423, 0.295242],
    [0.238856, -0.864188, 0.442863],
    [0.262866, -0.951056, 0.162460],
    [0.500000, -0.809017, 0.309017],
    [0.716567, -0.681718, 0.147621],
    [0.525731, -0.850651, 0.000000],
    [-0.238856, -0.864188, -0.442863],
    [-0.500000, -0.809017, -0.309017],
    [-0.262866, -0.951056, -0.162460],
    [-0.850651, -0.525731, 0.000000],
    [-0.716567, -0.681718, -0.147621],
    [-0.716567, -0.681718, 0.147621],
    [-0.525731, -0.850651, 0.000000],
    [-0.500000, -0.809017, 0.309017],
    [-0.238856, -0.864188, 0.442863],
    [-0.262866, -0.951056, 0.162460],
    [-0.864188, -0.442863, 0.238856],
    [-0.809017, -0.309017, 0.500000],
    [-0.688191, -0.587785, 0.425325],
    [-0.681718, -0.147621, 0.716567],
    [-0.442863, -0.238856, 0.864188],
    [-0.587785, -0.425325, 0.688191],
    [-0.309017, -0.500000, 0.809017],
    [-0.147621, -0.716567, 0.681718],
    [-0.425325, -0.688191, 0.587785],
    [-0.162460, -0.262866, 0.951056],
    [0.442863, -0.238856, 0.864188],
    [0.162460, -0.262866, 0.951056],
    [0.309017, -0.500000, 0.809017],
    [0.147621, -0.716567, 0.681718],
    [0.000000, -0.525731, 0.850651],
    [0.425325, -0.688191, 0.587785],
    [0.587785, -0.425325, 0.688191],
    [0.688191, -0.587785, 0.425325],
    [-0.955423, 0.295242, 0.000000],
    [-0.951056, 0.162460, 0.262866],
    [-1.000000, 0.000000, 0.000000],
    [-0.850651, 0.000000, 0.525731],
    [-0.955423, -0.295242, 0.000000],
    [-0.951056, -0.162460, 0.262866],
    [-0.864188, 0.442863, -0.238856],
    [-0.951056, 0.162460, -0.262866],
    [-0.809017, 0.309017, -0.500000],
    [-0.864188, -0.442863, -0.238856],
    [-0.951056, -0.162460, -0.262866],
    [-0.809017, -0.309017, -0.500000],
    [-0.681718, 0.147621, -0.716567],
    [-0.681718, -0.147621, -0.716567],
    [-0.850651, 0.000000, -0.525731],
    [-0.688191, 0.587785, -0.425325],
    [-0.587785, 0.425325, -0.688191],
    [-0.425325, 0.688191, -0.587785],
    [-0.425325, -0.688191, -0.587785],
    [-0.587785, -0.425325, -0.688191],
    [-0.688191, -0.587785, -0.425325],
];
