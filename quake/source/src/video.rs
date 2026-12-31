// Quake 1x-4x indexed framebuffer, palette/colormap, SIMD RGBA8 conversion,
// and 2D pic/character/console/status-bar drawing (vid.h, draw.c, sbar.c).

use crate::console::{Console, CON_NOTIFY_LINES};
use crate::pak::PakFilesystem;
use crate::qmath::{clamp_f32, clamp_i32};
use crate::wad::{GfxCache, QPic};

pub const BASE_W: usize = 320;
pub const BASE_H: usize = 200;
pub const MAX_SCALE: usize = 4;
pub const PALETTE_BYTES: usize = 256 * 3;
pub const COLORMAP_LEVELS: usize = 64;
pub const COLORMAP_BYTES: usize = COLORMAP_LEVELS * 256;
pub const TRANSPARENT_COLOR: u8 = 255;

pub struct PaletteShift {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub percent: f32,
}

impl PaletteShift {
    pub fn none() -> PaletteShift {
        PaletteShift {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            percent: 0.0,
        }
    }
}

pub struct Video {
    pub width: usize,
    pub height: usize,
    pub scale: usize,
    pub frame: Vec<u8>,
    pub zbuf: Vec<f32>,
    pub palette: [u8; PALETTE_BYTES],
    pub base_lut_rgba: [u32; 256],
    pub colormap: Vec<u8>,
    pub gamma: f32,
    pub shift: PaletteShift,
    pub palette_loaded: bool,
    pub colormap_loaded: bool,
}

impl Video {
    pub fn new(scale: usize) -> Video {
        let s = if scale < 1 {
            1
        } else if scale > MAX_SCALE {
            MAX_SCALE
        } else {
            scale
        };
        let w = BASE_W * s;
        let h = BASE_H * s;
        let mut frame: Vec<u8> = Vec::new();
        frame.resize(w * h, 0u8);
        let mut zbuf: Vec<f32> = Vec::new();
        zbuf.resize(w * h, 0.0f32);
        let mut pal = [0u8; PALETTE_BYTES];
        // Safe grayscale fallback palette until gfx/palette.lmp is loaded.
        let mut i: usize = 0;
        while i < 256 {
            pal[i * 3] = i as u8;
            pal[i * 3 + 1] = i as u8;
            pal[i * 3 + 2] = i as u8;
            i = i + 1;
        }
        let mut cmap: Vec<u8> = Vec::new();
        cmap.resize(COLORMAP_BYTES, 0u8);
        let mut lvl: usize = 0;
        while lvl < COLORMAP_LEVELS {
            let mut c: usize = 0;
            while c < 256 {
                let shaded = if c >= 224 {
                    c as u8
                } else {
                    let bright = (63 - lvl) as u32;
                    (((c as u32) * bright) / 63) as u8
                };
                cmap[lvl * 256 + c] = shaded;
                c = c + 1;
            }
            lvl = lvl + 1;
        }
        let mut vid = Video {
            width: w,
            height: h,
            scale: s,
            frame: frame,
            zbuf: zbuf,
            palette: pal,
            base_lut_rgba: [0u32; 256],
            colormap: cmap,
            gamma: 1.0,
            shift: PaletteShift::none(),
            palette_loaded: false,
            colormap_loaded: false,
        };
        vid.rebuild_base_lut();
        vid
    }

    pub fn rebuild_base_lut(&mut self) {
        let alpha_v = [0xff00_0000u32; 8];
        let mut p: usize = 0;
        while p < 256 {
            let mut r_v = [0u32; 8];
            let mut g_v = [0u32; 8];
            let mut b_v = [0u32; 8];
            let mut k: usize = 0;
            while k < 8 {
                let base = (p + k) * 3;
                r_v[k] = self.palette[base] as u32;
                g_v[k] = self.palette[base + 1] as u32;
                b_v[k] = self.palette[base + 2] as u32;
                k = k + 1;
            }
            let g_sh = crate::gamepkg::simd_u32x8_shl(g_v, 8);
            let b_sh = crate::gamepkg::simd_u32x8_shl(b_v, 16);
            let rg = crate::gamepkg::simd_u32x8_add(r_v, g_sh);
            let ba = crate::gamepkg::simd_u32x8_add(b_sh, alpha_v);
            let packed = crate::gamepkg::simd_u32x8_add(rg, ba);
            self.base_lut_rgba[p..p + 8].copy_from_slice(&packed);
            p = p + 8;
        }
    }

