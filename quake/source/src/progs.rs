// QuakeC (progs.dat v6) binary loader, safe bounds-checked bytecode VM,
// entity/global storage, BSP entity lump spawner, and builtin dispatcher
// (pr_comp.h, progdefs.q1, pr_edict.c, pr_exec.c, pr_cmds.c).

use crate::bsp::{BspModel, CONTENTS_EMPTY};
use crate::physics::{
    hull_point_contents, sv_check_bottom, sv_move, sv_move_to_goal, sv_movestep, FL_NOTARGET,
    MOVE_NOMONSTERS, MOVE_NORMAL,
};
use crate::qmath::{
    angle_vectors, anglemod, ascii_eq_ignore_case, cstr_from_fixed, format_f32_compact,
    parse_f32_simple, read_i16_le, read_i32_le, read_u16_le, vec3_dot, vec3_length,
    vec3_normalize, vec3_sub, vectoangles, RAD2DEG,
};

pub const PROG_VERSION: i32 = 6;
pub const PROGHEADER_CRC: i32 = 5927;
pub const MAX_EDICTS: usize = 600;
pub const MAX_STACK_DEPTH: usize = 32;
pub const LOCALSTACK_SIZE: usize = 2048;
pub const MAX_EXEC_STEPS: usize = 200_000;

pub const OFS_NULL: usize = 0;
pub const OFS_RETURN: usize = 1;
pub const OFS_PARM0: usize = 4;
pub const OFS_PARM1: usize = 7;
pub const OFS_PARM2: usize = 10;
pub const OFS_PARM3: usize = 13;
pub const OFS_PARM4: usize = 16;
pub const OFS_PARM5: usize = 19;
pub const OFS_PARM6: usize = 22;
pub const OFS_PARM7: usize = 25;
pub const RESERVED_OFS: usize = 28;

pub const EV_VOID: u16 = 0;
pub const EV_STRING: u16 = 1;
pub const EV_FLOAT: u16 = 2;
pub const EV_VECTOR: u16 = 3;
pub const EV_ENTITY: u16 = 4;
pub const EV_FIELD: u16 = 5;
pub const EV_FUNCTION: u16 = 6;
pub const EV_POINTER: u16 = 7;
pub const DEF_SAVEGLOBAL: u16 = 1 << 15;

// QuakeC opcodes (pr_comp.h).
pub const OP_DONE: u16 = 0;
pub const OP_MUL_F: u16 = 1;
pub const OP_MUL_V: u16 = 2;
pub const OP_MUL_FV: u16 = 3;
pub const OP_MUL_VF: u16 = 4;
pub const OP_DIV_F: u16 = 5;
pub const OP_ADD_F: u16 = 6;
pub const OP_ADD_V: u16 = 7;
pub const OP_SUB_F: u16 = 8;
pub const OP_SUB_V: u16 = 9;
pub const OP_EQ_F: u16 = 10;
pub const OP_EQ_V: u16 = 11;
pub const OP_EQ_S: u16 = 12;
pub const OP_EQ_E: u16 = 13;
pub const OP_EQ_FNC: u16 = 14;
pub const OP_NE_F: u16 = 15;
pub const OP_NE_V: u16 = 16;
pub const OP_NE_S: u16 = 17;
pub const OP_NE_E: u16 = 18;
pub const OP_NE_FNC: u16 = 19;
pub const OP_LE: u16 = 20;
pub const OP_GE: u16 = 21;
pub const OP_LT: u16 = 22;
pub const OP_GT: u16 = 23;
pub const OP_LOAD_F: u16 = 24;
pub const OP_LOAD_V: u16 = 25;
pub const OP_LOAD_S: u16 = 26;
pub const OP_LOAD_ENT: u16 = 27;
pub const OP_LOAD_FLD: u16 = 28;
pub const OP_LOAD_FNC: u16 = 29;
pub const OP_ADDRESS: u16 = 30;
pub const OP_STORE_F: u16 = 31;
pub const OP_STORE_V: u16 = 32;
pub const OP_STORE_S: u16 = 33;
pub const OP_STORE_ENT: u16 = 34;
pub const OP_STORE_FLD: u16 = 35;
pub const OP_STORE_FNC: u16 = 36;
pub const OP_STOREP_F: u16 = 37;
pub const OP_STOREP_V: u16 = 38;
pub const OP_STOREP_S: u16 = 39;
pub const OP_STOREP_ENT: u16 = 40;
pub const OP_STOREP_FLD: u16 = 41;
pub const OP_STOREP_FNC: u16 = 42;
pub const OP_RETURN: u16 = 43;
pub const OP_NOT_F: u16 = 44;
pub const OP_NOT_V: u16 = 45;
pub const OP_NOT_S: u16 = 46;
pub const OP_NOT_ENT: u16 = 47;
pub const OP_NOT_FNC: u16 = 48;
pub const OP_IF: u16 = 49;
pub const OP_IFNOT: u16 = 50;
pub const OP_CALL0: u16 = 51;
pub const OP_CALL1: u16 = 52;
pub const OP_CALL2: u16 = 53;
pub const OP_CALL3: u16 = 54;
pub const OP_CALL4: u16 = 55;
pub const OP_CALL5: u16 = 56;
pub const OP_CALL6: u16 = 57;
pub const OP_CALL7: u16 = 58;
pub const OP_CALL8: u16 = 59;
pub const OP_STATE: u16 = 60;
pub const OP_GOTO: u16 = 61;
pub const OP_AND: u16 = 62;
pub const OP_OR: u16 = 63;
pub const OP_BITAND: u16 = 64;
pub const OP_BITOR: u16 = 65;

// Standard Quake 1 globalvars_t 32-bit word offsets (progdefs.q1).
pub const GL_SELF: usize = 28;
pub const GL_OTHER: usize = 29;
pub const GL_WORLD: usize = 30;
pub const GL_TIME: usize = 31;
pub const GL_FRAMETIME: usize = 32;
pub const GL_FORCE_RETOUCH: usize = 33;
pub const GL_MAPNAME: usize = 34;
pub const GL_DEATHMATCH: usize = 35;
pub const GL_COOP: usize = 36;
pub const GL_TEAMPLAY: usize = 37;
pub const GL_SERVERFLAGS: usize = 38;
pub const GL_TOTAL_SECRETS: usize = 39;
pub const GL_TOTAL_MONSTERS: usize = 40;
pub const GL_FOUND_SECRETS: usize = 41;
pub const GL_KILLED_MONSTERS: usize = 42;
pub const GL_PARM1: usize = 43;
pub const GL_V_FORWARD: usize = 59;
pub const GL_V_UP: usize = 62;
pub const GL_V_RIGHT: usize = 65;
pub const GL_TRACE_ALLSOLID: usize = 68;
pub const GL_TRACE_STARTSOLID: usize = 69;
pub const GL_TRACE_FRACTION: usize = 70;
pub const GL_TRACE_ENDPOS: usize = 71;
pub const GL_TRACE_PLANE_NORMAL: usize = 74;
pub const GL_TRACE_PLANE_DIST: usize = 77;
pub const GL_TRACE_ENT: usize = 78;
pub const GL_TRACE_INOPEN: usize = 79;
pub const GL_TRACE_INWATER: usize = 80;
pub const GL_MSG_ENTITY: usize = 81;
pub const GL_MAIN: usize = 82;
pub const GL_STARTFRAME: usize = 83;
pub const GL_PLAYERPRETHINK: usize = 84;
pub const GL_PLAYERPOSTTHINK: usize = 85;
pub const GL_CLIENTKILL: usize = 86;
pub const GL_CLIENTCONNECT: usize = 87;
pub const GL_PUTCLIENTINSERVER: usize = 88;
pub const GL_CLIENTDISCONNECT: usize = 89;
pub const GL_SETNEWPARMS: usize = 90;
pub const GL_SETCHANGEPARMS: usize = 91;

// Standard Quake 1 entvars_t 32-bit word offsets (progdefs.q1).
pub const EV_MODELINDEX: usize = 0;
pub const EV_ABSMIN: usize = 1;
pub const EV_ABSMAX: usize = 4;
pub const EV_LTIME: usize = 7;
pub const EV_MOVETYPE: usize = 8;
pub const EV_SOLID: usize = 9;
pub const EV_ORIGIN: usize = 10;
pub const EV_OLDORIGIN: usize = 13;
pub const EV_VELOCITY: usize = 16;
pub const EV_ANGLES: usize = 19;
pub const EV_AVELOCITY: usize = 22;
pub const EV_PUNCHANGLE: usize = 25;
pub const EV_CLASSNAME: usize = 28;
pub const EV_MODEL: usize = 29;
pub const EV_FRAME: usize = 30;
pub const EV_SKIN: usize = 31;
pub const EV_EFFECTS: usize = 32;
pub const EV_MINS: usize = 33;
pub const EV_MAXS: usize = 36;
pub const EV_SIZE: usize = 39;
pub const EV_TOUCH: usize = 42;
pub const EV_USE: usize = 43;
pub const EV_THINK: usize = 44;
pub const EV_BLOCKED: usize = 45;
pub const EV_NEXTTHINK: usize = 46;
pub const EV_GROUNDENTITY: usize = 47;
pub const EV_HEALTH: usize = 48;
pub const EV_FRAGS: usize = 49;
pub const EV_WEAPON: usize = 50;
pub const EV_WEAPONMODEL: usize = 51;
pub const EV_WEAPONFRAME: usize = 52;
pub const EV_CURRENTAMMO: usize = 53;
pub const EV_AMMO_SHELLS: usize = 54;
pub const EV_AMMO_NAILS: usize = 55;
pub const EV_AMMO_ROCKETS: usize = 56;
pub const EV_AMMO_CELLS: usize = 57;
pub const EV_ITEMS: usize = 58;
pub const EV_TAKEDAMAGE: usize = 59;
pub const EV_CHAIN: usize = 60;
pub const EV_DEADFLAG: usize = 61;
pub const EV_VIEW_OFS: usize = 62;
pub const EV_BUTTON0: usize = 65;
pub const EV_BUTTON1: usize = 66;
pub const EV_BUTTON2: usize = 67;
pub const EV_IMPULSE: usize = 68;
pub const EV_FIXANGLE: usize = 69;
pub const EV_V_ANGLE: usize = 70;
pub const EV_IDEALPITCH: usize = 73;
pub const EV_NETNAME: usize = 74;
pub const EV_ENEMY: usize = 75;
pub const EV_FLAGS: usize = 76;
pub const EV_COLORMAP: usize = 77;
pub const EV_TEAM: usize = 78;
pub const EV_MAX_HEALTH: usize = 79;
pub const EV_TELEPORT_TIME: usize = 80;
pub const EV_ARMORTYPE: usize = 81;
pub const EV_ARMORVALUE: usize = 82;
pub const EV_WATERLEVEL: usize = 83;
pub const EV_WATERTYPE: usize = 84;
pub const EV_IDEAL_YAW: usize = 85;
pub const EV_YAW_SPEED: usize = 86;
pub const EV_AIMENT: usize = 87;
pub const EV_GOALENTITY: usize = 88;
pub const EV_SPAWNFLAGS: usize = 89;
pub const EV_TARGET: usize = 90;
pub const EV_TARGETNAME: usize = 91;
pub const EV_DMG_TAKE: usize = 92;
pub const EV_DMG_SAVE: usize = 93;
pub const EV_DMG_INFLICTOR: usize = 94;
pub const EV_OWNER: usize = 95;
pub const EV_MOVEDIR: usize = 96;
pub const EV_MESSAGE: usize = 99;
pub const EV_SOUNDS: usize = 100;
pub const EV_NOISE: usize = 101;
pub const EV_NOISE1: usize = 102;
pub const EV_NOISE2: usize = 103;
pub const EV_NOISE3: usize = 104;
pub const MIN_ENTITY_FIELDS: usize = 105;

