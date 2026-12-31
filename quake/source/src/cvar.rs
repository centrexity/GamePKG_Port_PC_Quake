// Quake console variable (cvar) and command (cmd) system (cvar.c, cmd.c).
//
// Zero function pointers or closures: commands dispatch through explicit
// `CmdAction` enum + match.

use crate::qmath::{ascii_eq_ignore_case, format_f32_compact, parse_f32_simple};

pub struct Cvar {
    pub name: String,
    pub string: String,
    pub value: f32,
    pub archive: bool,
    pub server: bool,
}

pub struct CvarRegistry {
    pub vars: Vec<Cvar>,
    pub generation: u64,
}

impl CvarRegistry {
    pub fn new() -> CvarRegistry {
        let mut reg = CvarRegistry {
            vars: Vec::new(),
            generation: 1,
        };
        reg.register("sv_gravity", "800", false, true);
        reg.register("sv_friction", "4", false, true);
        reg.register("sv_stopspeed", "100", false, false);
        reg.register("sv_accelerate", "10", false, false);
        reg.register("sv_maxspeed", "320", false, true);
        reg.register("sv_maxvelocity", "2000", false, false);
        reg.register("sv_nostep", "0", false, false);
        reg.register("edgefriction", "2", false, false);
        reg.register("sv_idealpitchscale", "0.8", false, false);
        reg.register("skill", "1", false, false);
        reg.register("deathmatch", "0", false, false);
        reg.register("coop", "0", false, false);
        reg.register("teamplay", "0", false, true);
        reg.register("fraglimit", "0", false, true);
        reg.register("timelimit", "0", false, true);
        reg.register("samelevel", "0", false, false);
        reg.register("noexit", "0", false, true);
        reg.register("hostname", "UNNAMED", true, false);
        reg.register("_cl_name", "player", true, false);
        reg.register("_cl_color", "0", true, false);
        reg.register("fov", "90", false, false);
        reg.register("gamma", "1", true, false);
        reg.register("viewsize", "100", true, false);
        reg.register("crosshair", "0", true, false);
        reg.register("sensitivity", "3", true, false);
        reg.register("m_pitch", "0.022", true, false);
        reg.register("m_yaw", "0.022", true, false);
        reg.register("m_forward", "1", true, false);
        reg.register("m_side", "0.8", true, false);
        reg.register("lookstrafe", "0", true, false);
        reg.register("lookspring", "0", true, false);
        reg.register("freelook", "1", true, false);
        reg.register("cl_forwardspeed", "200", true, false);
        reg.register("cl_backspeed", "200", true, false);
        reg.register("cl_sidespeed", "350", false, false);
        reg.register("cl_upspeed", "200", false, false);
        reg.register("cl_yawspeed", "140", false, false);
        reg.register("cl_pitchspeed", "150", false, false);
        reg.register("cl_movespeedkey", "2.0", false, false);
        reg.register("cl_anglespeedkey", "1.5", false, false);
        reg.register("cl_bob", "0.02", false, false);
        reg.register("cl_bobcycle", "0.6", false, false);
        reg.register("cl_bobup", "0.5", false, false);
        reg.register("volume", "0.7", true, false);
        reg.register("bgmvolume", "1", true, false);
        reg.register("nosound", "0", false, false);
        reg.register("r_drawviewmodel", "1", false, false);
        reg.register("r_fullbright", "0", false, false);
        reg.register("r_waterwarp", "1", false, false);
        reg.register("scr_conspeed", "300", false, false);
        reg.register("developer", "0", false, false);
        reg.register("registered", "0", false, false);
        reg
    }

    pub fn register(&mut self, name: &str, default_val: &str, archive: bool, server: bool) {
        if self.find_index(name).is_some() {
            return;
        }
        let value = parse_f32_simple(default_val);
        self.vars.push(Cvar {
            name: String::from(name),
            string: String::from(default_val),
            value: value,
            archive: archive,
            server: server,
        });
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn find_index(&self, name: &str) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.vars.len() {
            if ascii_eq_ignore_case(&self.vars[i].name, name) {
                return Some(i);
            }
            i = i + 1;
        }
        None
    }

    pub fn get_value(&self, name: &str) -> f32 {
        match self.find_index(name) {
            Some(idx) => self.vars[idx].value,
            None => 0.0,
        }
    }

