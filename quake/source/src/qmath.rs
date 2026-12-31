// Quake 3D math, fixed-width binary readers, and ASCII utilities.

pub const PITCH: usize = 0;
pub const YAW: usize = 1;
pub const ROLL: usize = 2;

pub const DEG2RAD: f32 = 3.14159265358979323846 / 180.0;
pub const RAD2DEG: f32 = 180.0 / 3.14159265358979323846;

pub const PLANE_X: u8 = 0;
pub const PLANE_Y: u8 = 1;
pub const PLANE_Z: u8 = 2;
pub const PLANE_ANYX: u8 = 3;
pub const PLANE_ANYY: u8 = 4;
pub const PLANE_ANYZ: u8 = 5;

pub struct Plane {
    pub normal: [f32; 3],
    pub dist: f32,
    pub plane_type: u8,
    pub signbits: u8,
}

impl Plane {
    pub fn new(normal: [f32; 3], dist: f32, plane_type: u8) -> Plane {
        let mut bits: u8 = 0;
        if normal[0] < 0.0 {
            bits = bits | 1;
        }
        if normal[1] < 0.0 {
            bits = bits | 2;
        }
        if normal[2] < 0.0 {
            bits = bits | 4;
        }
        Plane {
            normal: normal,
            dist: dist,
            plane_type: plane_type,
            signbits: bits,
        }
    }

    pub fn clone_plane(&self) -> Plane {
        Plane {
            normal: self.normal,
            dist: self.dist,
            plane_type: self.plane_type,
            signbits: self.signbits,
        }
    }

    pub fn dot_point(&self, p: [f32; 3]) -> f32 {
        if self.plane_type < 3 {
            p[self.plane_type as usize] - self.dist
        } else {
            vec3_dot(p, self.normal) - self.dist
        }
    }
}

pub fn vec3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn vec3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn vec3_scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn vec3_ma(a: [f32; 3], s: f32, b: [f32; 3]) -> [f32; 3] {
    [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2]]
}