pub struct DStatement {
    pub op: u16,
    pub a: i16,
    pub b: i16,
    pub c: i16,
}

pub struct DDef {
    pub def_type: u16,
    pub ofs: u16,
    pub s_name: i32,
}

pub struct DFunction {
    pub first_statement: i32,
    pub parm_start: i32,
    pub locals: i32,
    pub profile: i32,
    pub s_name: i32,
    pub s_file: i32,
    pub numparms: i32,
    pub parm_size: [u8; 8],
}

pub struct Edict {
    pub free: bool,
    pub freetime: f32,
    pub fields: Vec<u32>,
}

impl Edict {
    pub fn new(field_count: usize) -> Edict {
        let mut fields = Vec::new();
        fields.resize(field_count, 0);
        Edict {
            free: true,
            freetime: 0.0,
            fields: fields,
        }
    }

    pub fn clear(&mut self) {
        let mut i: usize = 0;
        while i < self.fields.len() {
            self.fields[i] = 0;
            i = i + 1;
        }
    }

    pub fn get_f32(&self, ofs: usize) -> f32 {
        if ofs < self.fields.len() {
            f32::from_bits(self.fields[ofs])
        } else {
            0.0
        }
    }

    pub fn set_f32(&mut self, ofs: usize, v: f32) {
        if ofs < self.fields.len() {
            self.fields[ofs] = f32::to_bits(v);
        }
    }

    pub fn get_i32(&self, ofs: usize) -> i32 {
        if ofs < self.fields.len() {
            self.fields[ofs] as i32
        } else {
            0
        }
    }

    pub fn set_i32(&mut self, ofs: usize, v: i32) {
        if ofs < self.fields.len() {
            self.fields[ofs] = v as u32;
        }
    }

    pub fn get_vec3(&self, ofs: usize) -> [f32; 3] {
        [
            self.get_f32(ofs),
            self.get_f32(ofs + 1),
            self.get_f32(ofs + 2),
        ]
    }

    pub fn set_vec3(&mut self, ofs: usize, v: [f32; 3]) {
        self.set_f32(ofs, v[0]);
        self.set_f32(ofs + 1, v[1]);
        self.set_f32(ofs + 2, v[2]);
    }
}

pub struct CallFrame {
    pub stmt: usize,
    pub func_idx: usize,
    pub local_base: usize,
    pub local_count: usize,
}

pub struct BuiltinTraceResult {
    pub allsolid: bool,
    pub startsolid: bool,
    pub inopen: bool,
    pub inwater: bool,
    pub fraction: f32,
    pub endpos: [f32; 3],
    pub plane_normal: [f32; 3],
    pub plane_dist: f32,
    pub ent_idx: i32,
}

impl BuiltinTraceResult {
    pub fn clear(end: [f32; 3]) -> BuiltinTraceResult {
        BuiltinTraceResult {
            allsolid: false,
            startsolid: false,
            inopen: true,
            inwater: false,
            fraction: 1.0,
            endpos: end,
            plane_normal: [0.0, 0.0, 1.0],
            plane_dist: 0.0,
            ent_idx: 0,
        }
    }
}

pub struct SoundEvent {
    pub ent_idx: usize,
    pub channel: i32,
    pub sample: String,
    pub volume: f32,
    pub attenuation: f32,
    pub origin: [f32; 3],
    pub is_ambient: bool,
}

pub struct ParticleEvent {
    pub origin: [f32; 3],
    pub dir: [f32; 3],
    pub color: u8,
    pub count: i32,
}

pub struct LightStyleEvent {
    pub style: usize,
    pub pattern: String,
}

pub struct CvarSetEvent {
    pub name: String,
    pub value: String,
}

// Host-side side-effect & query buffer passed into QuakeC VM execution.
pub struct BuiltinEffects {
    pub prints: Vec<String>,
    pub centerprint: Option<String>,
    pub stuffed_cmds: Vec<String>,
    pub local_cmds: Vec<String>,
    pub precached_models: Vec<String>,
    pub precached_sounds: Vec<String>,
    pub sounds: Vec<SoundEvent>,
    pub particles: Vec<ParticleEvent>,
    pub lightstyles: Vec<LightStyleEvent>,
    pub cvar_sets: Vec<CvarSetEvent>,
    pub msg_dest: i32,
    pub msg_buf: Vec<u8>,
    pub changelevel: Option<String>,
    pub static_entities: Vec<usize>,
    pub rng_state: u32,
    pub cvar_lookup_names: Vec<String>,
    pub cvar_lookup_vals: Vec<f32>,
    pub spawn_parms: [f32; 16],
    pub last_error: Option<String>,
}

impl BuiltinEffects {
    pub fn new() -> BuiltinEffects {
        BuiltinEffects {
            prints: Vec::new(),
            centerprint: None,
            stuffed_cmds: Vec::new(),
            local_cmds: Vec::new(),
            precached_models: Vec::new(),
            precached_sounds: Vec::new(),
            sounds: Vec::new(),
            particles: Vec::new(),
            lightstyles: Vec::new(),
            cvar_sets: Vec::new(),
            msg_dest: 0,
            msg_buf: Vec::new(),
            changelevel: None,
            static_entities: Vec::new(),
            rng_state: 0x1357_9bdf,
            cvar_lookup_names: Vec::new(),
            cvar_lookup_vals: Vec::new(),
            spawn_parms: [0.0; 16],
            last_error: None,
        }
    }

    pub fn next_random(&mut self) -> f32 {
        // Deterministic LCG in [0.0, 1.0).
        self.rng_state = self
            .rng_state
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
        let bits = (self.rng_state >> 8) & 0x00ff_ffff;
        (bits as f32) / 16777216.0
    }

    pub fn register_cvar_snapshot(&mut self, name: &str, val: f32) {
        let mut i: usize = 0;
        while i < self.cvar_lookup_names.len() {
            if ascii_eq_ignore_case(&self.cvar_lookup_names[i], name) {
                self.cvar_lookup_vals[i] = val;
                return;
            }
            i = i + 1;
        }
        self.cvar_lookup_names.push(String::from(name));
        self.cvar_lookup_vals.push(val);
    }

    pub fn get_cvar_val(&self, name: &str) -> f32 {
        let mut i: usize = 0;
        while i < self.cvar_lookup_names.len() {
            if ascii_eq_ignore_case(&self.cvar_lookup_names[i], name) {
                return self.cvar_lookup_vals[i];
            }
            i = i + 1;
        }
        0.0
    }

    pub fn find_or_add_model(&mut self, name: &str) -> usize {
        let mut i: usize = 0;
        while i < self.precached_models.len() {
            if self.precached_models[i] == name {
                return i;
            }
            i = i + 1;
        }
        let idx = self.precached_models.len();
        self.precached_models.push(String::from(name));
        idx
    }

    pub fn find_or_add_sound(&mut self, name: &str) -> usize {
        let mut i: usize = 0;
        while i < self.precached_sounds.len() {
            if self.precached_sounds[i] == name {
                return i;
            }
            i = i + 1;
        }
        let idx = self.precached_sounds.len();
        self.precached_sounds.push(String::from(name));
        idx
    }
}

pub enum BuiltinOp {
    NONE,
    MAKEVECTORS,
    SETORIGIN,
    SETMODEL,
    SETSIZE,
    RANDOM,
    SOUND,
    NORMALIZE,
    ERROR,
    OBJERROR,
    VLEN,
    VECTOYAW,
    SPAWN,
    REMOVE,
    TRACELINE,
    CHECKCLIENT,
    FIND,
    PRECACHE_SOUND,
    PRECACHE_MODEL,
    STUFFCMD,
    FINDRADIUS,
    BPRINT,
    SPRINT,
    DPRINT,
    FTOS,
    VTOS,
    WALKMOVE,
    DROPTOFLOOR,
    LIGHTSTYLE,
    RINT,
    FLOOR,
    CEIL,
    CHECKBOTTOM,
    POINTCONTENTS,
    FABS,
    AIM,
    CVAR,
    LOCALCMD,
    NEXTENT,
    PARTICLE,
    CHANGEYAW,
    VECTOANGLES,
    WRITE_BYTE,
    WRITE_CHAR,
    WRITE_SHORT,
    WRITE_LONG,
    WRITE_COORD,
    WRITE_ANGLE,
    WRITE_STRING,
    WRITE_ENTITY,
    MOVETOGOAL,
    PRECACHE_FILE,
    MAKESTATIC,
    CHANGELEVEL,
    CVAR_SET,
    CENTERPRINT,
    AMBIENTSOUND,
    SETSPAWNPARMS,
}