    pub fn get_string<'a>(&'a self, name: &str) -> &'a str {
        match self.find_index(name) {
            Some(idx) => self.vars[idx].string.as_str(),
            None => "",
        }
    }

    pub fn set(&mut self, name: &str, value_str: &str) -> bool {
        match self.find_index(name) {
            Some(idx) => {
                self.vars[idx].string = String::from(value_str);
                self.vars[idx].value = parse_f32_simple(value_str);
                self.generation = self.generation.wrapping_add(1);
                true
            }
            None => false,
        }
    }

    pub fn set_value(&mut self, name: &str, value: f32) -> bool {
        let text = format_f32_compact(value);
        self.set(name, &text)
    }

    pub fn complete_prefix(&self, prefix: &str) -> Option<String> {
        let p = prefix.as_bytes();
        let mut i: usize = 0;
        while i < self.vars.len() {
            let nb = self.vars[i].name.as_bytes();
            if nb.len() >= p.len() {
                let mut ok = true;
                let mut k: usize = 0;
                while k < p.len() {
                    if crate::qmath::ascii_lower_byte(nb[k])
                        != crate::qmath::ascii_lower_byte(p[k])
                    {
                        ok = false;
                        break;
                    }
                    k = k + 1;
                }
                if ok {
                    return Some(self.vars[i].name.clone());
                }
            }
            i = i + 1;
        }
        None
    }
}

pub struct CmdAlias {
    pub name: String,
    pub value: String,
}

pub struct CmdBuffer {
    pub text: String,
    pub aliases: Vec<CmdAlias>,
    pub wait_flag: bool,
}

impl CmdBuffer {
    pub fn new() -> CmdBuffer {
        CmdBuffer {
            text: String::new(),
            aliases: Vec::new(),
            wait_flag: false,
        }
    }

    pub fn add_text(&mut self, cmd: &str) {
        self.text.push_str(cmd);
        if !cmd.ends_with('\n') && !cmd.ends_with(';') {
            self.text.push('\n');
        }
    }

    pub fn insert_text(&mut self, cmd: &str) {
        let mut combined = String::from(cmd);
        if !cmd.ends_with('\n') && !cmd.ends_with(';') {
            combined.push('\n');
        }
        combined.push_str(&self.text);
        self.text = combined;
    }

    pub fn set_alias(&mut self, name: &str, value: &str) {
        let mut i: usize = 0;
        while i < self.aliases.len() {
            if ascii_eq_ignore_case(&self.aliases[i].name, name) {
                self.aliases[i].value = String::from(value);
                return;
            }
            i = i + 1;
        }
        self.aliases.push(CmdAlias {
            name: String::from(name),
            value: String::from(value),
        });
    }

    pub fn find_alias(&self, name: &str) -> Option<String> {
        let mut i: usize = 0;
        while i < self.aliases.len() {
            if ascii_eq_ignore_case(&self.aliases[i].name, name) {
                return Some(self.aliases[i].value.clone());
            }
            i = i + 1;
        }
        None
    }

    // Pop one semicolon- or newline-delimited command line from the buffer.
    pub fn pop_line(&mut self) -> Option<String> {
        if self.wait_flag || self.text.is_empty() {
            return None;
        }
        let bytes = self.text.as_bytes();
        let mut in_quotes = false;
        let mut split_at: usize = bytes.len();
        let mut i: usize = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' {
                in_quotes = !in_quotes;
            } else if (!in_quotes && b == b';') || b == b'\n' {
                split_at = i;
                break;
            }
            i = i + 1;
        }
        let mut line = String::new();
        let mut k: usize = 0;
        while k < split_at {
            line.push(bytes[k] as char);
            k = k + 1;
        }
        let next_start = if split_at < bytes.len() {
            split_at + 1
        } else {
            bytes.len()
        };
        let mut rem = String::new();
        let mut r = next_start;
        while r < bytes.len() {
            rem.push(bytes[r] as char);
            r = r + 1;
        }
        self.text = rem;
        Some(line)
    }
}

// Tokenize a single Quake console command line (matching Cmd_TokenizeString).
pub fn tokenize_line(line: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let bytes = line.as_bytes();
    let mut i: usize = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] <= b' ' {
            i = i + 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            break;
        }
        let mut tok = String::new();
        if bytes[i] == b'"' {
            i = i + 1;
            while i < bytes.len() && bytes[i] != b'"' {
                tok.push(bytes[i] as char);
                i = i + 1;
            }
            if i < bytes.len() && bytes[i] == b'"' {
                i = i + 1;
            }
        } else {
            while i < bytes.len() && bytes[i] > b' ' {
                tok.push(bytes[i] as char);
                i = i + 1;
            }
        }
        tokens.push(tok);
    }
    tokens
}

// Parse one Quake COM_Parse token from entity lump / config text.
// Returns (token, next_offset).
pub fn com_parse(text: &str, mut ofs: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    loop {
        while ofs < bytes.len() && bytes[ofs] <= b' ' {
            ofs = ofs + 1;
        }
        if ofs >= bytes.len() {
            return None;
        }
        if bytes[ofs] == b'/' && ofs + 1 < bytes.len() && bytes[ofs + 1] == b'/' {
            while ofs < bytes.len() && bytes[ofs] != b'\n' {
                ofs = ofs + 1;
            }
            continue;
        }
        break;
    }
    let mut tok = String::new();
    if bytes[ofs] == b'"' {
        ofs = ofs + 1;
        while ofs < bytes.len() && bytes[ofs] != b'"' {
            tok.push(bytes[ofs] as char);
            ofs = ofs + 1;
        }
        if ofs < bytes.len() && bytes[ofs] == b'"' {
            ofs = ofs + 1;
        }
        return Some((tok, ofs));
    }
    if bytes[ofs] == b'{' || bytes[ofs] == b'}' || bytes[ofs] == b'(' || bytes[ofs] == b')' {
        tok.push(bytes[ofs] as char);
        return Some((tok, ofs + 1));
    }
    while ofs < bytes.len() && bytes[ofs] > b' ' {
        let c = bytes[ofs];
        if c == b'{' || c == b'}' || c == b'(' || c == b')' || c == b'"' {
            break;
        }
        tok.push(c as char);
        ofs = ofs + 1;
    }
    Some((tok, ofs))
}

