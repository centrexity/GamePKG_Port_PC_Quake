// Backtick (`) live performance overlay rendered into a compact RGBA8 buffer
// composited on top of the game frame via `gamepkg::present`.

pub struct OverlayStats {
    pub frame_ms_tenths: u32,
    pub fps: u32,
    pub tick: u64,
    pub frame: u64,
    pub scale: u32,
    pub internal_w: u32,
    pub internal_h: u32,
    pub win_w: u32,
    pub win_h: u32,
}

pub const OVERLAY_W: usize = 224;
pub const OVERLAY_H: usize = 60;
pub const OVERLAY_BYTES: usize = OVERLAY_W * OVERLAY_H * 4;

const TEXT_X: usize = 6;
const TEXT_Y: usize = 6;
const CHAR_W: usize = 8;
const LINE_H: usize = 13;
const PIXEL: usize = 2;

fn glyph_rows(ch: u8) -> [u8; 5] {
    match ch {
        b'0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        b'1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        b'2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        b'3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        b'4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        b'5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        b'6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        b'7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        b'8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        b'9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        b'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        b'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        b'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        b'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        b'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        b'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        b'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        b'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        b'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        b'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        b'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        b'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        b'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        b'N' => [0b101, 0b111, 0b101, 0b101, 0b101],
        b'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        b'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        b'Q' => [0b010, 0b101, 0b101, 0b010, 0b001],
        b'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        b'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        b'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        b'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        b'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        b'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        b'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        b'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        b'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        b'.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        b':' => [0b000, 0b010, 0b000, 0b010, 0b000],
        b'/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        b'-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        _ => [0b000, 0b000, 0b000, 0b000, 0b000],
    }
}

pub fn push_u64(buf: &mut [u8; 64], mut len: usize, mut value: u64) -> usize {
    let mut digits = [0u8; 20];
    let mut n: usize = 0;
    if value == 0 {
        digits[0] = b'0';
        n = 1;
    } else {
        while value > 0 {
            digits[n] = b'0' + (value % 10) as u8;
            value = value / 10;
            n = n + 1;
        }
    }
    while n > 0 {
        n = n - 1;
        if len < buf.len() {
            buf[len] = digits[n];
            len = len + 1;
        }
    }
    len
}

pub fn push_str(buf: &mut [u8; 64], mut len: usize, text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut i: usize = 0;
    while i < bytes.len() {
        if len < buf.len() {
            buf[len] = bytes[i];
            len = len + 1;
        }
        i = i + 1;
    }
    len
}

fn draw_text_line(rgba: &mut [u8], x0: usize, y0: usize, text: &[u8]) {
    let mut ci: usize = 0;
    while ci < text.len() {
        let rows = glyph_rows(text[ci]);
        let gx = x0 + ci * CHAR_W;
        let mut ry: usize = 0;
        while ry < 5 {
            let bits = rows[ry];
            let mut rx: usize = 0;
            while rx < 3 {
                if (bits & (1u8 << (2 - rx))) != 0 {
                    let mut py: usize = 0;
                    while py < PIXEL {
                        let y = y0 + ry * PIXEL + py;
                        if y < OVERLAY_H {
                            let mut px: usize = 0;
                            while px < PIXEL {
                                let x = gx + rx * PIXEL + px;
                                if x < OVERLAY_W {
                                    let idx = (y * OVERLAY_W + x) * 4;
                                    if idx + 3 < rgba.len() {
                                        rgba[idx] = 240;
                                        rgba[idx + 1] = 216;
                                        rgba[idx + 2] = 152;
                                        rgba[idx + 3] = 255;
                                    }
                                }
                                px = px + 1;
                            }
                        }
                        py = py + 1;
                    }
                }
                rx = rx + 1;
            }
            ry = ry + 1;
        }
        ci = ci + 1;
    }
}

pub fn render_overlay_rgba(stats: &OverlayStats, rgba: &mut [u8]) {
    if rgba.len() < OVERLAY_BYTES {
        return;
    }
    let mut y: usize = 0;
    while y < OVERLAY_H {
        let border_y = y == 0 || y + 1 == OVERLAY_H;
        let mut x: usize = 0;
        while x < OVERLAY_W {
            let border = border_y || x == 0 || x + 1 == OVERLAY_W;
            let idx = (y * OVERLAY_W + x) * 4;
            if border {
                rgba[idx] = 160;
                rgba[idx + 1] = 112;
                rgba[idx + 2] = 64;
                rgba[idx + 3] = 230;
            } else {
                rgba[idx] = 18;
                rgba[idx + 1] = 14;
                rgba[idx + 2] = 12;
                rgba[idx + 3] = 205;
            }
            x = x + 1;
        }
        y = y + 1;
    }

    let mut line = [0u8; 64];
    let mut len = push_u64(&mut line, 0, (stats.frame_ms_tenths / 10) as u64);
    len = push_str(&mut line, len, ".");
    len = push_u64(&mut line, len, (stats.frame_ms_tenths % 10) as u64);
    len = push_str(&mut line, len, "MS ");
    len = push_u64(&mut line, len, stats.fps as u64);
    len = push_str(&mut line, len, "FPS");
    draw_text_line(rgba, TEXT_X, TEXT_Y, &line[..len]);

    let mut len2 = push_str(&mut line, 0, "QUAKE T ");
    len2 = push_u64(&mut line, len2, stats.tick);
    len2 = push_str(&mut line, len2, " F ");
    len2 = push_u64(&mut line, len2, stats.frame);
    draw_text_line(rgba, TEXT_X, TEXT_Y + LINE_H, &line[..len2]);

    let mut len3 = push_str(&mut line, 0, "INT ");
    len3 = push_u64(&mut line, len3, stats.internal_w as u64);
    len3 = push_str(&mut line, len3, "X");
    len3 = push_u64(&mut line, len3, stats.internal_h as u64);
    len3 = push_str(&mut line, len3, " ");
    len3 = push_u64(&mut line, len3, stats.scale as u64);
    len3 = push_str(&mut line, len3, "X");
    draw_text_line(rgba, TEXT_X, TEXT_Y + LINE_H * 2, &line[..len3]);

    let mut len4 = push_str(&mut line, 0, "WIN ");
    len4 = push_u64(&mut line, len4, stats.win_w as u64);
    len4 = push_str(&mut line, len4, "X");
    len4 = push_u64(&mut line, len4, stats.win_h as u64);
    draw_text_line(rgba, TEXT_X, TEXT_Y + LINE_H * 3, &line[..len4]);
}