fn decode_builtin(num: i32) -> BuiltinOp {
    match num {
        1 => BuiltinOp::MAKEVECTORS,
        2 => BuiltinOp::SETORIGIN,
        3 => BuiltinOp::SETMODEL,
        4 => BuiltinOp::SETSIZE,
        7 => BuiltinOp::RANDOM,
        8 => BuiltinOp::SOUND,
        9 => BuiltinOp::NORMALIZE,
        10 => BuiltinOp::ERROR,
        11 => BuiltinOp::OBJERROR,
        12 => BuiltinOp::VLEN,
        13 => BuiltinOp::VECTOYAW,
        14 => BuiltinOp::SPAWN,
        15 => BuiltinOp::REMOVE,
        16 => BuiltinOp::TRACELINE,
        17 => BuiltinOp::CHECKCLIENT,
        18 => BuiltinOp::FIND,
        19 => BuiltinOp::PRECACHE_SOUND,
        20 => BuiltinOp::PRECACHE_MODEL,
        21 => BuiltinOp::STUFFCMD,
        22 => BuiltinOp::FINDRADIUS,
        23 => BuiltinOp::BPRINT,
        24 => BuiltinOp::SPRINT,
        25 => BuiltinOp::DPRINT,
        26 => BuiltinOp::FTOS,
        27 => BuiltinOp::VTOS,
        32 => BuiltinOp::WALKMOVE,
        34 => BuiltinOp::DROPTOFLOOR,
        35 => BuiltinOp::LIGHTSTYLE,
        36 => BuiltinOp::RINT,
        37 => BuiltinOp::FLOOR,
        38 => BuiltinOp::CEIL,
        40 => BuiltinOp::CHECKBOTTOM,
        41 => BuiltinOp::POINTCONTENTS,
        43 => BuiltinOp::FABS,
        44 => BuiltinOp::AIM,
        45 => BuiltinOp::CVAR,
        46 => BuiltinOp::LOCALCMD,
        47 => BuiltinOp::NEXTENT,
        48 => BuiltinOp::PARTICLE,
        49 => BuiltinOp::CHANGEYAW,
        51 => BuiltinOp::VECTOANGLES,
        52 => BuiltinOp::WRITE_BYTE,
        53 => BuiltinOp::WRITE_CHAR,
        54 => BuiltinOp::WRITE_SHORT,
        55 => BuiltinOp::WRITE_LONG,
        56 => BuiltinOp::WRITE_COORD,
        57 => BuiltinOp::WRITE_ANGLE,
        58 => BuiltinOp::WRITE_STRING,
        59 => BuiltinOp::WRITE_ENTITY,
        67 => BuiltinOp::MOVETOGOAL,
        68 => BuiltinOp::PRECACHE_FILE,
        69 => BuiltinOp::MAKESTATIC,
        70 => BuiltinOp::CHANGELEVEL,
        72 => BuiltinOp::CVAR_SET,
        73 => BuiltinOp::CENTERPRINT,
        74 => BuiltinOp::AMBIENTSOUND,
        75 => BuiltinOp::PRECACHE_MODEL,
        76 => BuiltinOp::PRECACHE_SOUND,
        77 => BuiltinOp::PRECACHE_FILE,
        78 => BuiltinOp::SETSPAWNPARMS,
        _ => BuiltinOp::NONE,
    }
}

pub struct ProgsVm {
    pub version: i32,
    pub crc: i32,
    pub entityfields: usize,
    pub statements: Vec<DStatement>,
    pub globaldefs: Vec<DDef>,
    pub fielddefs: Vec<DDef>,
    pub functions: Vec<DFunction>,
    pub strings: Vec<u8>,
    pub globals: Vec<u32>,
    pub edicts: Vec<Edict>,
    pub num_edicts: usize,
    pub argc: usize,
    pub total_steps: u64,
    pub call_stack: Vec<CallFrame>,
    pub local_stack: Vec<u32>,
}

impl ProgsVm {
    pub fn empty() -> ProgsVm {
        let mut globals = Vec::new();
        globals.resize(128, 0);
        let mut strings = Vec::new();
        strings.push(0);
        let mut edicts = Vec::new();
        let mut i: usize = 0;
        while i < 8 {
            edicts.push(Edict::new(MIN_ENTITY_FIELDS));
            i = i + 1;
        }
        edicts[0].free = false;
        ProgsVm {
            version: PROG_VERSION,
            crc: PROGHEADER_CRC,
            entityfields: MIN_ENTITY_FIELDS,
            statements: Vec::new(),
            globaldefs: Vec::new(),
            fielddefs: Vec::new(),
            functions: Vec::new(),
            strings: strings,
            globals: globals,
            edicts: edicts,
            num_edicts: 1,
            argc: 0,
            total_steps: 0,
            call_stack: Vec::new(),
            local_stack: Vec::new(),
        }
    }

    pub fn parse(data: &[u8]) -> Option<ProgsVm> {
        if data.len() < 60 {
            return None;
        }
        let version = read_i32_le(data, 0)?;
        if version != PROG_VERSION {
            return None;
        }
        let crc = read_i32_le(data, 4)?;
        let ofs_statements = read_i32_le(data, 8)? as usize;
        let numstatements = read_i32_le(data, 12)? as usize;
        let ofs_globaldefs = read_i32_le(data, 16)? as usize;
        let numglobaldefs = read_i32_le(data, 20)? as usize;
        let ofs_fielddefs = read_i32_le(data, 24)? as usize;
        let numfielddefs = read_i32_le(data, 28)? as usize;
        let ofs_functions = read_i32_le(data, 32)? as usize;
        let numfunctions = read_i32_le(data, 36)? as usize;
        let ofs_strings = read_i32_le(data, 40)? as usize;
        let numstrings = read_i32_le(data, 44)? as usize;
        let ofs_globals = read_i32_le(data, 48)? as usize;
        let numglobals = read_i32_le(data, 52)? as usize;
        let raw_entityfields = read_i32_le(data, 56)? as usize;
        let entityfields = if raw_entityfields < MIN_ENTITY_FIELDS {
            MIN_ENTITY_FIELDS
        } else {
            raw_entityfields
        };

        if ofs_statements + numstatements * 8 > data.len()
            || ofs_globaldefs + numglobaldefs * 8 > data.len()
            || ofs_fielddefs + numfielddefs * 8 > data.len()
            || ofs_functions + numfunctions * 36 > data.len()
            || ofs_strings + numstrings > data.len()
            || ofs_globals + numglobals * 4 > data.len()
        {
            return None;
        }

        let mut statements = Vec::with_capacity(numstatements);
        let mut i: usize = 0;
        while i < numstatements {
            let base = ofs_statements + i * 8;
            statements.push(DStatement {
                op: read_u16_le(data, base)?,
                a: read_i16_le(data, base + 2)?,
                b: read_i16_le(data, base + 4)?,
                c: read_i16_le(data, base + 6)?,
            });
            i = i + 1;
        }

        let mut globaldefs = Vec::with_capacity(numglobaldefs);
        i = 0;
        while i < numglobaldefs {
            let base = ofs_globaldefs + i * 8;
            globaldefs.push(DDef {
                def_type: read_u16_le(data, base)?,
                ofs: read_u16_le(data, base + 2)?,
                s_name: read_i32_le(data, base + 4)?,
            });
            i = i + 1;
        }

        let mut fielddefs = Vec::with_capacity(numfielddefs);
        i = 0;
        while i < numfielddefs {
            let base = ofs_fielddefs + i * 8;
            fielddefs.push(DDef {
                def_type: read_u16_le(data, base)?,
                ofs: read_u16_le(data, base + 2)?,
                s_name: read_i32_le(data, base + 4)?,
            });
            i = i + 1;
        }

        let mut functions = Vec::with_capacity(numfunctions);
        i = 0;
        while i < numfunctions {
            let base = ofs_functions + i * 36;
            let mut parm_size = [0u8; 8];
            let mut k: usize = 0;
            while k < 8 {
                parm_size[k] = data[base + 28 + k];
                k = k + 1;
            }
            functions.push(DFunction {
                first_statement: read_i32_le(data, base)?,
                parm_start: read_i32_le(data, base + 4)?,
                locals: read_i32_le(data, base + 8)?,
                profile: read_i32_le(data, base + 12)?,
                s_name: read_i32_le(data, base + 16)?,
                s_file: read_i32_le(data, base + 20)?,
                numparms: read_i32_le(data, base + 24)?,
                parm_size: parm_size,
            });
            i = i + 1;
        }

        let mut strings = Vec::with_capacity(numstrings + 256);
        strings.extend_from_slice(&data[ofs_strings..ofs_strings + numstrings]);
        if strings.is_empty() {
            strings.push(0);
        }

        let alloc_globals = if numglobals < 128 { 128 } else { numglobals };
        let mut globals = Vec::with_capacity(alloc_globals);
        i = 0;
        while i < numglobals {
            let base = ofs_globals + i * 4;
            let raw = u32::from_le_bytes([
                data[base],
                data[base + 1],
                data[base + 2],
                data[base + 3],
            ]);
            globals.push(raw);
            i = i + 1;
        }
        while globals.len() < alloc_globals {
            globals.push(0);
        }

        let mut edicts = Vec::with_capacity(MAX_EDICTS);
        i = 0;
        while i < MAX_EDICTS {
            edicts.push(Edict::new(entityfields));
            i = i + 1;
        }
        edicts[0].free = false;

        Some(ProgsVm {
            version: version,
            crc: crc,
            entityfields: entityfields,
            statements: statements,
            globaldefs: globaldefs,
            fielddefs: fielddefs,
            functions: functions,
            strings: strings,
            globals: globals,
            edicts: edicts,
            num_edicts: 1,
            argc: 0,
            total_steps: 0,
            call_stack: Vec::new(),
            local_stack: Vec::new(),
        })
    }

    pub fn string_at(&self, ofs: i32) -> String {
        if ofs <= 0 {
            return String::new();
        }
        let start = ofs as usize;
        if start >= self.strings.len() {
            return String::new();
        }
        let mut out = String::new();
        let mut i = start;
        while i < self.strings.len() {
            let b = self.strings[i];
            if b == 0 {
                break;
            }
            if b == b'\n' || b == b'\t' || (b >= 32 && b < 127) {
                out.push(b as char);
            }
            i = i + 1;
        }
        out
    }

    pub fn alloc_string(&mut self, text: &str) -> i32 {
        let ofs = self.strings.len() as i32;
        self.strings.extend_from_slice(text.as_bytes());
        self.strings.push(0);
        ofs
    }

    pub fn get_global_f32(&self, ofs: usize) -> f32 {
        if ofs < self.globals.len() {
            f32::from_bits(self.globals[ofs])
        } else {
            0.0
        }
    }

    pub fn set_global_f32(&mut self, ofs: usize, v: f32) {
        if ofs < self.globals.len() {
            self.globals[ofs] = f32::to_bits(v);
        }
    }

    pub fn get_global_i32(&self, ofs: usize) -> i32 {
        if ofs < self.globals.len() {
            self.globals[ofs] as i32
        } else {
            0
        }
    }

    pub fn set_global_i32(&mut self, ofs: usize, v: i32) {
        if ofs < self.globals.len() {
            self.globals[ofs] = v as u32;
        }
    }

    pub fn get_global_vec3(&self, ofs: usize) -> [f32; 3] {
        [
            self.get_global_f32(ofs),
            self.get_global_f32(ofs + 1),
            self.get_global_f32(ofs + 2),
        ]
    }

    pub fn set_global_vec3(&mut self, ofs: usize, v: [f32; 3]) {
        self.set_global_f32(ofs, v[0]);
        self.set_global_f32(ofs + 1, v[1]);
        self.set_global_f32(ofs + 2, v[2]);
    }