    pub fn resize(&mut self, scale: usize) {
        let s = if scale < 1 {
            1
        } else if scale > MAX_SCALE {
            MAX_SCALE
        } else {
            scale
        };
        if s == self.scale && self.frame.len() == BASE_W * s * BASE_H * s {
            return;
        }
        self.scale = s;
        self.width = BASE_W * s;
        self.height = BASE_H * s;
        self.frame.clear();
        self.frame.resize(self.width * self.height, 0u8);
        self.zbuf.clear();
        self.zbuf.resize(self.width * self.height, 0.0f32);
    }

    pub fn load_tables_from_pak(&mut self, pak: &PakFilesystem) {
        if let Some(pal) = pak.find_file("gfx/palette.lmp") {
            if pal.len() >= PALETTE_BYTES {
                let mut i: usize = 0;
                while i < PALETTE_BYTES {
                    self.palette[i] = pal[i];
                    i = i + 1;
                }
                self.palette_loaded = true;
                self.rebuild_base_lut();
            }
        }
        if let Some(cm) = pak.find_file("gfx/colormap.lmp") {
            if cm.len() >= COLORMAP_BYTES {
                self.colormap.clear();
                self.colormap.extend_from_slice(&cm[..COLORMAP_BYTES]);
                self.colormap_loaded = true;
            }
        }
    }

    pub fn clear(&mut self, color: u8) {
        self.frame.fill(color);
    }

    pub fn clear_zbuf(&mut self) {
        self.zbuf.fill(0.0f32);
    }

    pub fn clear_zbuf_rows(&mut self, rows: usize) {
        let count = rows.saturating_mul(self.width);
        let lim = if count < self.zbuf.len() {
            count
        } else {
            self.zbuf.len()
        };
        self.zbuf[..lim].fill(0.0f32);
    }

    // Lookup shaded palette color through Quake's 64-level colormap (0 = brightest, 63 = darkest).
    pub fn shade_color(&self, texel: u8, light_level: usize) -> u8 {
        let lvl = if light_level >= COLORMAP_LEVELS {
            COLORMAP_LEVELS - 1
        } else {
            light_level
        };
        let idx = lvl * 256 + (texel as usize);
        if idx < self.colormap.len() {
            self.colormap[idx]
        } else {
            texel
        }
    }

    pub fn put_virtual_pixel(&mut self, vx: i32, vy: i32, color: u8) {
        if vx < 0 || vx >= (BASE_W as i32) || vy < 0 || vy >= (BASE_H as i32) {
            return;
        }
        let s = self.scale;
        if s == 1 {
            let idx = (vy as usize) * BASE_W + (vx as usize);
            if idx < self.frame.len() {
                self.frame[idx] = color;
            }
            return;
        }
        let bx = (vx as usize) * s;
        let by = (vy as usize) * s;
        let stride = self.width;
        let mut dy: usize = 0;
        while dy < s {
            let row = (by + dy) * stride + bx;
            if row + s <= self.frame.len() {
                self.frame[row..row + s].fill(color);
            }
            dy = dy + 1;
        }
    }

    pub fn draw_fill(&mut self, x: i32, y: i32, w: i32, h: i32, color: u8) {
        let x0 = clamp_i32(x, 0, BASE_W as i32) as usize;
        let x1 = clamp_i32(x + w, 0, BASE_W as i32) as usize;
        let y0 = clamp_i32(y, 0, BASE_H as i32) as usize;
        let y1 = clamp_i32(y + h, 0, BASE_H as i32) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let s = self.scale;
        let sx0 = x0 * s;
        let sx1 = x1 * s;
        let sy0 = y0 * s;
        let sy1 = y1 * s;
        let stride = self.width;
        let mut sy = sy0;
        while sy < sy1 {
            let row = sy * stride;
            if row + sx1 <= self.frame.len() {
                self.frame[row + sx0..row + sx1].fill(color);
            }
            sy = sy + 1;
        }
    }

