// Quake Protocol v15 message serializer/parser and .dem demo reader/player
// (protocol.h, common.c MSG_*, cl_parse.c, cl_demo.c).

use crate::qmath::{read_f32_le, read_i16_le, read_i32_le};

pub const PROTOCOL_VERSION: i32 = 15;
pub const DEFAULT_VIEWHEIGHT: i32 = 22;

// Entity delta update flags (protocol.h).
pub const U_MOREBITS: u16 = 1 << 0;
pub const U_ORIGIN1: u16 = 1 << 1;
pub const U_ORIGIN2: u16 = 1 << 2;
pub const U_ORIGIN3: u16 = 1 << 3;
pub const U_ANGLE2: u16 = 1 << 4;
pub const U_NOLERP: u16 = 1 << 5;
pub const U_FRAME: u16 = 1 << 6;
pub const U_SIGNAL: u16 = 1 << 7;
pub const U_ANGLE1: u16 = 1 << 8;
pub const U_ANGLE3: u16 = 1 << 9;
pub const U_MODEL: u16 = 1 << 10;
pub const U_COLORMAP: u16 = 1 << 11;
pub const U_SKIN: u16 = 1 << 12;
pub const U_EFFECTS: u16 = 1 << 13;
pub const U_LONGENTITY: u16 = 1 << 14;

// Clientdata flags (protocol.h).
pub const SU_VIEWHEIGHT: u16 = 1 << 0;
pub const SU_IDEALPITCH: u16 = 1 << 1;
pub const SU_PUNCH1: u16 = 1 << 2;
pub const SU_PUNCH2: u16 = 1 << 3;
pub const SU_PUNCH3: u16 = 1 << 4;
pub const SU_VELOCITY1: u16 = 1 << 5;
pub const SU_VELOCITY2: u16 = 1 << 6;
pub const SU_VELOCITY3: u16 = 1 << 7;
pub const SU_ITEMS: u16 = 1 << 9;
pub const SU_ONGROUND: u16 = 1 << 10;
pub const SU_INWATER: u16 = 1 << 11;
pub const SU_WEAPONFRAME: u16 = 1 << 12;
pub const SU_ARMOR: u16 = 1 << 13;
pub const SU_WEAPON: u16 = 1 << 14;

// Sound message flags.
pub const SND_VOLUME: u8 = 1 << 0;
pub const SND_ATTENUATION: u8 = 1 << 1;
pub const SND_LOOPING: u8 = 1 << 2;

// Server-to-client commands (protocol.h).
pub const SVC_BAD: u8 = 0;
pub const SVC_NOP: u8 = 1;
pub const SVC_DISCONNECT: u8 = 2;
pub const SVC_UPDATESTAT: u8 = 3;
pub const SVC_VERSION: u8 = 4;
pub const SVC_SETVIEW: u8 = 5;
pub const SVC_SOUND: u8 = 6;
pub const SVC_TIME: u8 = 7;
pub const SVC_PRINT: u8 = 8;
pub const SVC_STUFFTEXT: u8 = 9;
pub const SVC_SETANGLE: u8 = 10;
pub const SVC_SERVERINFO: u8 = 11;
pub const SVC_LIGHTSTYLE: u8 = 12;
pub const SVC_UPDATENAME: u8 = 13;
pub const SVC_UPDATEFRAGS: u8 = 14;
pub const SVC_CLIENTDATA: u8 = 15;
pub const SVC_STOPSOUND: u8 = 16;
pub const SVC_UPDATECOLORS: u8 = 17;
pub const SVC_PARTICLE: u8 = 18;
pub const SVC_DAMAGE: u8 = 19;
pub const SVC_SPAWNSTATIC: u8 = 20;
pub const SVC_SPAWNBASELINE: u8 = 22;
pub const SVC_TEMP_ENTITY: u8 = 23;
pub const SVC_SETPAUSE: u8 = 24;
pub const SVC_SIGNONNUM: u8 = 25;
pub const SVC_CENTERPRINT: u8 = 26;
pub const SVC_KILLEDMONSTER: u8 = 27;
pub const SVC_FOUNDSECRET: u8 = 28;
pub const SVC_SPAWNSTATICSOUND: u8 = 29;
pub const SVC_INTERMISSION: u8 = 30;
pub const SVC_FINALE: u8 = 31;
pub const SVC_CDTRACK: u8 = 32;
pub const SVC_SELLSCREEN: u8 = 33;
pub const SVC_CUTSCENE: u8 = 34;