    pub fn find_function(&self, name: &str) -> Option<usize> {
        let mut i: usize = 1;
        while i < self.functions.len() {
            let fname = self.string_at(self.functions[i].s_name);
            if fname == name {
                return Some(i);
            }
            i = i + 1;
        }
        None
    }

    pub fn find_field(&self, name: &str) -> Option<(u16, usize)> {
        let mut i: usize = 0;
        while i < self.fielddefs.len() {
            let d = &self.fielddefs[i];
            let fname = self.string_at(d.s_name);
            if fname == name {
                return Some((d.def_type & !DEF_SAVEGLOBAL, d.ofs as usize));
            }
            i = i + 1;
        }
        None
    }

    pub fn find_global(&self, name: &str) -> Option<(u16, usize)> {
        let mut i: usize = 0;
        while i < self.globaldefs.len() {
            let d = &self.globaldefs[i];
            let gname = self.string_at(d.s_name);
            if gname == name {
                return Some((d.def_type & !DEF_SAVEGLOBAL, d.ofs as usize));
            }
            i = i + 1;
        }
        None
    }

    pub fn spawn_edict(&mut self, cur_time: f32) -> usize {
        // Reserve edicts 0 (world) and 1 (single-player client).
        if self.num_edicts < 2 {
            self.num_edicts = 2;
        }
        let mut i: usize = 2;
        while i < self.num_edicts {
            if self.edicts[i].free && (self.edicts[i].freetime < 2.0 || cur_time - self.edicts[i].freetime > 0.5) {
                self.edicts[i].clear();
                self.edicts[i].free = false;
                return i;
            }
            i = i + 1;
        }
        if self.num_edicts < self.edicts.len() {
            let idx = self.num_edicts;
            self.num_edicts = self.num_edicts + 1;
            self.edicts[idx].clear();
            self.edicts[idx].free = false;
            return idx;
        }
        // Fallback: reuse any free slot.
        let mut j: usize = 2;
        while j < self.edicts.len() {
            if self.edicts[j].free {
                self.edicts[j].clear();
                self.edicts[j].free = false;
                return j;
            }
            j = j + 1;
        }
        0
    }

    pub fn free_edict(&mut self, idx: usize, cur_time: f32) {
        if idx == 0 || idx >= self.edicts.len() {
            return;
        }
        self.edicts[idx].clear();
        self.edicts[idx].free = true;
        self.edicts[idx].freetime = cur_time;
    }

    pub fn set_edict_field_from_text(&mut self, ent_idx: usize, key: &str, val: &str) -> bool {
        if ent_idx >= self.edicts.len() {
            return false;
        }
        // Map common BSP entity key "angle" to angles[YAW].
        if key == "angle" {
            let yaw = parse_f32_simple(val);
            self.edicts[ent_idx].set_vec3(EV_ANGLES, [0.0, yaw, 0.0]);
            return true;
        }
        if key == "light" {
            return true;
        }
        let found = self.find_field(key);
        let (ftype, fofs) = match found {
            Some(pair) => pair,
            None => return false,
        };
        if ftype == EV_STRING {
            let sofs = self.alloc_string(val);
            self.edicts[ent_idx].set_i32(fofs, sofs);
            return true;
        }
        if ftype == EV_FLOAT {
            let fv = parse_f32_simple(val);
            self.edicts[ent_idx].set_f32(fofs, fv);
            return true;
        }
        if ftype == EV_VECTOR {
            let v = parse_vec3_text(val);
            self.edicts[ent_idx].set_vec3(fofs, v);
            return true;
        }
        if ftype == EV_ENTITY || ftype == EV_FIELD {
            let iv = parse_f32_simple(val) as i32;
            self.edicts[ent_idx].set_i32(fofs, iv);
            return true;
        }
        if ftype == EV_FUNCTION {
            if let Some(fidx) = self.find_function(val) {
                self.edicts[ent_idx].set_i32(fofs, fidx as i32);
                return true;
            }
        }
        false
    }

    pub fn spawn_entities_from_bsp_text(
        &mut self,
        ent_text: &str,
        fx: &mut BuiltinEffects,
    ) -> usize {
        self.spawn_entities_from_bsp_text_with_bsp(ent_text, fx, None, 1, false)
    }

    // Parse BSP lump 0 entity text, filter by Quake skill/deathmatch spawnflags,
    // and spawn entities via their classname functions with live BSP collision.
    pub fn spawn_entities_from_bsp_text_with_bsp(
        &mut self,
        ent_text: &str,
        fx: &mut BuiltinEffects,
        bsp: Option<&BspModel>,
        skill: i32,
        deathmatch: bool,
    ) -> usize {
        let bytes = ent_text.as_bytes();
        let mut pos: usize = 0;
        let mut spawned: usize = 0;
        let mut first_world = true;

        while pos < bytes.len() {
            let tok = next_ent_token(bytes, &mut pos);
            if tok.is_empty() {
                break;
            }
            if tok != "{" {
                continue;
            }

            let ent_idx = if first_world {
                first_world = false;
                self.edicts[0].free = false;
                if self.num_edicts < 2 {
                    self.num_edicts = 2;
                }
                0
            } else {
                self.spawn_edict(0.0)
            };
            if ent_idx == 0 && spawned > 0 {
                break;
            }

            let mut classname = String::new();
            loop {
                let key = next_ent_token(bytes, &mut pos);
                if key.is_empty() || key == "}" {
                    break;
                }
                let val = next_ent_token(bytes, &mut pos);
                if key == "classname" {
                    classname = val.clone();
                }
                // Strip leading '_' comment keys.
                let kb = key.as_bytes();
                if !kb.is_empty() && kb[0] != b'_' {
                    let _ = self.set_edict_field_from_text(ent_idx, &key, &val);
                }
            }

            // Authentic WinQuake ED_LoadFromFile spawnflag difficulty/deathmatch filtering.
            if ent_idx != 0 {
                let sf = self.edicts[ent_idx].get_f32(EV_SPAWNFLAGS) as i32;
                let inhibit = if deathmatch {
                    (sf & 2048) != 0
                } else if skill == 0 {
                    (sf & 256) != 0
                } else if skill == 1 {
                    (sf & 512) != 0
                } else {
                    (sf & 1024) != 0
                };
                if inhibit {
                    self.free_edict(ent_idx, 0.0);
                    continue;
                }
            }

            if !classname.is_empty() {
                if let Some(func_idx) = self.find_function(&classname) {
                    self.set_global_i32(GL_SELF, ent_idx as i32);
                    let _ = self.execute_program_with_bsp(func_idx, fx, bsp);
                }
            }
            spawned = spawned + 1;
        }
        spawned
    }

    pub fn strings_eq_at(&self, ofs_a: i32, ofs_b: i32) -> bool {
        if ofs_a == ofs_b {
            return true;
        }
        let mut ia = if ofs_a > 0 { ofs_a as usize } else { self.strings.len() };
        let mut ib = if ofs_b > 0 { ofs_b as usize } else { self.strings.len() };
        loop {
            let ca = if ia < self.strings.len() { self.strings[ia] } else { 0 };
            let cb = if ib < self.strings.len() { self.strings[ib] } else { 0 };
            if ca != cb {
                return false;
            }
            if ca == 0 {
                return true;
            }
            ia = ia + 1;
            ib = ib + 1;
        }
    }

    pub fn string_is_empty_at(&self, ofs: i32) -> bool {
        if ofs <= 0 {
            return true;
        }
        let idx = ofs as usize;
        idx >= self.strings.len() || self.strings[idx] == 0
    }

    fn enter_function(&mut self, func_idx: usize, return_stmt: usize) -> Option<usize> {
        if func_idx == 0 || func_idx >= self.functions.len() {
            return None;
        }
        if self.call_stack.len() >= MAX_STACK_DEPTH {
            return None;
        }
        let f_first = self.functions[func_idx].first_statement;
        let parm_start = self.functions[func_idx].parm_start as usize;
        let locals = self.functions[func_idx].locals as usize;
        let numparms = self.functions[func_idx].numparms as usize;
        let parm_size = self.functions[func_idx].parm_size;

        if self.local_stack.len() + locals > LOCALSTACK_SIZE {
            return None;
        }
        let local_base = self.local_stack.len();
        let mut i: usize = 0;
        while i < locals {
            let g_idx = parm_start + i;
            let saved = if g_idx < self.globals.len() {
                self.globals[g_idx]
            } else {
                0
            };
            self.local_stack.push(saved);
            i = i + 1;
        }

        // Copy arguments from OFS_PARM0.. into the callee's parameter slots.
        let mut dst = parm_start;
        let mut p: usize = 0;
        while p < numparms && p < 8 {
            let psz = parm_size[p] as usize;
            let src_base = OFS_PARM0 + p * 3;
            let mut k: usize = 0;
            while k < psz {
                if dst < self.globals.len() && src_base + k < self.globals.len() {
                    self.globals[dst] = self.globals[src_base + k];
                }
                dst = dst + 1;
                k = k + 1;
            }
            p = p + 1;
        }

        self.call_stack.push(CallFrame {
            stmt: return_stmt,
            func_idx: func_idx,
            local_base: local_base,
            local_count: locals,
        });

        if f_first <= 0 {
            None
        } else {
            Some(f_first as usize)
        }
    }

    fn leave_function(&mut self) -> Option<usize> {
        let frame = self.call_stack.pop()?;
        let parm_start = self.functions[frame.func_idx].parm_start as usize;
        let mut i: usize = 0;
        while i < frame.local_count {
            let g_idx = parm_start + i;
            if g_idx < self.globals.len() && frame.local_base + i < self.local_stack.len() {
                self.globals[g_idx] = self.local_stack[frame.local_base + i];
            }
            i = i + 1;
        }
        self.local_stack.truncate(frame.local_base);
        Some(frame.stmt)
    }

    pub fn execute_program(&mut self, func_idx: usize, fx: &mut BuiltinEffects) -> bool {
        self.execute_program_with_bsp(func_idx, fx, None)
    }

