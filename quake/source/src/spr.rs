// Quake Sprite (IDSP v1) loader (spritegn.h, model.c).

use crate::qmath::{read_f32_le, read_i32_le};

pub const SPRITE_VERSION: i32 = 1;

pub const SPR_VP_PARALLEL_UPRIGHT: i32 = 0;
pub const SPR_FACING_UPRIGHT: i32 = 1;
pub const SPR_VP_PARALLEL: i32 = 2;
pub const SPR_ORIENTED: i32 = 3;
pub const SPR_VP_PARALLEL_ORIENTED: i32 = 4;

pub enum SprError {
    TOO_SMALL,
    BAD_MAGIC,
    BAD_VERSION,
    BAD_DATA,
}

pub struct SprFrame {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

pub struct SprFrameGroup {
    pub intervals: Vec<f32>,
    pub frames: Vec<SprFrame>,
}

pub struct SprModel {
    pub name: String,
    pub spr_type: i32,
    pub boundingradius: f32,
    pub width: usize,
    pub height: usize,
    pub synctype: i32,
    pub frames: Vec<SprFrameGroup>,
}

impl SprModel {
    pub fn parse(name: &str, data: &[u8]) -> Result<SprModel, SprError> {
        if data.len() < 36 {
            return Err(SprError::TOO_SMALL);
        }
        if data[0] != b'I' || data[1] != b'D' || data[2] != b'S' || data[3] != b'P' {
            return Err(SprError::BAD_MAGIC);
        }
        let version = read_i32_le(data, 4).unwrap_or(0);
        if version != SPRITE_VERSION {
            return Err(SprError::BAD_VERSION);
        }
        let spr_type = read_i32_le(data, 8).unwrap_or(0);
        let boundingradius = read_f32_le(data, 12).unwrap_or(0.0);
        let width = read_i32_le(data, 16).unwrap_or(0);
        let height = read_i32_le(data, 20).unwrap_or(0);
        let numframes = read_i32_le(data, 24).unwrap_or(0);
        let _beamlength = read_f32_le(data, 28).unwrap_or(0.0);
        let synctype = read_i32_le(data, 32).unwrap_or(0);
        if width <= 0 || height <= 0 || numframes <= 0 || width > 2048 || height > 2048 {
            return Err(SprError::BAD_DATA);
        }

        let mut ofs: usize = 36;
        let mut frames: Vec<SprFrameGroup> = Vec::new();
        let mut fi: usize = 0;
        while fi < (numframes as usize) {
            let ftype = match read_i32_le(data, ofs) {
                Some(v) => v,
                None => return Err(SprError::BAD_DATA),
            };
            ofs = ofs + 4;
            if ftype == 0 {
                let fr = parse_spr_frame(data, &mut ofs)?;
                let mut fvec: Vec<SprFrame> = Vec::new();
                fvec.push(fr);
                let mut ivs: Vec<f32> = Vec::new();
                ivs.push(0.1);
                frames.push(SprFrameGroup {
                    intervals: ivs,
                    frames: fvec,
                });
            } else {
                let gcount = match read_i32_le(data, ofs) {
                    Some(v) if v > 0 => v as usize,
                    _ => return Err(SprError::BAD_DATA),
                };
                ofs = ofs + 4;
                let mut ivs: Vec<f32> = Vec::new();
                let mut gi: usize = 0;
                while gi < gcount {
                    let iv = match read_f32_le(data, ofs) {
                        Some(v) => v,
                        None => return Err(SprError::BAD_DATA),
                    };
                    ofs = ofs + 4;
                    ivs.push(iv);
                    gi = gi + 1;
                }
                let mut fvec: Vec<SprFrame> = Vec::new();
                let mut gf: usize = 0;
                while gf < gcount {
                    fvec.push(parse_spr_frame(data, &mut ofs)?);
                    gf = gf + 1;
                }
                frames.push(SprFrameGroup {
                    intervals: ivs,
                    frames: fvec,
                });
            }
            fi = fi + 1;
        }

        Ok(SprModel {
            name: String::from(name),
            spr_type: spr_type,
            boundingradius: boundingradius,
            width: width as usize,
            height: height as usize,
            synctype: synctype,
            frames: frames,
        })
    }

    pub fn select_frame(&self, frame_idx: usize, time: f32) -> Option<&SprFrame> {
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
}

fn parse_spr_frame(data: &[u8], ofs: &mut usize) -> Result<SprFrame, SprError> {
    if *ofs + 16 > data.len() {
        return Err(SprError::BAD_DATA);
    }
    let ox = read_i32_le(data, *ofs).unwrap_or(0);
    let oy = read_i32_le(data, *ofs + 4).unwrap_or(0);
    let w = read_i32_le(data, *ofs + 8).unwrap_or(0);
    let h = read_i32_le(data, *ofs + 12).unwrap_or(0);
    if w <= 0 || h <= 0 || w > 2048 || h > 2048 {
        return Err(SprError::BAD_DATA);
    }
    let sz = (w as usize) * (h as usize);
    let start = *ofs + 16;
    if start + sz > data.len() {
        return Err(SprError::BAD_DATA);
    }
    let mut pixels: Vec<u8> = Vec::new();
    pixels.extend_from_slice(&data[start..start + sz]);
    *ofs = start + sz;
    Ok(SprFrame {
        origin_x: ox,
        origin_y: oy,
        width: w as usize,
        height: h as usize,
        pixels: pixels,
    })
}