// Client-to-server commands.
pub const CLC_BAD: u8 = 0;
pub const CLC_NOP: u8 = 1;
pub const CLC_DISCONNECT: u8 = 2;
pub const CLC_MOVE: u8 = 3;
pub const CLC_STRINGCMD: u8 = 4;

// Temp entity types.
pub const TE_SPIKE: u8 = 0;
pub const TE_SUPERSPIKE: u8 = 1;
pub const TE_GUNSHOT: u8 = 2;
pub const TE_EXPLOSION: u8 = 3;
pub const TE_TAREXPLOSION: u8 = 4;
pub const TE_LIGHTNING1: u8 = 5;
pub const TE_LIGHTNING2: u8 = 6;
pub const TE_WIZSPIKE: u8 = 7;
pub const TE_KNIGHTSPIKE: u8 = 8;
pub const TE_LIGHTNING3: u8 = 9;
pub const TE_LAVASPLASH: u8 = 10;
pub const TE_TELEPORT: u8 = 11;
pub const TE_EXPLOSION2: u8 = 12;
pub const TE_BEAM: u8 = 13;

// Player stat indices (quakedef.h).
pub const STAT_HEALTH: usize = 0;
pub const STAT_FRAGS: usize = 1;
pub const STAT_WEAPON: usize = 2;
pub const STAT_AMMO: usize = 3;
pub const STAT_ARMOR: usize = 4;
pub const STAT_WEAPONFRAME: usize = 5;
pub const STAT_SHELLS: usize = 6;
pub const STAT_NAILS: usize = 7;
pub const STAT_ROCKETS: usize = 8;
pub const STAT_CELLS: usize = 9;
pub const STAT_ACTIVEWEAPON: usize = 10;
pub const STAT_TOTALSECRETS: usize = 11;
pub const STAT_TOTALMONSTERS: usize = 12;
pub const STAT_SECRETS: usize = 13;
pub const STAT_MONSTERS: usize = 14;
pub const MAX_CL_STATS: usize = 32;

// Item/weapon bitmasks (quakedef.h).
pub const IT_SHOTGUN: u32 = 1;
pub const IT_SUPER_SHOTGUN: u32 = 2;
pub const IT_NAILGUN: u32 = 4;
pub const IT_SUPER_NAILGUN: u32 = 8;
pub const IT_GRENADE_LAUNCHER: u32 = 16;
pub const IT_ROCKET_LAUNCHER: u32 = 32;
pub const IT_LIGHTNING: u32 = 64;
pub const IT_AXE: u32 = 4096;
pub const IT_ARMOR1: u32 = 8192;
pub const IT_ARMOR2: u32 = 16384;
pub const IT_ARMOR3: u32 = 32768;
pub const IT_KEY1: u32 = 131072;
pub const IT_KEY2: u32 = 262144;
pub const IT_INVISIBILITY: u32 = 524288;
pub const IT_INVULNERABILITY: u32 = 1048576;
pub const IT_SUIT: u32 = 2097152;
pub const IT_QUAD: u32 = 4194304;

pub struct MsgWriter {
    pub bytes: Vec<u8>,
}

impl MsgWriter {
    pub fn new() -> MsgWriter {
        MsgWriter { bytes: Vec::new() }
    }

    pub fn write_byte(&mut self, v: u8) {
        self.bytes.push(v);
    }

    pub fn write_char(&mut self, v: i8) {
        self.bytes.push(v as u8);
    }