    pub fn draw_pic(&mut self, x: i32, y: i32, pic: &QPic, transparent: bool) {
        let pw = pic.width as i32;
        let ph = pic.height as i32;
        if pw <= 0 || ph <= 0 {
            return;
        }
        let vx0 = if x < 0 { 0 } else { x };
        let vy0 = if y < 0 { 0 } else { y };
        let vx1 = if x + pw > (BASE_W as i32) { BASE_W as i32 } else { x + pw };
        let vy1 = if y + ph > (BASE_H as i32) { BASE_H as i32 } else { y + ph };
        if vx0 >= vx1 || vy0 >= vy1 {
            return;
        }
        let s = self.scale;
        let stride = self.width;
        let src_w = pic.width as usize;
        let mut dy = vy0;
        while dy < vy1 {
            let py = (dy - y) as usize;
            let src_row_base = py * src_w;
            if src_row_base + src_w > pic.pixels.len() {
                break;
            }
            let src_row = &pic.pixels[src_row_base..src_row_base + src_w];
            let dst_y0 = (dy as usize) * s;
            let mut ry: usize = 0;
            while ry < s {
                let row_start = (dst_y0 + ry) * stride;
                if row_start + stride <= self.frame.len() {
                    let dst_row = &mut self.frame[row_start..row_start + stride];
                    let mut dx = vx0;
                    while dx < vx1 {
                        let c = src_row[(dx - x) as usize];
                        if !transparent || c != TRANSPARENT_COLOR {
                            let bx = (dx as usize) * s;
                            let mut rx: usize = 0;
                            while rx < s {
                                dst_row[bx + rx] = c;
                                rx = rx + 1;
                            }
                        }
                        dx = dx + 1;
                    }
                }
                ry = ry + 1;
            }
            dy = dy + 1;
        }
    }

    pub fn draw_pic_scaled_fullscreen(&mut self, pic: &QPic, max_h: i32) {
        if pic.width == 0 || pic.height == 0 || pic.pixels.is_empty() {
            return;
        }
        let dst_h = clamp_i32(max_h, 0, BASE_H as i32) as usize;
        let s = self.scale;
        let stride = self.width;
        let src_w = pic.width as usize;
        let mut y: usize = 0;
        while y < dst_h {
            let sy = ((y as u32) * pic.height) / (BASE_H as u32);
            let row_ofs = (sy as usize) * src_w;
            if row_ofs + src_w <= pic.pixels.len() {
                let src_row = &pic.pixels[row_ofs..row_ofs + src_w];
                let dst_y0 = y * s;
                let mut ry: usize = 0;
                while ry < s {
                    let row_start = (dst_y0 + ry) * stride;
                    if row_start + stride <= self.frame.len() {
                        let dst_row = &mut self.frame[row_start..row_start + stride];
                        let mut x: usize = 0;
                        while x < BASE_W {
                            let sx = (((x as u32) * pic.width) / (BASE_W as u32)) as usize;
                            let c = src_row[sx];
                            let bx = x * s;
                            let mut rx: usize = 0;
                            while rx < s {
                                dst_row[bx + rx] = c;
                                rx = rx + 1;
                            }
                            x = x + 1;
                        }
                    }
                    ry = ry + 1;
                }
            }
            y = y + 1;
        }
    }

    pub fn draw_char(&mut self, x: i32, y: i32, ch: u8, conchars: &[u8]) {
        if ch == b' ' {
            return;
        }
        if conchars.len() >= 128 * 128 {
            let row = (ch >> 4) as usize;
            let col = (ch & 15) as usize;
            let src_x = col * 8;
            let src_y = row * 8;
            let mut py: usize = 0;
            while py < 8 {
                let src_row = (src_y + py) * 128 + src_x;
                let mut px: usize = 0;
                while px < 8 {
                    let c = conchars[src_row + px];
                    if c != 0 {
                        self.put_virtual_pixel(x + (px as i32), y + (py as i32), c);
                    }
                    px = px + 1;
                }
                py = py + 1;
            }
            return;
        }
        // Fallback 5x7 ASCII glyph rendering when conchars is not loaded yet.
        let color: u8 = if ch >= 128 { 208 } else { 254 };
        let ascii = ch & 0x7f;
        let glyph = fallback_glyph_5x7(ascii);
        let mut gy: usize = 0;
        while gy < 7 {
            let bits = glyph[gy];
            let mut gx: usize = 0;
            while gx < 5 {
                if (bits & (1u8 << (4 - gx))) != 0 {
                    self.put_virtual_pixel(x + 1 + (gx as i32), y + (gy as i32), color);
                }
                gx = gx + 1;
            }
            gy = gy + 1;
        }
    }