pub fn vec3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn vec3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn vec3_length(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

pub fn vec3_normalize(v: [f32; 3]) -> ([f32; 3], f32) {
    let len = vec3_length(v);
    if len > 0.000001 {
        let inv = 1.0 / len;
        ([v[0] * inv, v[1] * inv, v[2] * inv], len)
    } else {
        ([0.0, 0.0, 0.0], 0.0)
    }
}

pub fn angle_vectors(angles: [f32; 3]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let yaw = angles[YAW] * DEG2RAD;
    let sy = yaw.sin();
    let cy = yaw.cos();
    let pitch = angles[PITCH] * DEG2RAD;
    let sp = pitch.sin();
    let cp = pitch.cos();
    let roll = angles[ROLL] * DEG2RAD;
    let sr = roll.sin();
    let cr = roll.cos();

    let forward = [cp * cy, cp * sy, -sp];
    let right = [
        -1.0 * sr * sp * cy + -1.0 * cr * -sy,
        -1.0 * sr * sp * sy + -1.0 * cr * cy,
        -1.0 * sr * cp,
    ];
    let up = [
        cr * sp * cy + -sr * -sy,
        cr * sp * sy + -sr * cy,
        cr * cp,
    ];
    (forward, right, up)
}

pub fn vectoangles(v: [f32; 3]) -> [f32; 3] {
    if v[1] == 0.0 && v[0] == 0.0 {
        let pitch = if v[2] > 0.0 { 90.0 } else { 270.0 };
        return [pitch, 0.0, 0.0];
    }
    let mut yaw = v[1].atan2(v[0]) * RAD2DEG;
    if yaw < 0.0 {
        yaw = yaw + 360.0;
    }
    let forward = (v[0] * v[0] + v[1] * v[1]).sqrt();
    let mut pitch = v[2].atan2(forward) * RAD2DEG;
    if pitch < 0.0 {
        pitch = pitch + 360.0;
    }
    [pitch, yaw, 0.0]
}

pub fn anglemod(a: f32) -> f32 {
    let step = ((a * (65536.0 / 360.0)) as i32) & 65535;
    (360.0 / 65536.0) * (step as f32)
}

// Returns 1 = front, 2 = back, 3 = straddling.
pub fn box_on_plane_side(emins: [f32; 3], emaxs: [f32; 3], p: &Plane) -> u32 {
    if p.plane_type < 3 {
        let axis = p.plane_type as usize;
        if p.dist <= emins[axis] {
            return 1;
        }
        if p.dist >= emaxs[axis] {
            return 2;
        }
        return 3;
    }
    let x1 = if (p.signbits & 1) != 0 { emins[0] } else { emaxs[0] };
    let y1 = if (p.signbits & 2) != 0 { emins[1] } else { emaxs[1] };
    let z1 = if (p.signbits & 4) != 0 { emins[2] } else { emaxs[2] };
    let x2 = if (p.signbits & 1) != 0 { emaxs[0] } else { emins[0] };
    let y2 = if (p.signbits & 2) != 0 { emaxs[1] } else { emins[1] };
    let z2 = if (p.signbits & 4) != 0 { emaxs[2] } else { emins[2] };

    let dist1 = p.normal[0] * x1 + p.normal[1] * y1 + p.normal[2] * z1;
    let dist2 = p.normal[0] * x2 + p.normal[1] * y2 + p.normal[2] * z2;

    let mut sides: u32 = 0;
    if dist1 >= p.dist {
        sides = 1;
    }
    if dist2 < p.dist {
        sides = sides | 2;
    }
    sides
}

pub fn read_u16_le(data: &[u8], ofs: usize) -> Option<u16> {
    if ofs + 2 > data.len() {
        return None;
    }
    Some(u16::from_le_bytes([data[ofs], data[ofs + 1]]))
}

pub fn read_i16_le(data: &[u8], ofs: usize) -> Option<i16> {
    if ofs + 2 > data.len() {
        return None;
    }
    Some(i16::from_le_bytes([data[ofs], data[ofs + 1]]))
}

pub fn read_u32_le(data: &[u8], ofs: usize) -> Option<u32> {
    if ofs + 4 > data.len() {
        return None;
    }
    Some(u32::from_le_bytes([
        data[ofs],
        data[ofs + 1],
        data[ofs + 2],
        data[ofs + 3],
    ]))
}

pub fn read_i32_le(data: &[u8], ofs: usize) -> Option<i32> {
    if ofs + 4 > data.len() {
        return None;
    }
    Some(i32::from_le_bytes([
        data[ofs],
        data[ofs + 1],
        data[ofs + 2],
        data[ofs + 3],
    ]))
}

pub fn read_f32_le(data: &[u8], ofs: usize) -> Option<f32> {
    if ofs + 4 > data.len() {
        return None;
    }
    Some(f32::from_le_bytes([
        data[ofs],
        data[ofs + 1],
        data[ofs + 2],
        data[ofs + 3],
    ]))
}

pub fn ascii_lower_byte(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

pub fn ascii_eq_ignore_case(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < ab.len() {
        if ascii_lower_byte(ab[i]) != ascii_lower_byte(bb[i]) {
            return false;
        }
        i = i + 1;
    }
    true
}

pub fn normalize_qpath(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = String::new();
    let mut i: usize = 0;
    while i < bytes.len() && bytes[i] == b'/' {
        i = i + 1;
    }
    while i < bytes.len() {
        let mut ch = bytes[i];
        if ch == 0 {
            break;
        }
        if ch == b'\\' {
            ch = b'/';
        } else {
            ch = ascii_lower_byte(ch);
        }
        out.push(ch as char);
        i = i + 1;
    }
    out
}

pub fn cstr_from_fixed(buf: &[u8]) -> String {
    let mut out = String::new();
    let mut i: usize = 0;
    while i < buf.len() {
        let b = buf[i];
        if b == 0 {
            break;
        }
        if b >= 32 && b < 127 {
            out.push(b as char);
        }
        i = i + 1;
    }
    out
}

pub fn parse_f32_simple(text: &str) -> f32 {
    let b = text.as_bytes();
    let mut i: usize = 0;
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t' || b[i] == b'\r' || b[i] == b'\n') {
        i = i + 1;
    }
    let mut sign: f32 = 1.0;
    if i < b.len() && b[i] == b'-' {
        sign = -1.0;
        i = i + 1;
    } else if i < b.len() && b[i] == b'+' {
        i = i + 1;
    }
    let mut val: f32 = 0.0;
    while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
        val = val * 10.0 + ((b[i] - b'0') as f32);
        i = i + 1;
    }
    if i < b.len() && b[i] == b'.' {
        i = i + 1;
        let mut scale: f32 = 0.1;
        while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
            val = val + ((b[i] - b'0') as f32) * scale;
            scale = scale * 0.1;
            i = i + 1;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i = i + 1;
        let mut esign: i32 = 1;
        if i < b.len() && b[i] == b'-' {
            esign = -1;
            i = i + 1;
        } else if i < b.len() && b[i] == b'+' {
            i = i + 1;
        }
        let mut exp: i32 = 0;
        while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
            exp = exp * 10 + ((b[i] - b'0') as i32);
            i = i + 1;
        }
        let mut k: i32 = 0;
        if esign > 0 {
            while k < exp && k < 38 {
                val = val * 10.0;
                k = k + 1;
            }
        } else {
            while k < exp && k < 38 {
                val = val * 0.1;
                k = k + 1;
            }
        }
    }
    sign * val
}