    pub fn write_short(&mut self, v: i16) {
        self.bytes.extend_from_slice(&i16::to_le_bytes(v));
    }

    pub fn write_long(&mut self, v: i32) {
        self.bytes.extend_from_slice(&i32::to_le_bytes(v));
    }

    pub fn write_float(&mut self, v: f32) {
        self.bytes.extend_from_slice(&f32::to_le_bytes(v));
    }

    pub fn write_coord(&mut self, v: f32) {
        self.write_short((v * 8.0) as i16);
    }

    pub fn write_angle(&mut self, v: f32) {
        let a = (((v * 256.0) / 360.0) as i32) & 255;
        self.write_byte(a as u8);
    }

    pub fn write_string(&mut self, text: &str) {
        self.bytes.extend_from_slice(text.as_bytes());
        self.bytes.push(0);
    }
}

pub struct MsgReader<'a> {
    pub bytes: &'a [u8],
    pub pos: usize,
    pub badread: bool,
}

impl<'a> MsgReader<'a> {
    pub fn new(bytes: &'a [u8]) -> MsgReader<'a> {
        MsgReader {
            bytes: bytes,
            pos: 0,
            badread: false,
        }
    }

    pub fn remaining(&self) -> usize {
        if self.pos >= self.bytes.len() {
            0
        } else {
            self.bytes.len() - self.pos
        }
    }

    pub fn read_byte(&mut self) -> i32 {
        if self.pos >= self.bytes.len() {
            self.badread = true;
            return -1;
        }
        let b = self.bytes[self.pos] as i32;
        self.pos = self.pos + 1;
        b
    }

    pub fn read_char(&mut self) -> i32 {
        if self.pos >= self.bytes.len() {
            self.badread = true;
            return -1;
        }
        let b = (self.bytes[self.pos] as i8) as i32;
        self.pos = self.pos + 1;
        b
    }

    pub fn read_short(&mut self) -> i32 {
        if self.pos + 2 > self.bytes.len() {
            self.badread = true;
            return -1;
        }
        let v = i16::from_le_bytes([self.bytes[self.pos], self.bytes[self.pos + 1]]) as i32;
        self.pos = self.pos + 2;
        v
    }

    pub fn read_long(&mut self) -> i32 {
        if self.pos + 4 > self.bytes.len() {
            self.badread = true;
            return -1;
        }
        let v = i32::from_le_bytes([
            self.bytes[self.pos],
            self.bytes[self.pos + 1],
            self.bytes[self.pos + 2],
            self.bytes[self.pos + 3],
        ]);
        self.pos = self.pos + 4;
        v
    }

    pub fn read_float(&mut self) -> f32 {
        if self.pos + 4 > self.bytes.len() {
            self.badread = true;
            return 0.0;
        }
        let v = f32::from_le_bytes([
            self.bytes[self.pos],
            self.bytes[self.pos + 1],
            self.bytes[self.pos + 2],
            self.bytes[self.pos + 3],
        ]);
        self.pos = self.pos + 4;
        v
    }

    pub fn read_coord(&mut self) -> f32 {
        (self.read_short() as f32) * 0.125
    }

    pub fn read_angle(&mut self) -> f32 {
        (self.read_char() as f32) * (360.0 / 256.0)
    }

    pub fn read_string(&mut self) -> String {
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos = self.pos + 1;
            if b == 0 {
                break;
            }
            out.push(b as char);
        }
        out
    }
}

pub struct EntityBaseline {
    pub modelindex: u8,
    pub frame: u8,
    pub colormap: u8,
    pub skin: u8,
    pub effects: u8,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
}