    pub fn draw_string(&mut self, mut x: i32, y: i32, text: &str, alt_color: bool, conchars: &[u8]) {
        let bytes = text.as_bytes();
        let mut i: usize = 0;
        while i < bytes.len() {
            let ch = if alt_color { bytes[i] | 0x80 } else { bytes[i] };
            self.draw_char(x, y, ch, conchars);
            x = x + 8;
            i = i + 1;
        }
    }

    pub fn draw_console(&mut self, con: &Console, gfx: &GfxCache, time: f32) {
        let lines_px = clamp_i32((con.current_frac * (BASE_H as f32)) as i32, 0, BASE_H as i32);
        if lines_px <= 0 {
            // Draw top notify lines while console is closed.
            let mut row: i32 = 0;
            let mut idx: usize = 0;
            while idx < CON_NOTIFY_LINES {
                let slot = (con.notify_head + idx) % CON_NOTIFY_LINES;
                let age = time - con.notify_times[slot];
                if age >= 0.0 && age < 3.0 && !con.notify_lines[slot].is_empty() {
                    self.draw_string(8, row * 8, &con.notify_lines[slot], false, &gfx.conchars);
                    row = row + 1;
                }
                idx = idx + 1;
            }
            return;
        }

        if let Some(cb) = &gfx.conback {
            self.draw_pic_scaled_fullscreen(cb, lines_px);
        } else {
            self.draw_fill(0, 0, BASE_W as i32, lines_px, 4);
            self.draw_fill(0, lines_px - 2, BASE_W as i32, 2, 110);
        }

        // Version banner on bottom-right of console background.
        let ver_y = lines_px - 10;
        if ver_y >= 0 {
            self.draw_string(232, ver_y, "QUAKE 1.09", true, &gfx.conchars);
        }

        // Draw console text history bottom-up above the input line.
        let mut y = lines_px - 24;
        let total = con.lines.len();
        let mut skip = con.backscroll;
        let mut li = total;
        while y >= 0 && li > 0 {
            li = li - 1;
            if skip > 0 {
                skip = skip - 1;
                continue;
            }
            self.draw_string(8, y, &con.lines[li], false, &gfx.conchars);
            y = y - 8;
        }

        // Input prompt line.
        let input_y = lines_px - 14;
        if input_y >= 0 {
            self.draw_char(8, input_y, b']', &gfx.conchars);
            self.draw_string(16, input_y, &con.input_line, false, &gfx.conchars);
            let blink = (((time * 4.0) as i32) & 1) == 0;
            if blink {
                let cursor_x = 16 + (con.input_line.len() as i32) * 8;
                self.draw_char(cursor_x, input_y, 11, &gfx.conchars);
            }
        }
    }

