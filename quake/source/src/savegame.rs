// Quake scoped save/load slots (`s0.sav`..`s11.sav`) using authentic
// SAVEGAME_VERSION = 5 text format persisted atomically via GamePKG's
// private save grant (`file_open` -> `file_write` -> `file_sync` ->
// `file_close` -> `file_replace`).

use crate::console::Console;
use crate::cvar::CvarRegistry;
use crate::menu::{MenuState, MAX_SAVEGAMES};
use crate::pak::PakFilesystem;
use crate::progs::{
    DEF_SAVEGLOBAL, EV_ENTITY, EV_FIELD, EV_FLOAT, EV_FUNCTION, EV_STRING, EV_VECTOR, GL_PARM1,
    GL_TIME,
};
use crate::qmath::{format_f32_compact, format_i32, parse_f32_simple};
use crate::render::MAX_LIGHTSTYLES;
use crate::runtime::GRANT_KIND_SAVE;
use crate::world::QuakeWorld;

pub const SAVEGAME_VERSION: i32 = 5;
const SAVE_MAX_BYTES: u64 = 4 * 1024 * 1024;

pub fn find_save_grant() -> Option<u64> {
    let grants = match crate::gamepkg::grants() {
        Ok(g) => g,
        Err(_) => return None,
    };
    let mut i: usize = 0;
    while i < grants.len() {
        if grants[i].kind == GRANT_KIND_SAVE {
            return Some(grants[i].id);
        }
        i = i + 1;
    }
    None
}

pub fn slot_filename(slot: usize) -> String {
    let mut name = String::from("s");
    name.push_str(&format_i32(slot as i32));
    name.push_str(".sav");
    name
}

pub fn atomic_write_save_file(grant: u64, name: &str, bytes: &[u8]) -> bool {
    let mut tmp = String::from(name);
    tmp.push_str(".tmp");
    let handle = match crate::gamepkg::file_open(grant, true, &tmp) {
        Ok(h) => h,
        Err(_) => return false,
    };
    let _ = crate::gamepkg::file_resize(handle, 0);
    let mut ofs: usize = 0;
    while ofs < bytes.len() {
        let mut end = ofs + 65536;
        if end > bytes.len() {
            end = bytes.len();
        }
        if crate::gamepkg::file_write(handle, ofs as u64, &bytes[ofs..end]).is_err() {
            let _ = crate::gamepkg::file_close(handle);
            return false;
        }
        ofs = end;
    }
    let _ = crate::gamepkg::file_sync(handle);
    let _ = crate::gamepkg::file_close(handle);
    crate::gamepkg::file_replace(grant, &tmp, name, true).is_ok()
}