impl EntityBaseline {
    pub fn zero() -> EntityBaseline {
        EntityBaseline {
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skin: 0,
            effects: 0,
            origin: [0.0, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
        }
    }

    pub fn clone_baseline(&self) -> EntityBaseline {
        EntityBaseline {
            modelindex: self.modelindex,
            frame: self.frame,
            colormap: self.colormap,
            skin: self.skin,
            effects: self.effects,
            origin: self.origin,
            angles: self.angles,
        }
    }
}

pub struct ClientEntity {
    pub baseline: EntityBaseline,
    pub modelindex: u8,
    pub frame: u8,
    pub colormap: u8,
    pub skin: u8,
    pub effects: u8,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub msg_origins: [[f32; 3]; 2],
    pub msg_angles: [[f32; 3]; 2],
    pub msgtime: f32,
    pub active: bool,
}

impl ClientEntity {
    pub fn zero() -> ClientEntity {
        ClientEntity {
            baseline: EntityBaseline::zero(),
            modelindex: 0,
            frame: 0,
            colormap: 0,
            skin: 0,
            effects: 0,
            origin: [0.0, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
            msg_origins: [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
            msg_angles: [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
            msgtime: 0.0,
            active: false,
        }
    }
}

// Quake .dem demo packet & player (cl_demo.c).
pub struct DemoPacket {
    pub viewangles: [f32; 3],
    pub payload_offset: usize,
    pub payload_len: usize,
}

pub struct DemoPlayer {
    pub active: bool,
    pub finished: bool,
    pub cd_track: i32,
    pub data: Vec<u8>,
    pub packets: Vec<DemoPacket>,
    pub cursor: usize,
}

impl DemoPlayer {
    pub fn empty() -> DemoPlayer {
        DemoPlayer {
            active: false,
            finished: false,
            cd_track: -1,
            data: Vec::new(),
            packets: Vec::new(),
            cursor: 0,
        }
    }

    pub fn load(raw: Vec<u8>) -> Option<DemoPlayer> {
        if raw.is_empty() {
            return None;
        }
        // First line is ASCII CD track number terminated by '\n' (e.g. "-1\n" or "2\n").
        let mut pos: usize = 0;
        let mut neg = false;
        let mut track: i32 = 0;
        let mut saw_nl = false;
        while pos < raw.len() {
            let b = raw[pos];
            pos = pos + 1;
            if b == b'\n' {
                saw_nl = true;
                break;
            }
            if b == b'-' {
                neg = true;
            } else if b >= b'0' && b <= b'9' {
                track = track * 10 + ((b - b'0') as i32);
            }
        }
        if !saw_nl {
            return None;
        }
        if neg {
            track = -track;
        }

        let mut packets = Vec::new();
        while pos + 16 <= raw.len() {
            let pkt_len = match read_i32_le(&raw, pos) {
                Some(v) => v,
                None => break,
            };
            if pkt_len < 0 {
                break;
            }
            let plen = pkt_len as usize;
            let a0 = read_f32_le(&raw, pos + 4).unwrap_or(0.0);
            let a1 = read_f32_le(&raw, pos + 8).unwrap_or(0.0);
            let a2 = read_f32_le(&raw, pos + 12).unwrap_or(0.0);
            pos = pos + 16;
            if pos + plen > raw.len() {
                break;
            }
            packets.push(DemoPacket {
                viewangles: [a0, a1, a2],
                payload_offset: pos,
                payload_len: plen,
            });
            pos = pos + plen;
        }

        if packets.is_empty() {
            return None;
        }

        Some(DemoPlayer {
            active: true,
            finished: false,
            cd_track: track,
            data: raw,
            packets: packets,
            cursor: 0,
        })
    }

    pub fn next_packet(&mut self) -> Option<([f32; 3], &[u8])> {
        if !self.active || self.cursor >= self.packets.len() {
            self.finished = true;
            self.active = false;
            return None;
        }
        let p = &self.packets[self.cursor];
        self.cursor = self.cursor + 1;
        let end = p.payload_offset + p.payload_len;
        Some((p.viewangles, &self.data[p.payload_offset..end]))
    }
}

pub fn write_entity_baseline(w: &mut MsgWriter, ent_num: u16, base: &EntityBaseline) {
    w.write_byte(SVC_SPAWNBASELINE);
    w.write_short(ent_num as i16);
    w.write_byte(base.modelindex);
    w.write_byte(base.frame);
    w.write_byte(base.colormap);
    w.write_byte(base.skin);
    let mut i: usize = 0;
    while i < 3 {
        w.write_coord(base.origin[i]);
        w.write_angle(base.angles[i]);
        i = i + 1;
    }
}

pub fn write_entity_update(
    w: &mut MsgWriter,
    ent_num: u16,
    base: &EntityBaseline,
    cur: &EntityBaseline,
) {
    let mut bits: u16 = U_SIGNAL;
    if ent_num >= 256 {
        bits = bits | U_LONGENTITY;
    }
    if cur.modelindex != base.modelindex {
        bits = bits | U_MODEL;
    }
    if cur.frame != base.frame {
        bits = bits | U_FRAME;
    }
    if cur.colormap != base.colormap {
        bits = bits | U_COLORMAP;
    }
    if cur.skin != base.skin {
        bits = bits | U_SKIN;
    }
    if cur.effects != base.effects {
        bits = bits | U_EFFECTS;
    }
    if (cur.origin[0] - base.origin[0]).abs() > 0.125 {
        bits = bits | U_ORIGIN1;
    }
    if (cur.origin[1] - base.origin[1]).abs() > 0.125 {
        bits = bits | U_ORIGIN2;
    }
    if (cur.origin[2] - base.origin[2]).abs() > 0.125 {
        bits = bits | U_ORIGIN3;
    }
    if (cur.angles[0] - base.angles[0]).abs() > 0.5 {
        bits = bits | U_ANGLE1;
    }
    if (cur.angles[1] - base.angles[1]).abs() > 0.5 {
        bits = bits | U_ANGLE2;
    }
    if (cur.angles[2] - base.angles[2]).abs() > 0.5 {
        bits = bits | U_ANGLE3;
    }
    if bits >= 256 {
        bits = bits | U_MOREBITS;
    }
    w.write_byte((bits & 255) as u8);
    if (bits & U_MOREBITS) != 0 {
        w.write_byte((bits >> 8) as u8);
    }
    if (bits & U_LONGENTITY) != 0 {
        w.write_short(ent_num as i16);
    } else {
        w.write_byte(ent_num as u8);
    }
    if (bits & U_MODEL) != 0 {
        w.write_byte(cur.modelindex);
    }
    if (bits & U_FRAME) != 0 {
        w.write_byte(cur.frame);
    }
    if (bits & U_COLORMAP) != 0 {
        w.write_byte(cur.colormap);
    }
    if (bits & U_SKIN) != 0 {
        w.write_byte(cur.skin);
    }
    if (bits & U_EFFECTS) != 0 {
        w.write_byte(cur.effects);
    }
    if (bits & U_ORIGIN1) != 0 {
        w.write_coord(cur.origin[0]);
    }
    if (bits & U_ANGLE1) != 0 {
        w.write_angle(cur.angles[0]);
    }
    if (bits & U_ORIGIN2) != 0 {
        w.write_coord(cur.origin[1]);
    }
    if (bits & U_ANGLE2) != 0 {
        w.write_angle(cur.angles[1]);
    }
    if (bits & U_ORIGIN3) != 0 {
        w.write_coord(cur.origin[2]);
    }
    if (bits & U_ANGLE3) != 0 {
        w.write_angle(cur.angles[2]);
    }
}

pub fn read_baseline(r: &mut MsgReader) -> EntityBaseline {
    let mut b = EntityBaseline::zero();
    b.modelindex = r.read_byte() as u8;
    b.frame = r.read_byte() as u8;
    b.colormap = r.read_byte() as u8;
    b.skin = r.read_byte() as u8;
    let mut i: usize = 0;
    while i < 3 {
        b.origin[i] = r.read_coord();
        b.angles[i] = r.read_angle();
        i = i + 1;
    }
    b
}

pub fn read_short_from_slice(data: &[u8], ofs: usize) -> i16 {
    read_i16_le(data, ofs).unwrap_or(0)
}