    pub fn execute_program_with_bsp(
        &mut self,
        func_idx: usize,
        fx: &mut BuiltinEffects,
        bsp: Option<&BspModel>,
    ) -> bool {
        if func_idx == 0 || func_idx >= self.functions.len() {
            return false;
        }
        if self.functions[func_idx].first_statement < 0 {
            let bnum = -self.functions[func_idx].first_statement;
            self.run_builtin(bnum, fx, bsp);
            return true;
        }
        let exit_depth = self.call_stack.len();
        let mut pc = match self.enter_function(func_idx, 0) {
            Some(s) => s,
            None => return false,
        };

        let mut steps: usize = 0;
        while steps < MAX_EXEC_STEPS {
            if pc >= self.statements.len() {
                break;
            }
            let st_op = self.statements[pc].op;
            let st_a = self.statements[pc].a;
            let st_b = self.statements[pc].b;
            let st_c = self.statements[pc].c;
            let a = (st_a as u16) as usize;
            let b = (st_b as u16) as usize;
            let c = (st_c as u16) as usize;
            steps = steps + 1;
            self.total_steps = self.total_steps + 1;

            if st_op == OP_DONE || st_op == OP_RETURN {
                let v0 = self.get_global_i32(a);
                let v1 = self.get_global_i32(a + 1);
                let v2 = self.get_global_i32(a + 2);
                self.set_global_i32(OFS_RETURN, v0);
                self.set_global_i32(OFS_RETURN + 1, v1);
                self.set_global_i32(OFS_RETURN + 2, v2);
                let ret_stmt = match self.leave_function() {
                    Some(r) => r,
                    None => break,
                };
                if self.call_stack.len() == exit_depth {
                    return true;
                }
                pc = ret_stmt + 1;
                continue;
            }

            if st_op == OP_ADD_F {
                let r = self.get_global_f32(a) + self.get_global_f32(b);
                self.set_global_f32(c, r);
            } else if st_op == OP_SUB_F {
                let r = self.get_global_f32(a) - self.get_global_f32(b);
                self.set_global_f32(c, r);
            } else if st_op == OP_MUL_F {
                let r = self.get_global_f32(a) * self.get_global_f32(b);
                self.set_global_f32(c, r);
            } else if st_op == OP_DIV_F {
                let den = self.get_global_f32(b);
                let r = if den != 0.0 {
                    self.get_global_f32(a) / den
                } else {
                    0.0
                };
                self.set_global_f32(c, r);
            } else if st_op == OP_MUL_V {
                let va = self.get_global_vec3(a);
                let vb = self.get_global_vec3(b);
                self.set_global_f32(c, va[0] * vb[0] + va[1] * vb[1] + va[2] * vb[2]);
            } else if st_op == OP_MUL_FV {
                let s = self.get_global_f32(a);
                let vb = self.get_global_vec3(b);
                self.set_global_vec3(c, [s * vb[0], s * vb[1], s * vb[2]]);
            } else if st_op == OP_MUL_VF {
                let va = self.get_global_vec3(a);
                let s = self.get_global_f32(b);
                self.set_global_vec3(c, [va[0] * s, va[1] * s, va[2] * s]);
            } else if st_op == OP_ADD_V {
                let va = self.get_global_vec3(a);
                let vb = self.get_global_vec3(b);
                self.set_global_vec3(c, [va[0] + vb[0], va[1] + vb[1], va[2] + vb[2]]);
            } else if st_op == OP_SUB_V {
                let va = self.get_global_vec3(a);
                let vb = self.get_global_vec3(b);
                self.set_global_vec3(c, [va[0] - vb[0], va[1] - vb[1], va[2] - vb[2]]);
            } else if st_op == OP_EQ_F {
                let eq = self.get_global_f32(a) == self.get_global_f32(b);
                self.set_global_f32(c, if eq { 1.0 } else { 0.0 });
            } else if st_op == OP_EQ_V {
                let va = self.get_global_vec3(a);
                let vb = self.get_global_vec3(b);
                let eq = va[0] == vb[0] && va[1] == vb[1] && va[2] == vb[2];
                self.set_global_f32(c, if eq { 1.0 } else { 0.0 });
            } else if st_op == OP_EQ_S {
                let eq = self.strings_eq_at(self.get_global_i32(a), self.get_global_i32(b));
                self.set_global_f32(c, if eq { 1.0 } else { 0.0 });
            } else if st_op == OP_EQ_E || st_op == OP_EQ_FNC {
                let eq = self.get_global_i32(a) == self.get_global_i32(b);
                self.set_global_f32(c, if eq { 1.0 } else { 0.0 });
            } else if st_op == OP_NE_F {
                let ne = self.get_global_f32(a) != self.get_global_f32(b);
                self.set_global_f32(c, if ne { 1.0 } else { 0.0 });
            } else if st_op == OP_NE_V {
                let va = self.get_global_vec3(a);
                let vb = self.get_global_vec3(b);
                let ne = va[0] != vb[0] || va[1] != vb[1] || va[2] != vb[2];
                self.set_global_f32(c, if ne { 1.0 } else { 0.0 });
            } else if st_op == OP_NE_S {
                let ne = !self.strings_eq_at(self.get_global_i32(a), self.get_global_i32(b));
                self.set_global_f32(c, if ne { 1.0 } else { 0.0 });
            } else if st_op == OP_NE_E || st_op == OP_NE_FNC {
                let ne = self.get_global_i32(a) != self.get_global_i32(b);
                self.set_global_f32(c, if ne { 1.0 } else { 0.0 });
            } else if st_op == OP_LE {
                let r = self.get_global_f32(a) <= self.get_global_f32(b);
                self.set_global_f32(c, if r { 1.0 } else { 0.0 });
            } else if st_op == OP_GE {
                let r = self.get_global_f32(a) >= self.get_global_f32(b);
                self.set_global_f32(c, if r { 1.0 } else { 0.0 });
            } else if st_op == OP_LT {
                let r = self.get_global_f32(a) < self.get_global_f32(b);
                self.set_global_f32(c, if r { 1.0 } else { 0.0 });
            } else if st_op == OP_GT {
                let r = self.get_global_f32(a) > self.get_global_f32(b);
                self.set_global_f32(c, if r { 1.0 } else { 0.0 });
            } else if st_op == OP_LOAD_F
                || st_op == OP_LOAD_S
                || st_op == OP_LOAD_ENT
                || st_op == OP_LOAD_FLD
                || st_op == OP_LOAD_FNC
            {
                let ent_idx = self.get_global_i32(a) as usize;
                let fld_ofs = self.get_global_i32(b) as usize;
                let val = if ent_idx < self.edicts.len() && fld_ofs < self.edicts[ent_idx].fields.len() {
                    self.edicts[ent_idx].fields[fld_ofs] as i32
                } else {
                    0
                };
                self.set_global_i32(c, val);
            } else if st_op == OP_LOAD_V {
                let ent_idx = self.get_global_i32(a) as usize;
                let fld_ofs = self.get_global_i32(b) as usize;
                let vec_val = if ent_idx < self.edicts.len() {
                    self.edicts[ent_idx].get_vec3(fld_ofs)
                } else {
                    [0.0, 0.0, 0.0]
                };
                self.set_global_vec3(c, vec_val);
            } else if st_op == OP_ADDRESS {
                // Safe integer encoding: high 16 bits = entity index, low 16 bits = field offset.
                let ent_idx = (self.get_global_i32(a) as u32) & 0xffff;
                let fld_ofs = (self.get_global_i32(b) as u32) & 0xffff;
                let encoded = ((ent_idx << 16) | fld_ofs) as i32;
                self.set_global_i32(c, encoded);
            } else if st_op == OP_STORE_F
                || st_op == OP_STORE_S
                || st_op == OP_STORE_ENT
                || st_op == OP_STORE_FLD
                || st_op == OP_STORE_FNC
            {
                let val = self.get_global_i32(a);
                self.set_global_i32(b, val);
            } else if st_op == OP_STORE_V {
                let val = self.get_global_vec3(a);
                self.set_global_vec3(b, val);
            } else if st_op == OP_STOREP_F
                || st_op == OP_STOREP_S
                || st_op == OP_STOREP_ENT
                || st_op == OP_STOREP_FLD
                || st_op == OP_STOREP_FNC
            {
                let val = self.get_global_i32(a);
                let addr = self.get_global_i32(b) as u32;
                let ent_idx = (addr >> 16) as usize;
                let fld_ofs = (addr & 0xffff) as usize;
                if ent_idx < self.edicts.len() && fld_ofs < self.edicts[ent_idx].fields.len() {
                    self.edicts[ent_idx].fields[fld_ofs] = val as u32;
                }
            } else if st_op == OP_STOREP_V {
                let val = self.get_global_vec3(a);
                let addr = self.get_global_i32(b) as u32;
                let ent_idx = (addr >> 16) as usize;
                let fld_ofs = (addr & 0xffff) as usize;
                if ent_idx < self.edicts.len() {
                    self.edicts[ent_idx].set_vec3(fld_ofs, val);
                }
            } else if st_op == OP_NOT_F {
                let z = self.get_global_f32(a) == 0.0;
                self.set_global_f32(c, if z { 1.0 } else { 0.0 });
            } else if st_op == OP_NOT_V {
                let va = self.get_global_vec3(a);
                let z = va[0] == 0.0 && va[1] == 0.0 && va[2] == 0.0;
                self.set_global_f32(c, if z { 1.0 } else { 0.0 });
            } else if st_op == OP_NOT_S {
                let z = self.string_is_empty_at(self.get_global_i32(a));
                self.set_global_f32(c, if z { 1.0 } else { 0.0 });
            } else if st_op == OP_NOT_ENT || st_op == OP_NOT_FNC {
                let z = self.get_global_i32(a) == 0;
                self.set_global_f32(c, if z { 1.0 } else { 0.0 });
            } else if st_op == OP_IF {
                if self.get_global_i32(a) != 0 {
                    let target = (pc as i32) + (st_b as i32);
                    if target < 0 {
                        break;
                    }
                    pc = target as usize;
                    continue;
                }
            } else if st_op == OP_IFNOT {
                if self.get_global_i32(a) == 0 {
                    let target = (pc as i32) + (st_b as i32);
                    if target < 0 {
                        break;
                    }
                    pc = target as usize;
                    continue;
                }
            } else if st_op == OP_GOTO {
                let target = (pc as i32) + (st_a as i32);
                if target < 0 {
                    break;
                }
                pc = target as usize;
                continue;
            } else if st_op >= OP_CALL0 && st_op <= OP_CALL8 {
                self.argc = (st_op - OP_CALL0) as usize;
                let callee = self.get_global_i32(a) as usize;
                if callee > 0 && callee < self.functions.len() {
                    let first_st = self.functions[callee].first_statement;
                    if first_st < 0 {
                        self.run_builtin(-first_st, fx, bsp);
                    } else if let Some(next_pc) = self.enter_function(callee, pc) {
                        pc = next_pc;
                        continue;
                    }
                }
            } else if st_op == OP_STATE {
                let self_ent = self.get_global_i32(GL_SELF) as usize;
                let frame_val = self.get_global_f32(a);
                let think_fn = self.get_global_i32(b);
                let cur_time = self.get_global_f32(GL_TIME);
                if self_ent < self.edicts.len() {
                    self.edicts[self_ent].set_f32(EV_NEXTTHINK, cur_time + 0.1);
                    self.edicts[self_ent].set_f32(EV_FRAME, frame_val);
                    self.edicts[self_ent].set_i32(EV_THINK, think_fn);
                }
            } else if st_op == OP_AND {
                let r = self.get_global_f32(a) != 0.0 && self.get_global_f32(b) != 0.0;
                self.set_global_f32(c, if r { 1.0 } else { 0.0 });
            } else if st_op == OP_OR {
                let r = self.get_global_f32(a) != 0.0 || self.get_global_f32(b) != 0.0;
                self.set_global_f32(c, if r { 1.0 } else { 0.0 });
            } else if st_op == OP_BITAND {
                let r = (self.get_global_f32(a) as i32) & (self.get_global_f32(b) as i32);
                self.set_global_f32(c, r as f32);
            } else if st_op == OP_BITOR {
                let r = (self.get_global_f32(a) as i32) | (self.get_global_f32(b) as i32);
                self.set_global_f32(c, r as f32);
            }

            pc = pc + 1;
        }
        false
    }

