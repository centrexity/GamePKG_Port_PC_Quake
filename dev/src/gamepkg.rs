// LOCAL DEVELOPMENT SHIM ONLY (lives in dev/src/gamepkg.rs, never packed).
// Mirrors the exact GamePKG 0.5.x native-services `client.rs` module injected
// into `quake/source/src/lib.rs` during `gamepkg build`.

use std::collections::BTreeMap;
use std::sync::Mutex;

pub struct LaunchSettings {
    pub fullscreen: Option<bool>,
    pub widescreen: Option<bool>,
    pub render_scale: Option<u8>,
    pub antialiasing: Option<u8>,
    pub texture_lod: Option<u8>,
    pub sharpening_percent: Option<u8>,
    pub widescreen_hud: Option<bool>,
    pub menu_hud_scale: Option<u8>,
}

pub fn launch_settings() -> Result<LaunchSettings, i32> {
    Err(-1)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputEvent {
    pub device: u64,
    pub timestamp_ns: u64,
    pub kind: u32,
    pub code: u32,
    pub x: f32,
    pub y: f32,
    pub contact: u64,
}

pub fn input_events() -> Result<Vec<InputEvent>, i32> {
    Ok(Vec::new())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: u64,
    pub kind: u32,
}

pub static MOCK_SAVE_FILES: Mutex<Option<BTreeMap<String, Vec<u8>>>> = Mutex::new(None);
static MOCK_OPEN_FILES: Mutex<Option<BTreeMap<u64, (String, bool)>>> = Mutex::new(None);
static MOCK_NEXT_HANDLE: Mutex<u64> = Mutex::new(100);
pub static MOCK_SAVE_ENABLED: Mutex<bool> = Mutex::new(false);

pub fn mock_save_reset(enabled: bool) {
    if let Ok(mut e) = MOCK_SAVE_ENABLED.lock() {
        *e = enabled;
    }
    if let Ok(mut files) = MOCK_SAVE_FILES.lock() {
        *files = Some(BTreeMap::new());
    }
    if let Ok(mut open) = MOCK_OPEN_FILES.lock() {
        *open = Some(BTreeMap::new());
    }
}

pub fn grants() -> Result<Vec<Grant>, i32> {
    let mut out = Vec::new();
    if let Ok(e) = MOCK_SAVE_ENABLED.lock() {
        if *e {
            out.push(Grant { id: 200, kind: 2 });
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gamepad {
    pub device: u64,
    pub timestamp_ns: u64,
    pub buttons: u32,
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
    pub left_trigger: u16,
    pub right_trigger: u16,
}

pub fn gamepad(_player: u32) -> Result<Gamepad, i32> {
    Err(-1)
}

pub struct WindowState {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub focused: bool,
    pub closed: bool,
}

pub fn window_state() -> Result<WindowState, i32> {
    Err(-1)
}

pub fn fullscreen(_enabled: bool) -> Result<(), i32> {
    Err(-1)
}

pub fn cursor_visible(_enabled: bool) -> Result<(), i32> {
    Err(-1)
}

pub fn cursor_locked(_enabled: bool) -> Result<(), i32> {
    Err(-1)
}

pub fn monotonic() -> Result<(u64, u64), i32> {
    Err(-1)
}

pub fn wait_until(_deadline: u64, _generation: u64) -> Result<(u64, u64, u32), i32> {
    Err(-1)
}

pub fn diagnostic_bytes(_level: u32, _code: u32, _bytes: &[u8]) -> Result<u64, i32> {
    Ok(0)
}

pub fn file_rom_view(_grant: u64, _start: u64, _length: u64) -> Result<u64, i32> {
    Err(-1)
}

pub fn file_size(handle: u64) -> Result<u64, i32> {
    let open = MOCK_OPEN_FILES.lock().map_err(|_| -3)?;
    let (name, _) = open.as_ref().and_then(|m| m.get(&handle)).ok_or(-1)?.clone();
    drop(open);
    let files = MOCK_SAVE_FILES.lock().map_err(|_| -3)?;
    let data = files.as_ref().and_then(|m| m.get(&name)).ok_or(-1)?;
    Ok(data.len() as u64)
}

pub fn file_open(grant: u64, writable: bool, name: &str) -> Result<u64, i32> {
    if grant != 200 {
        return Err(-4);
    }
    let mut files = MOCK_SAVE_FILES.lock().map_err(|_| -3)?;
    let map = files.get_or_insert_with(BTreeMap::new);
    if !writable && !map.contains_key(name) {
        return Err(-3);
    }
    if writable && !map.contains_key(name) {
        map.insert(name.to_owned(), Vec::new());
    }
    drop(files);
    let mut next = MOCK_NEXT_HANDLE.lock().map_err(|_| -3)?;
    let h = *next;
    *next += 1;
    let mut open = MOCK_OPEN_FILES.lock().map_err(|_| -3)?;
    open.get_or_insert_with(BTreeMap::new).insert(h, (name.to_owned(), writable));
    Ok(h)
}

pub fn file_read(handle: u64, offset: u64, reply: &mut [u8]) -> Result<usize, i32> {
    let open = MOCK_OPEN_FILES.lock().map_err(|_| -3)?;
    let (name, _) = open.as_ref().and_then(|m| m.get(&handle)).ok_or(-1)?.clone();
    drop(open);
    let files = MOCK_SAVE_FILES.lock().map_err(|_| -3)?;
    let data = files.as_ref().and_then(|m| m.get(&name)).ok_or(-1)?;
    let start = offset as usize;
    if start >= data.len() {
        return Ok(0);
    }
    let n = (data.len() - start).min(reply.len());
    reply[..n].copy_from_slice(&data[start..start + n]);
    Ok(n)
}

pub fn file_write(handle: u64, offset: u64, bytes: &[u8]) -> Result<(), i32> {
    let open = MOCK_OPEN_FILES.lock().map_err(|_| -3)?;
    let (name, writable) = open.as_ref().and_then(|m| m.get(&handle)).ok_or(-1)?.clone();
    if !writable {
        return Err(-4);
    }
    drop(open);
    let mut files = MOCK_SAVE_FILES.lock().map_err(|_| -3)?;
    let data = files.get_or_insert_with(BTreeMap::new).entry(name).or_default();
    let end = (offset as usize) + bytes.len();
    if data.len() < end {
        data.resize(end, 0);
    }
    data[offset as usize..end].copy_from_slice(bytes);
    Ok(())
}

pub fn file_sync(_handle: u64) -> Result<(), i32> {
    Ok(())
}

pub fn file_resize(handle: u64, length: u64) -> Result<(), i32> {
    let open = MOCK_OPEN_FILES.lock().map_err(|_| -3)?;
    let (name, writable) = open.as_ref().and_then(|m| m.get(&handle)).ok_or(-1)?.clone();
    if !writable {
        return Err(-4);
    }
    drop(open);
    let mut files = MOCK_SAVE_FILES.lock().map_err(|_| -3)?;
    let data = files.get_or_insert_with(BTreeMap::new).entry(name).or_default();
    data.resize(length as usize, 0);
    Ok(())
}

pub fn file_close(handle: u64) -> Result<(), i32> {
    if let Ok(mut open) = MOCK_OPEN_FILES.lock() {
        if let Some(map) = open.as_mut() {
            map.remove(&handle);
        }
    }
    Ok(())
}

pub fn file_exists(grant: u64, name: &str) -> Result<bool, i32> {
    if grant != 200 {
        return Err(-4);
    }
    let files = MOCK_SAVE_FILES.lock().map_err(|_| -3)?;
    Ok(files.as_ref().is_some_and(|m| m.contains_key(name)))
}

pub fn file_replace(grant: u64, from: &str, to: &str, _durable: bool) -> Result<(), i32> {
    if grant != 200 {
        return Err(-4);
    }
    let mut files = MOCK_SAVE_FILES.lock().map_err(|_| -3)?;
    let map = files.get_or_insert_with(BTreeMap::new);
    let data = map.remove(from).ok_or(-3)?;
    map.insert(to.to_owned(), data);
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct ImageDraw {
    pub image: u64,
    pub rect: [f32; 4],
    pub linear: bool,
    pub shader: Option<u32>,
}

pub fn image_create(width: u32, height: u32, rgba: &[u8]) -> Result<u64, i32> {
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || (width as usize) * (height as usize) * 4 != rgba.len()
    {
        return Err(-1);
    }
    Ok(1)
}

pub fn image_release(_handle: u64) -> Result<(), i32> {
    Ok(())
}

pub fn present(_clear: u32, _draws: &[ImageDraw]) -> Result<(), i32> {
    Ok(())
}

pub static AUDIO_CAPTURE: Mutex<Vec<i16>> = Mutex::new(Vec::new());
pub static AUDIO_SUBMITS: Mutex<u64> = Mutex::new(0);

pub fn audio(samples: &[i16], channels: u32) -> Result<(), i32> {
    if !(channels == 1 || channels == 2)
        || samples.is_empty()
        || samples.len() % (channels as usize) != 0
        || samples.len() > 1600 * (channels as usize)
    {
        return Err(-1);
    }
    if let Ok(mut cap) = AUDIO_CAPTURE.lock() {
        if cap.len() < 60_000_000 {
            cap.extend_from_slice(samples);
        }
        if let Ok(mut n) = AUDIO_SUBMITS.lock() {
            *n = n.wrapping_add(1);
        }
    }
    Ok(())
}

pub fn audio_capture_take() -> (Vec<i16>, u64) {
    let samples = match AUDIO_CAPTURE.lock() {
        Ok(mut cap) => std::mem::take(&mut *cap),
        Err(_) => Vec::new(),
    };
    let submits = match AUDIO_SUBMITS.lock() {
        Ok(mut n) => {
            let v = *n;
            *n = 0;
            v
        }
        Err(_) => 0,
    };
    (samples, submits)
}

// Network mock (GamePKG operation 50 UDP bind/recv/send/local_addr/close).
pub static MOCK_NET_ALLOWED: Mutex<bool> = Mutex::new(false);

struct MockUdpSocket {
    port: u16,
    inbox: Vec<([u8; 32], Vec<u8>)>,
}

static MOCK_UDP_SOCKETS: Mutex<Option<BTreeMap<u32, MockUdpSocket>>> = Mutex::new(None);
static MOCK_UDP_NEXT_ID: Mutex<u32> = Mutex::new(1);

pub fn mock_net_reset(allowed: bool) {
    if let Ok(mut a) = MOCK_NET_ALLOWED.lock() {
        *a = allowed;
    }
    if let Ok(mut s) = MOCK_UDP_SOCKETS.lock() {
        *s = Some(BTreeMap::new());
    }
    if let Ok(mut n) = MOCK_UDP_NEXT_ID.lock() {
        *n = 1;
    }
}

fn encode_v4_peer(ip: [u8; 4], port: u16) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = 4;
    out[2] = (port & 0xff) as u8;
    out[3] = (port >> 8) as u8;
    out[4] = ip[0];
    out[5] = ip[1];
    out[6] = ip[2];
    out[7] = ip[3];
    out
}

pub fn network(operation: u32, request: &[u8], reply: &mut [u8]) -> Result<usize, i32> {
    let allowed = MOCK_NET_ALLOWED.lock().map(|g| *g).unwrap_or(false);
    if !allowed {
        return Err(-4);
    }
    match operation {
        // Close handle
        8 => {
            if request.len() != 4 {
                return Err(-1);
            }
            let id = u32::from_le_bytes([request[0], request[1], request[2], request[3]]);
            let mut map = MOCK_UDP_SOCKETS.lock().map_err(|_| -3)?;
            map.get_or_insert_with(BTreeMap::new).remove(&id);
            Ok(0)
        }
        // UDP bind (numeric "ip:port")
        10 => {
            if reply.len() < 4 {
                return Err(-1);
            }
            let addr_str = std::str::from_utf8(request).map_err(|_| -1)?;
            let port_str = addr_str.rsplit(':').next().ok_or(-1)?;
            let mut port: u16 = port_str.parse().map_err(|_| -1)?;
            let mut map = MOCK_UDP_SOCKETS.lock().map_err(|_| -3)?;
            let m = map.get_or_insert_with(BTreeMap::new);
            let mut next = MOCK_UDP_NEXT_ID.lock().map_err(|_| -3)?;
            let id = *next;
            *next += 1;
            if port == 0 {
                port = 40000 + (id as u16);
            }
            m.insert(id, MockUdpSocket { port, inbox: Vec::new() });
            reply[..4].copy_from_slice(&id.to_le_bytes());
            Ok(4)
        }
        // UDP recv_from
        11 => {
            if request.len() != 4 || reply.len() < 32 {
                return Err(-1);
            }
            let id = u32::from_le_bytes([request[0], request[1], request[2], request[3]]);
            let mut map = MOCK_UDP_SOCKETS.lock().map_err(|_| -3)?;
            let sock = map.get_or_insert_with(BTreeMap::new).get_mut(&id).ok_or(-3)?;
            if sock.inbox.is_empty() {
                return Err(-2); // Busy / WouldBlock
            }
            let (peer, data) = sock.inbox.remove(0);
            if 32 + data.len() > reply.len() {
                sock.inbox.insert(0, (peer, data));
                return Err(-1);
            }
            reply[..32].copy_from_slice(&peer);
            reply[32..32 + data.len()].copy_from_slice(&data);
            Ok(32 + data.len())
        }
        // UDP send_to
        12 => {
            if request.len() < 36 || reply.len() < 4 {
                return Err(-1);
            }
            let id = u32::from_le_bytes([request[0], request[1], request[2], request[3]]);
            let dst_port = u16::from_le_bytes([request[6], request[7]]);
            let payload = request[36..].to_vec();
            let mut map = MOCK_UDP_SOCKETS.lock().map_err(|_| -3)?;
            let m = map.get_or_insert_with(BTreeMap::new);
            let src_port = m.get(&id).ok_or(-3)?.port;
            let src_peer = encode_v4_peer([127, 0, 0, 1], src_port);
            for (_, sock) in m.iter_mut() {
                if sock.port == dst_port {
                    sock.inbox.push((src_peer, payload.clone()));
                    break;
                }
            }
            let n = payload.len() as u32;
            reply[..4].copy_from_slice(&n.to_le_bytes());
            Ok(4)
        }
        // Local addr query
        13 => {
            if request.len() != 4 || reply.len() < 32 {
                return Err(-1);
            }
            let id = u32::from_le_bytes([request[0], request[1], request[2], request[3]]);
            let map = MOCK_UDP_SOCKETS.lock().map_err(|_| -3)?;
            let sock = map.as_ref().and_then(|m| m.get(&id)).ok_or(-3)?;
            let peer = encode_v4_peer([127, 0, 0, 1], sock.port);
            reply[..32].copy_from_slice(&peer);
            Ok(32)
        }
        _ => Err(-5),
    }
}

// Compile-time SIMD helpers mirroring engines/native-services/client.rs.
pub fn simd_u32x4_add(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    [
        a[0].wrapping_add(b[0]),
        a[1].wrapping_add(b[1]),
        a[2].wrapping_add(b[2]),
        a[3].wrapping_add(b[3]),
    ]
}

pub fn simd_u32x8_add(a: [u32; 8], b: [u32; 8]) -> [u32; 8] {
    [
        a[0].wrapping_add(b[0]),
        a[1].wrapping_add(b[1]),
        a[2].wrapping_add(b[2]),
        a[3].wrapping_add(b[3]),
        a[4].wrapping_add(b[4]),
        a[5].wrapping_add(b[5]),
        a[6].wrapping_add(b[6]),
        a[7].wrapping_add(b[7]),
    ]
}

pub fn simd_u32x4_shl(v: [u32; 4], bits: u32) -> [u32; 4] {
    let s = bits & 31;
    [v[0] << s, v[1] << s, v[2] << s, v[3] << s]
}

pub fn simd_u32x4_shr(v: [u32; 4], bits: u32) -> [u32; 4] {
    let s = bits & 31;
    [v[0] >> s, v[1] >> s, v[2] >> s, v[3] >> s]
}

pub fn simd_u32x8_shl(v: [u32; 8], bits: u32) -> [u32; 8] {
    let s = bits & 31;
    [
        v[0] << s,
        v[1] << s,
        v[2] << s,
        v[3] << s,
        v[4] << s,
        v[5] << s,
        v[6] << s,
        v[7] << s,
    ]
}

pub fn simd_u32x8_shr(v: [u32; 8], bits: u32) -> [u32; 8] {
    let s = bits & 31;
    [
        v[0] >> s,
        v[1] >> s,
        v[2] >> s,
        v[3] >> s,
        v[4] >> s,
        v[5] >> s,
        v[6] >> s,
        v[7] >> s,
    ]
}

pub fn simd_f32x4_add(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

pub fn simd_f32x4_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

pub fn simd_f32x4_mul_add(a: [f32; 4], b: [f32; 4], c: [f32; 4]) -> [f32; 4] {
    [
        a[0] * b[0] + c[0],
        a[1] * b[1] + c[1],
        a[2] * b[2] + c[2],
        a[3] * b[3] + c[3],
    ]
}

pub fn simd_f32x8_add(a: [f32; 8], b: [f32; 8]) -> [f32; 8] {
    [
        a[0] + b[0],
        a[1] + b[1],
        a[2] + b[2],
        a[3] + b[3],
        a[4] + b[4],
        a[5] + b[5],
        a[6] + b[6],
        a[7] + b[7],
    ]
}

pub fn simd_f32x8_mul(a: [f32; 8], b: [f32; 8]) -> [f32; 8] {
    [
        a[0] * b[0],
        a[1] * b[1],
        a[2] * b[2],
        a[3] * b[3],
        a[4] * b[4],
        a[5] * b[5],
        a[6] * b[6],
        a[7] * b[7],
    ]
}

pub fn simd_f32x8_mul_add(a: [f32; 8], b: [f32; 8], c: [f32; 8]) -> [f32; 8] {
    [
        a[0] * b[0] + c[0],
        a[1] * b[1] + c[1],
        a[2] * b[2] + c[2],
        a[3] * b[3] + c[3],
        a[4] * b[4] + c[4],
        a[5] * b[5] + c[5],
        a[6] * b[6] + c[6],
        a[7] * b[7] + c[7],
    ]
}

pub fn simd_f32x8_abs(v: [f32; 8]) -> [f32; 8] {
    [
        v[0].abs(),
        v[1].abs(),
        v[2].abs(),
        v[3].abs(),
        v[4].abs(),
        v[5].abs(),
        v[6].abs(),
        v[7].abs(),
    ]
}

pub fn simd_f32x8_neg(v: [f32; 8]) -> [f32; 8] {
    [-v[0], -v[1], -v[2], -v[3], -v[4], -v[5], -v[6], -v[7]]
}

pub fn simd_f32x8_sum(v: [f32; 8]) -> f32 {
    let mut total = v[0];
    for lane in &v[1..] {
        total += *lane;
    }
    total
}

pub fn simd_f32x8_dot(a: [f32; 8], b: [f32; 8]) -> f32 {
    simd_f32x8_sum(simd_f32x8_mul(a, b))
}

pub fn simd_f32x8_min(v: [f32; 8]) -> f32 {
    let mut m = v[0];
    for &x in &v[1..] {
        if x.is_nan() || m.is_nan() {
            return f32::NAN;
        }
        if x < m {
            m = x;
        }
    }
    m
}

pub fn simd_f32x8_max(v: [f32; 8]) -> f32 {
    let mut m = v[0];
    for &x in &v[1..] {
        if x.is_nan() || m.is_nan() {
            return f32::NAN;
        }
        if x > m {
            m = x;
        }
    }
    m
}