pub enum CmdAction {
    NONE,
    ECHO,
    EXEC,
    ALIAS,
    WAIT,
    BIND,
    UNBIND,
    UNBINDALL,
    MAP,
    CHANGELEVEL,
    PLAYDEMO,
    STARTDEMOS,
    STOPDEMO,
    DISCONNECT,
    SAVE,
    LOAD,
    QUIT,
    GOD,
    NOCLIP,
    NOTARGET,
    IMPULSE,
    GIVE,
    STATUS,
    CVARLIST,
    DIR,
    CONNECT,
    LISTEN,
    TOGGLECONSOLE,
    TOGGLEMENU,
    CLEAR,
    VERSION,
    BF,
    BUTTON_PLUS,
    BUTTON_MINUS,
}

pub fn classify_command(name: &str) -> CmdAction {
    if name.starts_with("+") {
        return CmdAction::BUTTON_PLUS;
    }
    if name.starts_with("-") {
        return CmdAction::BUTTON_MINUS;
    }
    if ascii_eq_ignore_case(name, "echo") {
        return CmdAction::ECHO;
    }
    if ascii_eq_ignore_case(name, "exec") {
        return CmdAction::EXEC;
    }
    if ascii_eq_ignore_case(name, "alias") {
        return CmdAction::ALIAS;
    }
    if ascii_eq_ignore_case(name, "wait") {
        return CmdAction::WAIT;
    }
    if ascii_eq_ignore_case(name, "bind") {
        return CmdAction::BIND;
    }
    if ascii_eq_ignore_case(name, "unbind") {
        return CmdAction::UNBIND;
    }
    if ascii_eq_ignore_case(name, "unbindall") {
        return CmdAction::UNBINDALL;
    }
    if ascii_eq_ignore_case(name, "map") {
        return CmdAction::MAP;
    }
    if ascii_eq_ignore_case(name, "changelevel") {
        return CmdAction::CHANGELEVEL;
    }
    if ascii_eq_ignore_case(name, "playdemo") {
        return CmdAction::PLAYDEMO;
    }
    if ascii_eq_ignore_case(name, "startdemos") {
        return CmdAction::STARTDEMOS;
    }
    if ascii_eq_ignore_case(name, "stopdemo") {
        return CmdAction::STOPDEMO;
    }
    if ascii_eq_ignore_case(name, "disconnect") {
        return CmdAction::DISCONNECT;
    }
    if ascii_eq_ignore_case(name, "save") {
        return CmdAction::SAVE;
    }
    if ascii_eq_ignore_case(name, "load") {
        return CmdAction::LOAD;
    }
    if ascii_eq_ignore_case(name, "quit") {
        return CmdAction::QUIT;
    }
    if ascii_eq_ignore_case(name, "god") {
        return CmdAction::GOD;
    }
    if ascii_eq_ignore_case(name, "noclip") {
        return CmdAction::NOCLIP;
    }
    if ascii_eq_ignore_case(name, "notarget") {
        return CmdAction::NOTARGET;
    }
    if ascii_eq_ignore_case(name, "impulse") {
        return CmdAction::IMPULSE;
    }
    if ascii_eq_ignore_case(name, "give") {
        return CmdAction::GIVE;
    }
    if ascii_eq_ignore_case(name, "status") {
        return CmdAction::STATUS;
    }
    if ascii_eq_ignore_case(name, "cvarlist") {
        return CmdAction::CVARLIST;
    }
    if ascii_eq_ignore_case(name, "dir") {
        return CmdAction::DIR;
    }
    if ascii_eq_ignore_case(name, "connect") {
        return CmdAction::CONNECT;
    }
    if ascii_eq_ignore_case(name, "listen") {
        return CmdAction::LISTEN;
    }
    if ascii_eq_ignore_case(name, "toggleconsole") {
        return CmdAction::TOGGLECONSOLE;
    }
    if ascii_eq_ignore_case(name, "togglemenu") {
        return CmdAction::TOGGLEMENU;
    }
    if ascii_eq_ignore_case(name, "clear") {
        return CmdAction::CLEAR;
    }
    if ascii_eq_ignore_case(name, "version") {
        return CmdAction::VERSION;
    }
    if ascii_eq_ignore_case(name, "bf") {
        return CmdAction::BF;
    }
    CmdAction::NONE
}