    // SIMD 8-wide palette -> RGBA8 expansion using GamePKG's compile-time SIMD helpers.
    pub fn to_rgba_slice(&self, out: &mut [u8]) {
        let count = self.width * self.height;
        if out.len() < count * 4 || self.frame.len() < count {
            return;
        }
        let inv_gamma = if self.gamma > 0.1 && self.gamma < 3.0 {
            self.gamma
        } else {
            1.0
        };
        let blend = clamp_f32(self.shift.percent, 0.0, 1.0);
        let use_transform = (inv_gamma - 1.0).abs() > 0.01 || blend > 0.001;

        let mut shifted_lut = [0u32; 256];
        let lut_ref: &[u32; 256] = if !use_transform {
            &self.base_lut_rgba
        } else {
            let alpha_v = [0xff00_0000u32; 8];
            let inv_blend = 1.0 - blend;
            let ib = [inv_blend; 8];
            let sr = [self.shift.r * blend; 8];
            let sg = [self.shift.g * blend; 8];
            let sb = [self.shift.b * blend; 8];
            let mut p: usize = 0;
            while p < 256 {
                let mut rf = [0.0f32; 8];
                let mut gf = [0.0f32; 8];
                let mut bf = [0.0f32; 8];
                let mut k: usize = 0;
                while k < 8 {
                    let base = (p + k) * 3;
                    rf[k] = self.palette[base] as f32;
                    gf[k] = self.palette[base + 1] as f32;
                    bf[k] = self.palette[base + 2] as f32;
                    k = k + 1;
                }
                let mr = crate::gamepkg::simd_f32x8_mul_add(rf, ib, sr);
                let mg = crate::gamepkg::simd_f32x8_mul_add(gf, ib, sg);
                let mb = crate::gamepkg::simd_f32x8_mul_add(bf, ib, sb);
                let mut r_v = [0u32; 8];
                let mut g_v = [0u32; 8];
                let mut b_v = [0u32; 8];
                let mut j: usize = 0;
                while j < 8 {
                    r_v[j] = apply_gamma_byte(mr[j], inv_gamma) as u32;
                    g_v[j] = apply_gamma_byte(mg[j], inv_gamma) as u32;
                    b_v[j] = apply_gamma_byte(mb[j], inv_gamma) as u32;
                    j = j + 1;
                }
                let g_sh = crate::gamepkg::simd_u32x8_shl(g_v, 8);
                let b_sh = crate::gamepkg::simd_u32x8_shl(b_v, 16);
                let rg = crate::gamepkg::simd_u32x8_add(r_v, g_sh);
                let ba = crate::gamepkg::simd_u32x8_add(b_sh, alpha_v);
                let packed = crate::gamepkg::simd_u32x8_add(rg, ba);
                shifted_lut[p..p + 8].copy_from_slice(&packed);
                p = p + 8;
            }
            &shifted_lut
        };

        let frame = &self.frame[..count];
        let out_slice = &mut out[..count * 4];
        let mut i: usize = 0;
        while i + 8 <= count {
            let s = &frame[i..i + 8];
            let d = &mut out_slice[i * 4..i * 4 + 32];
            d[0..4].copy_from_slice(&u32::to_le_bytes(lut_ref[s[0] as usize]));
            d[4..8].copy_from_slice(&u32::to_le_bytes(lut_ref[s[1] as usize]));
            d[8..12].copy_from_slice(&u32::to_le_bytes(lut_ref[s[2] as usize]));
            d[12..16].copy_from_slice(&u32::to_le_bytes(lut_ref[s[3] as usize]));
            d[16..20].copy_from_slice(&u32::to_le_bytes(lut_ref[s[4] as usize]));
            d[20..24].copy_from_slice(&u32::to_le_bytes(lut_ref[s[5] as usize]));
            d[24..28].copy_from_slice(&u32::to_le_bytes(lut_ref[s[6] as usize]));
            d[28..32].copy_from_slice(&u32::to_le_bytes(lut_ref[s[7] as usize]));
            i = i + 8;
        }
        while i < count {
            let dst = i * 4;
            out_slice[dst..dst + 4]
                .copy_from_slice(&u32::to_le_bytes(lut_ref[frame[i] as usize]));
            i = i + 1;
        }
    }
}

fn apply_gamma_byte(v: f32, gamma: f32) -> u8 {
    let clamped = clamp_f32(v / 255.0, 0.0, 1.0);
    let adjusted = if (gamma - 1.0).abs() > 0.01 {
        clamped.powf(gamma)
    } else {
        clamped
    };
    let scaled = adjusted * 255.0 + 0.5;
    if scaled <= 0.0 {
        0
    } else if scaled >= 255.0 {
        255
    } else {
        scaled as u8
    }
}

fn fallback_glyph_5x7(ch: u8) -> [u8; 7] {
    let up = if ch >= b'a' && ch <= b'z' {
        ch - 32
    } else {
        ch
    };
    match up {
        b'0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        b'1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        b'2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        b'3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        b'4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        b'5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        b'6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        b'7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        b'8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        b'9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        b'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        b'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        b'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        b'D' => [0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c],
        b'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        b'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        b'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        b'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        b'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        b'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
        b'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        b'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        b'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        b'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        b'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        b'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        b'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        b'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        b'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        b'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        b'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        b'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        b'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11],
        b'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        b'Y' => [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
        b'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        b'.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
        b':' => [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00],
        b'-' => [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
        b'/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        b']' => [0x0e, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0e],
        b'[' => [0x0e, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0e],
        b'_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f],
        b'!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        11 => [0x00, 0x00, 0x00, 0x00, 0x00, 0x1f, 0x1f],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