    pub fn set_trace_globals(&mut self, tr: &BuiltinTraceResult) {
        self.set_global_f32(GL_TRACE_ALLSOLID, if tr.allsolid { 1.0 } else { 0.0 });
        self.set_global_f32(GL_TRACE_STARTSOLID, if tr.startsolid { 1.0 } else { 0.0 });
        self.set_global_f32(GL_TRACE_FRACTION, tr.fraction);
        self.set_global_vec3(GL_TRACE_ENDPOS, tr.endpos);
        self.set_global_vec3(GL_TRACE_PLANE_NORMAL, tr.plane_normal);
        self.set_global_f32(GL_TRACE_PLANE_DIST, tr.plane_dist);
        self.set_global_i32(GL_TRACE_ENT, tr.ent_idx);
        self.set_global_f32(GL_TRACE_INOPEN, if tr.inopen { 1.0 } else { 0.0 });
        self.set_global_f32(GL_TRACE_INWATER, if tr.inwater { 1.0 } else { 0.0 });
    }

    fn run_builtin(&mut self, num: i32, fx: &mut BuiltinEffects, bsp: Option<&BspModel>) {
        let op = decode_builtin(num);
        match op {
            BuiltinOp::MAKEVECTORS => {
                let ang = self.get_global_vec3(OFS_PARM0);
                let (fwd, right, up) = angle_vectors(ang);
                self.set_global_vec3(GL_V_FORWARD, fwd);
                self.set_global_vec3(GL_V_RIGHT, right);
                self.set_global_vec3(GL_V_UP, up);
            }
            BuiltinOp::SETORIGIN => {
                let ent = self.get_global_i32(OFS_PARM0) as usize;
                let org = self.get_global_vec3(OFS_PARM1);
                if ent < self.edicts.len() {
                    self.edicts[ent].set_vec3(EV_ORIGIN, org);
                    let mins = self.edicts[ent].get_vec3(EV_MINS);
                    let maxs = self.edicts[ent].get_vec3(EV_MAXS);
                    self.edicts[ent].set_vec3(
                        EV_ABSMIN,
                        [org[0] + mins[0] - 1.0, org[1] + mins[1] - 1.0, org[2] + mins[2] - 1.0],
                    );
                    self.edicts[ent].set_vec3(
                        EV_ABSMAX,
                        [org[0] + maxs[0] + 1.0, org[1] + maxs[1] + 1.0, org[2] + maxs[2] + 1.0],
                    );
                }
            }
            BuiltinOp::SETMODEL => {
                let ent = self.get_global_i32(OFS_PARM0) as usize;
                let s_ofs = self.get_global_i32(OFS_PARM1);
                let mname = self.string_at(s_ofs);
                let midx = if mname.is_empty() {
                    0
                } else {
                    fx.find_or_add_model(&mname)
                };
                if ent < self.edicts.len() {
                    self.edicts[ent].set_i32(EV_MODEL, s_ofs);
                    self.edicts[ent].set_f32(EV_MODELINDEX, midx as f32);
                    // Authentic WinQuake PF_setmodel: apply brush submodel mins/maxs automatically.
                    let mut mins = [0.0f32, 0.0, 0.0];
                    let mut maxs = [0.0f32, 0.0, 0.0];
                    let mb = mname.as_bytes();
                    if mb.len() >= 2 && mb[0] == b'*' {
                        let mut sub: usize = 0;
                        let mut k: usize = 1;
                        while k < mb.len() && mb[k] >= b'0' && mb[k] <= b'9' {
                            sub = sub * 10 + ((mb[k] - b'0') as usize);
                            k = k + 1;
                        }
                        if let Some(world_bsp) = bsp {
                            if sub < world_bsp.submodels.len() {
                                mins = world_bsp.submodels[sub].mins;
                                maxs = world_bsp.submodels[sub].maxs;
                            }
                        }
                    }
                    self.edicts[ent].set_vec3(EV_MINS, mins);
                    self.edicts[ent].set_vec3(EV_MAXS, maxs);
                    self.edicts[ent].set_vec3(
                        EV_SIZE,
                        [maxs[0] - mins[0], maxs[1] - mins[1], maxs[2] - mins[2]],
                    );
                    let org = self.edicts[ent].get_vec3(EV_ORIGIN);
                    self.edicts[ent].set_vec3(
                        EV_ABSMIN,
                        [org[0] + mins[0] - 1.0, org[1] + mins[1] - 1.0, org[2] + mins[2] - 1.0],
                    );
                    self.edicts[ent].set_vec3(
                        EV_ABSMAX,
                        [org[0] + maxs[0] + 1.0, org[1] + maxs[1] + 1.0, org[2] + maxs[2] + 1.0],
                    );
                }
            }
            BuiltinOp::SETSIZE => {
                let ent = self.get_global_i32(OFS_PARM0) as usize;
                let mins = self.get_global_vec3(OFS_PARM1);
                let maxs = self.get_global_vec3(OFS_PARM2);
                if ent < self.edicts.len() {
                    self.edicts[ent].set_vec3(EV_MINS, mins);
                    self.edicts[ent].set_vec3(EV_MAXS, maxs);
                    self.edicts[ent].set_vec3(
                        EV_SIZE,
                        [maxs[0] - mins[0], maxs[1] - mins[1], maxs[2] - mins[2]],
                    );
                    let org = self.edicts[ent].get_vec3(EV_ORIGIN);
                    self.edicts[ent].set_vec3(
                        EV_ABSMIN,
                        [org[0] + mins[0] - 1.0, org[1] + mins[1] - 1.0, org[2] + mins[2] - 1.0],
                    );
                    self.edicts[ent].set_vec3(
                        EV_ABSMAX,
                        [org[0] + maxs[0] + 1.0, org[1] + maxs[1] + 1.0, org[2] + maxs[2] + 1.0],
                    );
                }
            }
            BuiltinOp::RANDOM => {
                let r = fx.next_random();
                self.set_global_f32(OFS_RETURN, r);
            }
            BuiltinOp::SOUND => {
                let ent = self.get_global_i32(OFS_PARM0) as usize;
                let chan = self.get_global_f32(OFS_PARM1) as i32;
                let sample = self.string_at(self.get_global_i32(OFS_PARM2));
                let vol = self.get_global_f32(OFS_PARM3);
                let atten = self.get_global_f32(OFS_PARM4);
                let org = if ent < self.edicts.len() {
                    self.edicts[ent].get_vec3(EV_ORIGIN)
                } else {
                    [0.0, 0.0, 0.0]
                };
                fx.sounds.push(SoundEvent {
                    ent_idx: ent,
                    channel: chan,
                    sample: sample,
                    volume: vol,
                    attenuation: atten,
                    origin: org,
                    is_ambient: false,
                });
            }
            BuiltinOp::NORMALIZE => {
                let v = self.get_global_vec3(OFS_PARM0);
                let (nv, _) = vec3_normalize(v);
                self.set_global_vec3(OFS_RETURN, nv);
            }
            BuiltinOp::ERROR | BuiltinOp::OBJERROR => {
                let msg = self.concat_varargs(0);
                fx.last_error = Some(msg.clone());
                fx.prints.push(msg);
            }
            BuiltinOp::VLEN => {
                let v = self.get_global_vec3(OFS_PARM0);
                self.set_global_f32(OFS_RETURN, vec3_length(v));
            }
            BuiltinOp::VECTOYAW => {
                let v = self.get_global_vec3(OFS_PARM0);
                let yaw = if v[1] == 0.0 && v[0] == 0.0 {
                    0.0
                } else {
                    let mut y = (v[1].atan2(v[0]) * RAD2DEG).floor();
                    if y < 0.0 {
                        y = y + 360.0;
                    }
                    y
                };
                self.set_global_f32(OFS_RETURN, yaw);
            }
            BuiltinOp::SPAWN => {
                let cur_time = self.get_global_f32(GL_TIME);
                let idx = self.spawn_edict(cur_time);
                self.set_global_i32(OFS_RETURN, idx as i32);
            }
            BuiltinOp::REMOVE => {
                let ent = self.get_global_i32(OFS_PARM0) as usize;
                let cur_time = self.get_global_f32(GL_TIME);
                self.free_edict(ent, cur_time);
            }
            BuiltinOp::TRACELINE => {
                let v1 = self.get_global_vec3(OFS_PARM0);
                let v2 = self.get_global_vec3(OFS_PARM1);
                let nomonsters = self.get_global_f32(OFS_PARM2) as i32;
                let ignore_ent = self.get_global_i32(OFS_PARM3) as usize;
                let tr = match bsp {
                    Some(world_bsp) => {
                        let mtype = if nomonsters != 0 {
                            MOVE_NOMONSTERS
                        } else {
                            MOVE_NORMAL
                        };
                        sv_move(world_bsp, self, v1, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], v2, mtype, ignore_ent)
                    }
                    None => BuiltinTraceResult::clear(v2),
                };
                self.set_trace_globals(&tr);
            }
            BuiltinOp::CHECKCLIENT => {
                self.builtin_checkclient(bsp);
            }
            BuiltinOp::FIND => {
                let start_ent = (self.get_global_i32(OFS_PARM0) as usize) + 1;
                let fld = self.get_global_i32(OFS_PARM1) as usize;
                let target = self.string_at(self.get_global_i32(OFS_PARM2));
                let mut found: i32 = 0;
                let mut e = start_ent;
                while e < self.num_edicts {
                    if !self.edicts[e].free {
                        let s = self.string_at(self.edicts[e].get_i32(fld));
                        if s == target {
                            found = e as i32;
                            break;
                        }
                    }
                    e = e + 1;
                }
                self.set_global_i32(OFS_RETURN, found);
            }
            BuiltinOp::PRECACHE_SOUND => {
                let s_ofs = self.get_global_i32(OFS_PARM0);
                let name = self.string_at(s_ofs);
                let _ = fx.find_or_add_sound(&name);
                self.set_global_i32(OFS_RETURN, s_ofs);
            }
            BuiltinOp::PRECACHE_MODEL => {
                let s_ofs = self.get_global_i32(OFS_PARM0);
                let name = self.string_at(s_ofs);
                let _ = fx.find_or_add_model(&name);
                self.set_global_i32(OFS_RETURN, s_ofs);
            }
            BuiltinOp::STUFFCMD => {
                let cmd = self.string_at(self.get_global_i32(OFS_PARM1));
                fx.stuffed_cmds.push(cmd);
            }
            BuiltinOp::FINDRADIUS => {
                let org = self.get_global_vec3(OFS_PARM0);
                let rad = self.get_global_f32(OFS_PARM1);
                let rad2 = rad * rad;
                let mut chain: i32 = 0;
                let mut e: usize = 1;
                while e < self.num_edicts {
                    if !self.edicts[e].free {
                        let eo = self.edicts[e].get_vec3(EV_ORIGIN);
                        let emin = self.edicts[e].get_vec3(EV_MINS);
                        let emax = self.edicts[e].get_vec3(EV_MAXS);
                        let cx = eo[0] + (emin[0] + emax[0]) * 0.5 - org[0];
                        let cy = eo[1] + (emin[1] + emax[1]) * 0.5 - org[1];
                        let cz = eo[2] + (emin[2] + emax[2]) * 0.5 - org[2];
                        if cx * cx + cy * cy + cz * cz <= rad2 {
                            self.edicts[e].set_i32(EV_CHAIN, chain);
                            chain = e as i32;
                        }
                    }
                    e = e + 1;
                }
                self.set_global_i32(OFS_RETURN, chain);
            }
            BuiltinOp::BPRINT | BuiltinOp::DPRINT => {
                let msg = self.concat_varargs(0);
                fx.prints.push(msg);
            }
            BuiltinOp::SPRINT => {
                let msg = self.concat_varargs(1);
                fx.prints.push(msg);
            }
            BuiltinOp::FTOS => {
                let v = self.get_global_f32(OFS_PARM0);
                let text = format_f32_compact(v);
                let ofs = self.alloc_string(&text);
                self.set_global_i32(OFS_RETURN, ofs);
            }
            BuiltinOp::VTOS => {
                let v = self.get_global_vec3(OFS_PARM0);
                let mut text = String::from("'");
                text.push_str(&format_f32_compact(v[0]));
                text.push(' ');
                text.push_str(&format_f32_compact(v[1]));
                text.push(' ');
                text.push_str(&format_f32_compact(v[2]));
                text.push('\'');
                let ofs = self.alloc_string(&text);
                self.set_global_i32(OFS_RETURN, ofs);
            }
            BuiltinOp::WALKMOVE => {
                let self_ent = self.get_global_i32(GL_SELF) as usize;
                let yaw = self.get_global_f32(OFS_PARM0) * (3.14159265 / 180.0);
                let dist = self.get_global_f32(OFS_PARM1);
                if self_ent < self.edicts.len() {
                    let step_xy = [yaw.cos() * dist, yaw.sin() * dist];
                    let moved = match bsp {
                        Some(world_bsp) => sv_movestep(world_bsp, self, self_ent, step_xy, true, fx),
                        None => {
                            let org = self.edicts[self_ent].get_vec3(EV_ORIGIN);
                            self.edicts[self_ent].set_vec3(
                                EV_ORIGIN,
                                [org[0] + step_xy[0], org[1] + step_xy[1], org[2]],
                            );
                            true
                        }
                    };
                    self.set_global_f32(OFS_RETURN, if moved { 1.0 } else { 0.0 });
                } else {
                    self.set_global_f32(OFS_RETURN, 0.0);
                }
            }
            BuiltinOp::DROPTOFLOOR => {
                let self_ent = self.get_global_i32(GL_SELF) as usize;
                if self_ent < self.edicts.len() {
                    let org = self.edicts[self_ent].get_vec3(EV_ORIGIN);
                    let dropped = match bsp {
                        Some(world_bsp) => {
                            let mins = self.edicts[self_ent].get_vec3(EV_MINS);
                            let maxs = self.edicts[self_ent].get_vec3(EV_MAXS);
                            let end = [org[0], org[1], org[2] - 256.0];
                            let tr = sv_move(world_bsp, self, org, mins, maxs, end, MOVE_NORMAL, self_ent);
                            if tr.fraction == 1.0 || tr.allsolid {
                                false
                            } else {
                                self.edicts[self_ent].set_vec3(EV_ORIGIN, tr.endpos);
                                let flags = (self.edicts[self_ent].get_f32(EV_FLAGS) as i32) | 512;
                                self.edicts[self_ent].set_f32(EV_FLAGS, flags as f32);
                                self.edicts[self_ent].set_i32(EV_GROUNDENTITY, tr.ent_idx);
                                true
                            }
                        }
                        None => {
                            let flags = (self.edicts[self_ent].get_f32(EV_FLAGS) as i32) | 512;
                            self.edicts[self_ent].set_f32(EV_FLAGS, flags as f32);
                            true
                        }
                    };
                    self.set_global_f32(OFS_RETURN, if dropped { 1.0 } else { 0.0 });
                } else {
                    self.set_global_f32(OFS_RETURN, 0.0);
                }
            }
            BuiltinOp::LIGHTSTYLE => {
                let st = self.get_global_f32(OFS_PARM0) as usize;
                let pat = self.string_at(self.get_global_i32(OFS_PARM1));
                fx.lightstyles.push(LightStyleEvent {
                    style: st,
                    pattern: pat,
                });
            }
            BuiltinOp::RINT => {
                let f = self.get_global_f32(OFS_PARM0);
                let r = if f > 0.0 {
                    ((f + 0.5) as i32) as f32
                } else {
                    ((f - 0.5) as i32) as f32
                };
                self.set_global_f32(OFS_RETURN, r);
            }
            BuiltinOp::FLOOR => {
                let f = self.get_global_f32(OFS_PARM0);
                self.set_global_f32(OFS_RETURN, f.floor());
            }
            BuiltinOp::CEIL => {
                let f = self.get_global_f32(OFS_PARM0);
                self.set_global_f32(OFS_RETURN, f.ceil());
            }
            BuiltinOp::CHECKBOTTOM => {
                let ent = self.get_global_i32(OFS_PARM0) as usize;
                let ok = match bsp {
                    Some(world_bsp) => sv_check_bottom(world_bsp, self, ent),
                    None => true,
                };
                self.set_global_f32(OFS_RETURN, if ok { 1.0 } else { 0.0 });
            }
            BuiltinOp::POINTCONTENTS => {
                let p = self.get_global_vec3(OFS_PARM0);
                let cont = match bsp {
                    Some(world_bsp) => {
                        let head = if world_bsp.submodels.is_empty() {
                            0
                        } else {
                            world_bsp.submodels[0].headnode[0]
                        };
                        hull_point_contents(world_bsp, 0, head, p)
                    }
                    None => CONTENTS_EMPTY,
                };
                self.set_global_f32(OFS_RETURN, cont as f32);
            }
            BuiltinOp::FABS => {
                let f = self.get_global_f32(OFS_PARM0);
                self.set_global_f32(OFS_RETURN, f.abs());
            }
            BuiltinOp::AIM => {
                self.builtin_aim(fx, bsp);
            }
            BuiltinOp::CVAR => {
                let name = self.string_at(self.get_global_i32(OFS_PARM0));
                let val = fx.get_cvar_val(&name);
                self.set_global_f32(OFS_RETURN, val);
            }
            BuiltinOp::LOCALCMD => {
                let cmd = self.string_at(self.get_global_i32(OFS_PARM0));
                fx.local_cmds.push(cmd);
            }
            BuiltinOp::NEXTENT => {
                let mut idx = (self.get_global_i32(OFS_PARM0) as usize) + 1;
                let mut res: i32 = 0;
                while idx < self.num_edicts {
                    if !self.edicts[idx].free {
                        res = idx as i32;
                        break;
                    }
                    idx = idx + 1;
                }
                self.set_global_i32(OFS_RETURN, res);
            }
            BuiltinOp::PARTICLE => {
                let org = self.get_global_vec3(OFS_PARM0);
                let dir = self.get_global_vec3(OFS_PARM1);
                let color = self.get_global_f32(OFS_PARM2) as u8;
                let count = self.get_global_f32(OFS_PARM3) as i32;
                fx.particles.push(ParticleEvent {
                    origin: org,
                    dir: dir,
                    color: color,
                    count: count,
                });
            }
            BuiltinOp::CHANGEYAW => {
                let self_ent = self.get_global_i32(GL_SELF) as usize;
                if self_ent < self.edicts.len() {
                    let mut angles = self.edicts[self_ent].get_vec3(EV_ANGLES);
                    let current = anglemod(angles[1]);
                    let ideal = self.edicts[self_ent].get_f32(EV_IDEAL_YAW);
                    let speed = self.edicts[self_ent].get_f32(EV_YAW_SPEED);
                    let mut move_delta = ideal - current;
                    if ideal > current {
                        if move_delta >= 180.0 {
                            move_delta = move_delta - 360.0;
                        }
                    } else if move_delta <= -180.0 {
                        move_delta = move_delta + 360.0;
                    }
                    if move_delta > 0.0 {
                        if move_delta > speed {
                            move_delta = speed;
                        }
                    } else if move_delta < -speed {
                        move_delta = -speed;
                    }
                    angles[1] = anglemod(current + move_delta);
                    self.edicts[self_ent].set_vec3(EV_ANGLES, angles);
                }
            }
            BuiltinOp::VECTOANGLES => {
                let v = self.get_global_vec3(OFS_PARM0);
                let ang = vectoangles(v);
                self.set_global_vec3(OFS_RETURN, ang);
            }
            BuiltinOp::WRITE_BYTE => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let b = (self.get_global_f32(OFS_PARM1) as i32) as u8;
                fx.msg_buf.push(b);
            }
            BuiltinOp::WRITE_CHAR => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let b = (self.get_global_f32(OFS_PARM1) as i32) as u8;
                fx.msg_buf.push(b);
            }
            BuiltinOp::WRITE_SHORT => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let v = self.get_global_f32(OFS_PARM1) as i16;
                fx.msg_buf.extend_from_slice(&i16::to_le_bytes(v));
            }
            BuiltinOp::WRITE_LONG => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let v = self.get_global_f32(OFS_PARM1) as i32;
                fx.msg_buf.extend_from_slice(&i32::to_le_bytes(v));
            }
            BuiltinOp::WRITE_COORD => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let v = (self.get_global_f32(OFS_PARM1) * 8.0) as i16;
                fx.msg_buf.extend_from_slice(&i16::to_le_bytes(v));
            }
            BuiltinOp::WRITE_ANGLE => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let v = (((self.get_global_f32(OFS_PARM1) * 256.0) / 360.0) as i32 & 255) as u8;
                fx.msg_buf.push(v);
            }
            BuiltinOp::WRITE_STRING => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let s = self.string_at(self.get_global_i32(OFS_PARM1));
                fx.msg_buf.extend_from_slice(s.as_bytes());
                fx.msg_buf.push(0);
            }
            BuiltinOp::WRITE_ENTITY => {
                fx.msg_dest = self.get_global_f32(OFS_PARM0) as i32;
                let ent = self.get_global_i32(OFS_PARM1) as i16;
                fx.msg_buf.extend_from_slice(&i16::to_le_bytes(ent));
            }
            BuiltinOp::MOVETOGOAL => {
                let dist = self.get_global_f32(OFS_PARM0);
                let self_ent = self.get_global_i32(GL_SELF) as usize;
                if self_ent < self.edicts.len() {
                    match bsp {
                        Some(world_bsp) => sv_move_to_goal(world_bsp, self, self_ent, dist, fx),
                        None => {
                            let yaw = self.edicts[self_ent].get_vec3(EV_ANGLES)[1]
                                * (3.14159265 / 180.0);
                            let mut org = self.edicts[self_ent].get_vec3(EV_ORIGIN);
                            org[0] = org[0] + yaw.cos() * dist;
                            org[1] = org[1] + yaw.sin() * dist;
                            self.edicts[self_ent].set_vec3(EV_ORIGIN, org);
                        }
                    }
                }
            }
            BuiltinOp::PRECACHE_FILE => {
                let s_ofs = self.get_global_i32(OFS_PARM0);
                self.set_global_i32(OFS_RETURN, s_ofs);
            }
            BuiltinOp::MAKESTATIC => {
                let ent = self.get_global_i32(OFS_PARM0) as usize;
                if ent > 0 && ent < self.edicts.len() {
                    fx.static_entities.push(ent);
                    let cur_time = self.get_global_f32(GL_TIME);
                    self.free_edict(ent, cur_time);
                }
            }
            BuiltinOp::CHANGELEVEL => {
                let map = self.string_at(self.get_global_i32(OFS_PARM0));
                fx.changelevel = Some(map);
            }
            BuiltinOp::CVAR_SET => {
                let name = self.string_at(self.get_global_i32(OFS_PARM0));
                let val = self.string_at(self.get_global_i32(OFS_PARM1));
                let fval = parse_f32_simple(&val);
                fx.register_cvar_snapshot(&name, fval);
                fx.cvar_sets.push(CvarSetEvent {
                    name: name,
                    value: val,
                });
            }
            BuiltinOp::CENTERPRINT => {
                let msg = self.concat_varargs(1);
                fx.centerprint = Some(msg);
            }
            BuiltinOp::AMBIENTSOUND => {
                let org = self.get_global_vec3(OFS_PARM0);
                let sample = self.string_at(self.get_global_i32(OFS_PARM1));
                let vol = self.get_global_f32(OFS_PARM2);
                let atten = self.get_global_f32(OFS_PARM3);
                fx.sounds.push(SoundEvent {
                    ent_idx: 0,
                    channel: 0,
                    sample: sample,
                    volume: vol,
                    attenuation: atten,
                    origin: org,
                    is_ambient: true,
                });
            }
            BuiltinOp::SETSPAWNPARMS => {
                let mut pi: usize = 0;
                while pi < 16 {
                    self.set_global_f32(GL_PARM1 + pi, fx.spawn_parms[pi]);
                    pi = pi + 1;
                }
            }
            BuiltinOp::NONE => {}
        }
    }

    fn builtin_checkclient(&mut self, bsp: Option<&BspModel>) {
        // Authentic WinQuake PF_checkclient: PVS check + FL_NOTARGET gating.
        let mut found_player: i32 = 0;
        if self.num_edicts > 1 && !self.edicts[1].free {
            let pflags = self.edicts[1].get_f32(EV_FLAGS) as i32;
            if (pflags & FL_NOTARGET) == 0 {
                let self_ent = self.get_global_i32(GL_SELF) as usize;
                match bsp {
                    Some(world_bsp) => {
                        if self_ent < self.edicts.len() && !world_bsp.leafs.is_empty() {
                            let sorg = self.edicts[self_ent].get_vec3(EV_ORIGIN);
                            let svofs = self.edicts[self_ent].get_vec3(EV_VIEW_OFS);
                            let seye = [sorg[0] + svofs[0], sorg[1] + svofs[1], sorg[2] + svofs[2]];
                            let porg = self.edicts[1].get_vec3(EV_ORIGIN);
                            let pvofs = self.edicts[1].get_vec3(EV_VIEW_OFS);
                            let peye = [porg[0] + pvofs[0], porg[1] + pvofs[1], porg[2] + pvofs[2]];
                            let sleaf = world_bsp.point_in_leaf(seye);
                            let pleaf = world_bsp.point_in_leaf(peye);
                            let pvs = world_bsp.leaf_pvs(pleaf);
                            if BspModel::pvs_leaf_visible(&pvs, sleaf) {
                                found_player = 1;
                            }
                        } else {
                            found_player = 1;
                        }
                    }
                    None => {
                        found_player = 1;
                    }
                }
            }
        }
        self.set_global_i32(OFS_RETURN, found_player);
    }

    fn builtin_aim(&mut self, fx: &BuiltinEffects, bsp: Option<&BspModel>) {
        // Authentic WinQuake PF_aim: vertical/cone auto-aim toward visible damageable entities.
        let ent = self.get_global_i32(OFS_PARM0) as usize;
        let fwd = self.get_global_vec3(GL_V_FORWARD);
        let mut best_dir = fwd;
        if let Some(world_bsp) = bsp {
            if ent < self.edicts.len() && !self.edicts[ent].free {
                let mut start = self.edicts[ent].get_vec3(EV_ORIGIN);
                start[2] = start[2] + 20.0;
                let end_fwd = [
                    start[0] + fwd[0] * 2048.0,
                    start[1] + fwd[1] * 2048.0,
                    start[2] + fwd[2] * 2048.0,
                ];
                let tr0 = sv_move(world_bsp, self, start, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], end_fwd, MOVE_NORMAL, ent);
                let direct_hit = tr0.ent_idx > 0
                    && (tr0.ent_idx as usize) < self.edicts.len()
                    && self.edicts[tr0.ent_idx as usize].get_f32(EV_TAKEDAMAGE) > 0.0;
                if !direct_hit {
                    let mut sv_aim = fx.get_cvar_val("sv_aim");
                    if sv_aim <= 0.0 {
                        sv_aim = 0.93;
                    }
                    let mut best_dist = sv_aim;
                    let mut check: usize = 1;
                    while check < self.num_edicts {
                        if check != ent
                            && !self.edicts[check].free
                            && self.edicts[check].get_f32(EV_TAKEDAMAGE) > 0.0
                        {
                            let eo = self.edicts[check].get_vec3(EV_ORIGIN);
                            let emin = self.edicts[check].get_vec3(EV_MINS);
                            let emax = self.edicts[check].get_vec3(EV_MAXS);
                            let target = [
                                eo[0] + 0.5 * (emin[0] + emax[0]),
                                eo[1] + 0.5 * (emin[1] + emax[1]),
                                eo[2] + 0.5 * (emin[2] + emax[2]),
                            ];
                            let (dir, len) = vec3_normalize(vec3_sub(target, start));
                            if len > 1.0 && len < 2048.0 {
                                let dist_dot = vec3_dot(dir, fwd);
                                if dist_dot > best_dist {
                                    let tr = sv_move(
                                        world_bsp,
                                        self,
                                        start,
                                        [0.0, 0.0, 0.0],
                                        [0.0, 0.0, 0.0],
                                        target,
                                        MOVE_NORMAL,
                                        ent,
                                    );
                                    if tr.ent_idx == (check as i32) {
                                        best_dist = dist_dot;
                                        best_dir = [fwd[0], fwd[1], dir[2]];
                                    }
                                }
                            }
                        }
                        check = check + 1;
                    }
                }
            }
        }
        self.set_global_vec3(OFS_RETURN, best_dir);
    }

    fn concat_varargs(&self, first_arg: usize) -> String {
        let mut out = String::new();
        let mut i = first_arg;
        while i < self.argc && i < 8 {
            let s = self.string_at(self.get_global_i32(OFS_PARM0 + i * 3));
            out.push_str(&s);
            i = i + 1;
        }
        out
    }
}