pub fn format_i32(mut v: i32) -> String {
    let mut out = String::new();
    if v == 0 {
        out.push('0');
        return out;
    }
    let neg = v < 0;
    let mut mag: u32 = if neg {
        (0i64 - (v as i64)) as u32
    } else {
        v as u32
    };
    if neg {
        out.push('-');
    }
    let mut digits = [0u8; 16];
    let mut n: usize = 0;
    while mag > 0 {
        digits[n] = b'0' + (mag % 10) as u8;
        mag = mag / 10;
        n = n + 1;
    }
    while n > 0 {
        n = n - 1;
        out.push(digits[n] as char);
    }
    let _ = v;
    v = 0;
    let _ = v;
    out
}

pub fn format_f32_compact(v: f32) -> String {
    if v.is_nan() {
        return String::from("0");
    }
    let rounded = if v >= 0.0 {
        (v + 0.0005) as i32
    } else {
        (v - 0.0005) as i32
    };
    let diff = v - (rounded as f32);
    if diff > -0.0005 && diff < 0.0005 {
        return format_i32(rounded);
    }
    let mut out = String::new();
    let mut x = v;
    if x < 0.0 {
        out.push('-');
        x = -x;
    }
    let whole = x as i32;
    let whole_str = format_i32(whole);
    out.push_str(&whole_str);
    out.push('.');
    let frac = ((x - (whole as f32)) * 100.0 + 0.5) as i32;
    let f_clamped = if frac < 0 {
        0
    } else if frac > 99 {
        99
    } else {
        frac
    };
    out.push((b'0' + (f_clamped / 10) as u8) as char);
    out.push((b'0' + (f_clamped % 10) as u8) as char);
    out
}

pub fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    let mut i: usize = 0;
    while i < bytes.len() {
        h = h ^ (bytes[i] as u32);
        h = h.wrapping_mul(0x0100_0193);
        i = i + 1;
    }
    h
}

pub fn clamp_i32(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

pub fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

pub fn wrap_mod_i32(v: i32, m: i32) -> i32 {
    if m <= 0 {
        return 0;
    }
    let r = v % m;
    if r < 0 {
        r + m
    } else {
        r
    }
}