pub fn read_save_file(grant: u64, name: &str) -> Option<Vec<u8>> {
    let handle = match crate::gamepkg::file_open(grant, false, name) {
        Ok(h) => h,
        Err(_) => return None,
    };
    let len = match crate::gamepkg::file_size(handle) {
        Ok(n) => n,
        Err(_) => {
            let _ = crate::gamepkg::file_close(handle);
            return None;
        }
    };
    if len == 0 || len > SAVE_MAX_BYTES {
        let _ = crate::gamepkg::file_close(handle);
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    out.resize(len as usize, 0u8);
    let mut ofs: u64 = 0;
    while ofs < len {
        let mut end = ofs + 65536;
        if end > len {
            end = len;
        }
        let n = match crate::gamepkg::file_read(handle, ofs, &mut out[ofs as usize..end as usize]) {
            Ok(r) => r,
            Err(_) => {
                let _ = crate::gamepkg::file_close(handle);
                return None;
            }
        };
        if n == 0 {
            break;
        }
        ofs = ofs + (n as u64);
    }
    let _ = crate::gamepkg::file_close(handle);
    Some(out)
}

pub fn serialize_savegame(world: &QuakeWorld, cvars: &CvarRegistry, comment: &str) -> String {
    let mut out = String::new();
    out.push_str(&format_i32(SAVEGAME_VERSION));
    out.push('\n');

    // Sanitize comment (replace spaces with underscores as in Quake host_cmd.c).
    let cb = comment.as_bytes();
    let mut ci: usize = 0;
    while ci < cb.len() && ci < 39 {
        let ch = if cb[ci] <= b' ' { b'_' } else { cb[ci] };
        out.push(ch as char);
        ci = ci + 1;
    }
    if ci == 0 {
        out.push_str("Quake_Save");
    }
    out.push('\n');

    // 16 spawn parms.
    let mut pi: usize = 0;
    while pi < 16 {
        let pv = world.vm.get_global_f32(GL_PARM1 + pi);
        out.push_str(&format_f32_compact(pv));
        out.push('\n');
        pi = pi + 1;
    }

    // Skill, mapname, time.
    let skill = cvars.get_value("skill") as i32;
    out.push_str(&format_i32(skill));
    out.push('\n');
    out.push_str(&world.map_name);
    out.push('\n');
    out.push_str(&format_f32_compact(world.sv_time));
    out.push('\n');

    // 64 lightstyles.
    let mut li: usize = 0;
    while li < MAX_LIGHTSTYLES {
        if li < world.lightstyles.patterns.len() && !world.lightstyles.patterns[li].is_empty() {
            out.push_str(&world.lightstyles.patterns[li]);
        } else {
            out.push('m');
        }
        out.push('\n');
        li = li + 1;
    }

    // Globals block.
    out.push_str("{\n");
    let mut gi: usize = 0;
    while gi < world.vm.globaldefs.len() {
        let d = &world.vm.globaldefs[gi];
        if (d.def_type & DEF_SAVEGLOBAL) != 0 {
            let dtype = d.def_type & !DEF_SAVEGLOBAL;
            let gname = world.vm.string_at(d.s_name);
            let ofs = d.ofs as usize;
            if !gname.is_empty() && dtype != 0 {
                write_save_kv(&mut out, &gname, dtype, &world.vm.globals, ofs, &world.vm);
            }
        }
        gi = gi + 1;
    }
    out.push_str("}\n");

    // Active edicts.
    let mut ei: usize = 0;
    while ei < world.vm.num_edicts {
        out.push_str("{\n");
        if !world.vm.edicts[ei].free {
            let mut fi: usize = 0;
            while fi < world.vm.fielddefs.len() {
                let d = &world.vm.fielddefs[fi];
                let dtype = d.def_type & !DEF_SAVEGLOBAL;
                let fname = world.vm.string_at(d.s_name);
                let ofs = d.ofs as usize;
                if !fname.is_empty() && is_field_nonzero(dtype, &world.vm.edicts[ei].fields, ofs) {
                    write_save_kv(&mut out, &fname, dtype, &world.vm.edicts[ei].fields, ofs, &world.vm);
                }
                fi = fi + 1;
            }
            // Also persist core player/entity state if fielddefs were minimal (synthetic progs).
            write_core_edict_fallback(&mut out, &world.vm, ei);
        }
        out.push_str("}\n");
        ei = ei + 1;
    }

    out
}

fn is_field_nonzero(dtype: u16, words: &[u32], ofs: usize) -> bool {
    if ofs >= words.len() {
        return false;
    }
    if dtype == EV_VECTOR {
        if ofs + 2 >= words.len() {
            return false;
        }
        return words[ofs] != 0 || words[ofs + 1] != 0 || words[ofs + 2] != 0;
    }
    words[ofs] != 0
}

fn write_save_kv(
    out: &mut String,
    name: &str,
    dtype: u16,
    words: &[u32],
    ofs: usize,
    vm: &crate::progs::ProgsVm,
) {
    if ofs >= words.len() {
        return;
    }
    out.push('"');
    out.push_str(name);
    out.push_str("\" \"");
    if dtype == EV_STRING {
        let s = vm.string_at(words[ofs] as i32);
        out.push_str(&s);
    } else if dtype == EV_FLOAT {
        out.push_str(&format_f32_compact(f32::from_bits(words[ofs])));
    } else if dtype == EV_VECTOR {
        if ofs + 2 < words.len() {
            out.push_str(&format_f32_compact(f32::from_bits(words[ofs])));
            out.push(' ');
            out.push_str(&format_f32_compact(f32::from_bits(words[ofs + 1])));
            out.push(' ');
            out.push_str(&format_f32_compact(f32::from_bits(words[ofs + 2])));
        }
    } else if dtype == EV_ENTITY || dtype == EV_FIELD {
        out.push_str(&format_i32(words[ofs] as i32));
    } else if dtype == EV_FUNCTION {
        let fidx = words[ofs] as usize;
        if fidx < vm.functions.len() {
            let fn_name = vm.string_at(vm.functions[fidx].s_name);
            out.push_str(&fn_name);
        }
    }
    out.push_str("\"\n");
}

fn write_core_edict_fallback(out: &mut String, vm: &crate::progs::ProgsVm, ei: usize) {
    if ei != 1 {
        return;
    }
    let org = vm.edicts[1].get_vec3(crate::progs::EV_ORIGIN);
    let hp = vm.edicts[1].get_f32(crate::progs::EV_HEALTH);
    let armor = vm.edicts[1].get_f32(crate::progs::EV_ARMORVALUE);
    let shells = vm.edicts[1].get_f32(crate::progs::EV_AMMO_SHELLS);
    out.push_str("\"_player_origin\" \"");
    out.push_str(&format_f32_compact(org[0]));
    out.push(' ');
    out.push_str(&format_f32_compact(org[1]));
    out.push(' ');
    out.push_str(&format_f32_compact(org[2]));
    out.push_str("\"\n");
    out.push_str("\"_player_health\" \"");
    out.push_str(&format_f32_compact(hp));
    out.push_str("\"\n");
    out.push_str("\"_player_armor\" \"");
    out.push_str(&format_f32_compact(armor));
    out.push_str("\"\n");
    out.push_str("\"_player_shells\" \"");
    out.push_str(&format_f32_compact(shells));
    out.push_str("\"\n");
}

pub fn deserialize_savegame(
    text: &str,
    world: &mut QuakeWorld,
    pak: &PakFilesystem,
    cvars: &mut CvarRegistry,
    con: &mut Console,
) -> bool {
    let bytes = text.as_bytes();
    let mut pos: usize = 0;

    let ver_line = read_line(bytes, &mut pos);
    let ver = parse_f32_simple(&ver_line) as i32;
    if ver != SAVEGAME_VERSION {
        con.println("Savegame version mismatch", world.cl_time);
        return false;
    }
    let _comment = read_line(bytes, &mut pos);

    let mut parms = [0.0f32; 16];
    let mut pi: usize = 0;
    while pi < 16 {
        parms[pi] = parse_f32_simple(&read_line(bytes, &mut pos));
        pi = pi + 1;
    }

    let skill_val = parse_f32_simple(&read_line(bytes, &mut pos));
    let map_name = read_line(bytes, &mut pos);
    let saved_time = parse_f32_simple(&read_line(bytes, &mut pos));

    let mut styles: Vec<String> = Vec::with_capacity(MAX_LIGHTSTYLES);
    let mut li: usize = 0;
    while li < MAX_LIGHTSTYLES {
        styles.push(read_line(bytes, &mut pos));
        li = li + 1;
    }

    cvars.set_value("skill", skill_val);
    if !world.spawn_server(&map_name, pak, cvars, con) {
        return false;
    }
    world.sv_time = saved_time;
    world.cl_time = saved_time;
    world.vm.set_global_f32(GL_TIME, saved_time);

    pi = 0;
    while pi < 16 {
        world.vm.set_global_f32(GL_PARM1 + pi, parms[pi]);
        pi = pi + 1;
    }
    li = 0;
    while li < styles.len() {
        world.lightstyles.set_style(li, &styles[li]);
        li = li + 1;
    }

    // Parse globals block `{ ... }`.
    let tok = next_save_tok(bytes, &mut pos);
    if tok == "{" {
        loop {
            let k = next_save_tok(bytes, &mut pos);
            if k.is_empty() || k == "}" {
                break;
            }
            let v = next_save_tok(bytes, &mut pos);
            if let Some((gtype, gofs)) = world.vm.find_global(&k) {
                if gtype == EV_FLOAT {
                    world.vm.set_global_f32(gofs, parse_f32_simple(&v));
                } else if gtype == EV_STRING {
                    let sofs = world.vm.alloc_string(&v);
                    world.vm.set_global_i32(gofs, sofs);
                } else if gtype == EV_ENTITY || gtype == EV_FIELD {
                    world.vm.set_global_i32(gofs, parse_f32_simple(&v) as i32);
                }
            }
        }
    }

    // Parse edict blocks.
    let mut ent_idx: usize = 0;
    while pos < bytes.len() && ent_idx < world.vm.edicts.len() {
        let brace = next_save_tok(bytes, &mut pos);
        if brace.is_empty() {
            break;
        }
        if brace != "{" {
            continue;
        }
        let mut had_field = false;
        loop {
            let k = next_save_tok(bytes, &mut pos);
            if k.is_empty() || k == "}" {
                break;
            }
            let v = next_save_tok(bytes, &mut pos);
            had_field = true;
            if ent_idx == 1 && k == "_player_origin" {
                let pv = parse_vec3_simple(&v);
                world.vm.edicts[1].set_vec3(crate::progs::EV_ORIGIN, pv);
            } else if ent_idx == 1 && k == "_player_health" {
                world.vm.edicts[1].set_f32(crate::progs::EV_HEALTH, parse_f32_simple(&v));
            } else if ent_idx == 1 && k == "_player_armor" {
                world.vm.edicts[1].set_f32(crate::progs::EV_ARMORVALUE, parse_f32_simple(&v));
            } else if ent_idx == 1 && k == "_player_shells" {
                let sh = parse_f32_simple(&v);
                world.vm.edicts[1].set_f32(crate::progs::EV_AMMO_SHELLS, sh);
                world.vm.edicts[1].set_f32(crate::progs::EV_CURRENTAMMO, sh);
            } else {
                let _ = world.vm.set_edict_field_from_text(ent_idx, &k, &v);
            }
        }
        if had_field {
            world.vm.edicts[ent_idx].free = false;
            if ent_idx + 1 > world.vm.num_edicts {
                world.vm.num_edicts = ent_idx + 1;
            }
        }
        ent_idx = ent_idx + 1;
    }

    // Refresh client entity/stat mirrors from restored player edict.
    world.entities[1].origin = world.vm.edicts[1].get_vec3(crate::progs::EV_ORIGIN);
    world.stats[crate::protocol::STAT_HEALTH] =
        world.vm.edicts[1].get_f32(crate::progs::EV_HEALTH) as i32;
    world.stats[crate::protocol::STAT_ARMOR] =
        world.vm.edicts[1].get_f32(crate::progs::EV_ARMORVALUE) as i32;
    world.stats[crate::protocol::STAT_AMMO] =
        world.vm.edicts[1].get_f32(crate::progs::EV_CURRENTAMMO) as i32;
    world.stats[crate::protocol::STAT_SHELLS] =
        world.vm.edicts[1].get_f32(crate::progs::EV_AMMO_SHELLS) as i32;
    con.println("Game loaded", world.cl_time);
    true
}

pub fn save_to_slot(
    slot: usize,
    world: &QuakeWorld,
    cvars: &CvarRegistry,
    con: &mut Console,
) -> bool {
    let grant = match find_save_grant() {
        Some(g) => g,
        None => {
            con.println("Save failed: no GamePKG save grant", world.cl_time);
            return false;
        }
    };
    let mut comment = String::from(&world.map_name);
    comment.push_str("_hp");
    comment.push_str(&format_i32(world.stats[crate::protocol::STAT_HEALTH]));
    let payload = serialize_savegame(world, cvars, &comment);
    let fname = slot_filename(slot);
    if atomic_write_save_file(grant, &fname, payload.as_bytes()) {
        con.println("Game saved", world.cl_time);
        true
    } else {
        con.println("Save failed: write error", world.cl_time);
        false
    }
}

pub fn load_from_slot(
    slot: usize,
    world: &mut QuakeWorld,
    pak: &PakFilesystem,
    cvars: &mut CvarRegistry,
    con: &mut Console,
) -> bool {
    let grant = match find_save_grant() {
        Some(g) => g,
        None => {
            con.println("Load failed: no GamePKG save grant", world.cl_time);
            return false;
        }
    };
    let fname = slot_filename(slot);
    let bytes = match read_save_file(grant, &fname) {
        Some(b) => b,
        None => {
            con.println("Load failed: slot empty", world.cl_time);
            return false;
        }
    };
    let mut text = String::new();
    let mut i: usize = 0;
    while i < bytes.len() {
        if bytes[i] != 0 {
            text.push(bytes[i] as char);
        }
        i = i + 1;
    }
    deserialize_savegame(&text, world, pak, cvars, con)
}

pub fn scan_save_slots(menu: &mut MenuState) {
    let grant = match find_save_grant() {
        Some(g) => g,
        None => return,
    };
    let mut slot: usize = 0;
    while slot < MAX_SAVEGAMES {
        let fname = slot_filename(slot);
        let exists = crate::gamepkg::file_exists(grant, &fname).unwrap_or(false);
        if exists {
            if let Some(bytes) = read_save_file(grant, &fname) {
                let mut pos: usize = 0;
                let _ver = read_line(&bytes, &mut pos);
                let desc = read_line(&bytes, &mut pos);
                menu.set_slot_info(slot, &desc, true);
            } else {
                menu.set_slot_info(slot, "--- UNUSED SLOT ---", false);
            }
        } else {
            menu.set_slot_info(slot, "--- UNUSED SLOT ---", false);
        }
        slot = slot + 1;
    }
}

fn read_line(bytes: &[u8], pos: &mut usize) -> String {
    let mut out = String::new();
    while *pos < bytes.len() {
        let b = bytes[*pos];
        *pos = *pos + 1;
        if b == b'\n' {
            break;
        }
        if b != b'\r' {
            out.push(b as char);
        }
    }
    out
}

fn next_save_tok(bytes: &[u8], pos: &mut usize) -> String {
    while *pos < bytes.len() && bytes[*pos] <= b' ' {
        *pos = *pos + 1;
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
    while *pos < bytes.len() && bytes[*pos] > b' ' {
        out.push(bytes[*pos] as char);
        *pos = *pos + 1;
    }
    out
}

fn parse_vec3_simple(s: &str) -> [f32; 3] {
    let b = s.as_bytes();
    let mut out = [0.0f32; 3];
    let mut pos: usize = 0;
    let mut c: usize = 0;
    while c < 3 {
        while pos < b.len() && b[pos] == b' ' {
            pos = pos + 1;
        }
        let mut tok = String::new();
        while pos < b.len() && b[pos] != b' ' {
            tok.push(b[pos] as char);
            pos = pos + 1;
        }
        if !tok.is_empty() {
            out[c] = parse_f32_simple(&tok);
        }
        c = c + 1;
    }
    out
}