fn next_ent_token(bytes: &[u8], pos: &mut usize) -> String {
    while *pos < bytes.len() {
        let b = bytes[*pos];
        if b <= b' ' {
            *pos = *pos + 1;
            continue;
        }
        if b == b'/' && *pos + 1 < bytes.len() && bytes[*pos + 1] == b'/' {
            while *pos < bytes.len() && bytes[*pos] != b'\n' {
                *pos = *pos + 1;
            }
            continue;
        }
        break;
    }
    if *pos >= bytes.len() {
        return String::new();
    }
    let mut out = String::new();
    if bytes[*pos] == b'"' {
        *pos = *pos + 1;
        while *pos < bytes.len() && bytes[*pos] != b'"' {
            out.push(bytes[*pos] as char);
            *pos = *pos + 1;
        }
        if *pos < bytes.len() && bytes[*pos] == b'"' {
            *pos = *pos + 1;
        }
        return out;
    }
    if bytes[*pos] == b'{' || bytes[*pos] == b'}' {
        out.push(bytes[*pos] as char);
        *pos = *pos + 1;
        return out;
    }
    while *pos < bytes.len() && bytes[*pos] > b' ' && bytes[*pos] != b'{' && bytes[*pos] != b'}' {
        out.push(bytes[*pos] as char);
        *pos = *pos + 1;
    }
    out
}

fn parse_vec3_text(val: &str) -> [f32; 3] {
    let b = val.as_bytes();
    let mut out = [0.0f32; 3];
    let mut pos: usize = 0;
    let mut comp: usize = 0;
    while comp < 3 {
        while pos < b.len() && (b[pos] == b' ' || b[pos] == b'\t') {
            pos = pos + 1;
        }
        let mut tok = String::new();
        while pos < b.len() && b[pos] != b' ' && b[pos] != b'\t' {
            tok.push(b[pos] as char);
            pos = pos + 1;
        }
        if !tok.is_empty() {
            out[comp] = parse_f32_simple(&tok);
        }
        comp = comp + 1;
    }
    out
}
