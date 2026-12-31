// Top-level integrated Quake (1996, id Tech 2) engine orchestrator:
// PAK/WAD/BSP/MDL/SPR + QuakeC VM + Physics + Protocol v15 + Demo loop +
// Keyboard/Mouse/Gamepad + Menus + Scoped Saves + 48 kHz SIMD Audio + UDP QNet.

use crate::console::Console;
use crate::cvar::{classify_command, tokenize_line, CmdAction, CmdBuffer, CvarRegistry};
use crate::input::{
    hid_to_quake_key, name_to_quake_key, InputState, IN_EVT_FOCUS, IN_EVT_KEY_DOWN, IN_EVT_KEY_UP,
    IN_EVT_MOUSE_DOWN, IN_EVT_MOUSE_UP, IN_EVT_RELATIVE, IN_EVT_RESET, IN_EVT_TEXT, IN_EVT_WHEEL,
    K_BACKSPACE, K_DOWNARROW, K_ENTER, K_ESCAPE, K_LEFTARROW, K_MOUSE1, K_MOUSE2, K_MOUSE3,
    K_MWHEELDOWN, K_MWHEELUP, K_RIGHTARROW, K_UPARROW,
};
use crate::menu::{MenuAction, MenuState};
use crate::pak::PakFilesystem;
use crate::physics::{FL_NOTARGET, MOVETYPE_FLY, MOVETYPE_NOCLIP, MOVETYPE_WALK};
use crate::progs::{
    EV_AMMO_CELLS, EV_AMMO_NAILS, EV_AMMO_ROCKETS, EV_AMMO_SHELLS, EV_ARMORVALUE, EV_FLAGS,
    EV_HEALTH, EV_ITEMS, EV_MOVETYPE, GL_PARM1, GL_SELF, GL_SETCHANGEPARMS,
};
use crate::protocol::{
    IT_GRENADE_LAUNCHER, IT_LIGHTNING, IT_NAILGUN, IT_ROCKET_LAUNCHER, IT_SHOTGUN,
    IT_SUPER_NAILGUN, IT_SUPER_SHOTGUN,
};
use crate::qmath::{angle_vectors, ascii_eq_ignore_case, format_i32, parse_f32_simple};
use crate::qnet::QNetSession;
use crate::savegame::{load_from_slot, save_to_slot, scan_save_slots};
use crate::sound::SoundMixer;
use crate::video::Video;
use crate::wad::GfxCache;
use crate::world::QuakeWorld;

pub struct QuakeEngine {
    pub pak: PakFilesystem,
    pub gfx: GfxCache,
    pub cvars: CvarRegistry,
    pub cmds: CmdBuffer,
    pub console: Console,
    pub video: Video,
    pub world: QuakeWorld,
    pub input: InputState,
    pub menu: MenuState,
    pub sound: SoundMixer,
    pub qnet: QNetSession,
    pub demo_playlist: Vec<String>,
    pub demo_playlist_idx: usize,
    pub time: f32,
    pub window_focused: bool,
    pub quit_requested: bool,
}

impl QuakeEngine {
    pub fn init(mut raw_paks: Vec<Vec<u8>>, scale: usize) -> QuakeEngine {
        let mut pak = PakFilesystem::new();
        let mut console = Console::new();
        raw_paks.reverse();
        let mut idx: usize = 0;
        while let Some(data) = raw_paks.pop() {
            if let Ok(entries) = pak.mount_pak(data) {
                let mut msg = String::from("Mounted PAK");
                msg.push_str(&format_i32(idx as i32));
                msg.push_str(" (");
                msg.push_str(&format_i32(entries as i32));
                msg.push_str(" files)");
                console.println(&msg, 0.0);
            }
            idx = idx + 1;
        }

        let mut cvars = CvarRegistry::new();
        if pak.is_registered() {
            cvars.set("registered", "1");
            console.println("Playing registered version.", 0.0);
        } else {
            cvars.set("registered", "0");
            console.println("Playing shareware version.", 0.0);
        }

        let mut gfx = GfxCache::new();
        gfx.load_from_pak(&pak);

        let mut video = Video::new(scale);
        video.load_tables_from_pak(&pak);

        let mut cmds = CmdBuffer::new();
        if pak.has_file("quake.rc") {
            cmds.add_text(
                "exec quake.rc\nbind w +forward\nbind s +back\nbind a +moveleft\nbind d +moveright\nbind mwheelup \"impulse 10\"\nbind mwheeldown \"impulse 12\"\n",
            );
        } else if pak.has_file("demo1.dem") {
            cmds.add_text("playdemo demo1");
        }
        console.println("Quake 1.09 (GamePKG 100% pure Rust)", 0.0);

        let mut menu = MenuState::new();
        scan_save_slots(&mut menu);

        QuakeEngine {
            pak: pak,
            gfx: gfx,
            cvars: cvars,
            cmds: cmds,
            console: console,
            video: video,
            world: QuakeWorld::new(),
            input: InputState::new(),
            menu: menu,
            sound: SoundMixer::new(),
            qnet: QNetSession::new(),
            demo_playlist: Vec::new(),
            demo_playlist_idx: 0,
            time: 0.0,
            window_focused: true,
            quit_requested: false,
        }
    }

    // Active FPS gameplay wants mouse capture; menus, console, or unfocused window release cursor.
    pub fn wants_mouse_capture(&self) -> bool {
        self.window_focused
            && self.world.server_active
            && !self.menu.is_open()
            && !self.console.active
    }

    pub fn handle_input_event(&mut self, ev: crate::gamepkg::InputEvent) {
        if ev.kind == IN_EVT_RESET {
            self.input.clear_held_keys();
            return;
        }
        if ev.kind == IN_EVT_FOCUS {
            self.window_focused = ev.code != 0;
            if !self.window_focused {
                self.input.clear_held_keys();
            }
            return;
        }
        if ev.kind == IN_EVT_RELATIVE {
            if self.wants_mouse_capture() {
                self.input.add_mouse_delta(ev.x, ev.y);
            }
            return;
        }
        if ev.kind == IN_EVT_MOUSE_DOWN || ev.kind == IN_EVT_MOUSE_UP {
            let down = ev.kind == IN_EVT_MOUSE_DOWN;
            let qkey = match ev.code {
                1 => Some(K_MOUSE1),
                2 => Some(K_MOUSE2),
                3 => Some(K_MOUSE3),
                _ => None,
            };
            if let Some(k) = qkey {
                self.dispatch_quake_key(k, down);
            }
            return;
        }
        if ev.kind == IN_EVT_WHEEL {
            if ev.y > 0.0 {
                self.dispatch_quake_key(K_MWHEELUP, true);
                self.dispatch_quake_key(K_MWHEELUP, false);
            } else if ev.y < 0.0 {
                self.dispatch_quake_key(K_MWHEELDOWN, true);
                self.dispatch_quake_key(K_MWHEELDOWN, false);
            }
            return;
        }
        if ev.kind == IN_EVT_TEXT {
            if self.console.active && ev.code >= 32 && ev.code < 127 {
                let ch = ev.code as u8;
                if ch != b'`' && ch != b'~' {
                    self.console.key_char(ch);
                }
            }
            return;
        }
        if ev.kind == IN_EVT_KEY_DOWN || ev.kind == IN_EVT_KEY_UP {
            let down = ev.kind == IN_EVT_KEY_DOWN;
            if let Some(qkey) = hid_to_quake_key(ev.code) {
                self.dispatch_quake_key(qkey, down);
            }
        }
    }

    pub fn dispatch_quake_key(&mut self, key: u8, down: bool) {
        if self.console.active {
            if !down {
                return;
            }
            if key == K_ESCAPE {
                self.console.active = false;
                return;
            }
            if key == K_BACKSPACE {
                self.console.key_backspace();
                return;
            }
            if key == K_ENTER {
                if let Some(cmd) = self.console.key_enter(self.time) {
                    self.cmds.add_text(&cmd);
                }
                return;
            }
            if key == K_UPARROW {
                self.console.history_up();
                return;
            }
            if key == K_DOWNARROW {
                self.console.history_down();
                return;
            }
            if key >= 32 && key < 127 && key != b'`' && key != b'~' {
                self.console.key_char(key);
            }
            return;
        }

        if self.menu.is_open() {
            if !down {
                return;
            }
            let act = self
                .menu
                .handle_key(key, &mut self.input, &mut self.cvars, self.time);
            self.apply_menu_action(act);
            return;
        }

        if key == K_ESCAPE && down {
            scan_save_slots(&mut self.menu);
            self.menu.toggle();
            self.input.clear_held_keys();
            return;
        }

        self.input.key_event(key, down);
    }

    fn apply_menu_action(&mut self, act: MenuAction) {
        match act {
            MenuAction::NONE => {}
            MenuAction::NEW_GAME => {
                self.console.active = false;
                let start_map = if self.pak.has_file("maps/start.bsp") {
                    String::from("start")
                } else {
                    let maps = self.pak.list_with_prefix("maps/");
                    if !maps.is_empty() {
                        strip_map_name(&maps[0])
                    } else {
                        String::from("start")
                    }
                };
                let _ = self
                    .world
                    .spawn_server(&start_map, &self.pak, &self.cvars, &mut self.console);
            }
            MenuAction::LOAD_SLOT(slot) => {
                let _ = load_from_slot(
                    slot,
                    &mut self.world,
                    &self.pak,
                    &mut self.cvars,
                    &mut self.console,
                );
            }
            MenuAction::SAVE_SLOT(slot) => {
                let _ = save_to_slot(slot, &self.world, &self.cvars, &mut self.console);
                scan_save_slots(&mut self.menu);
            }
            MenuAction::OPEN_CONSOLE => {
                self.console.active = true;
            }
            MenuAction::QUIT_GAME => {
                self.quit_requested = true;
            }
        }
    }

    pub fn exec_pending_commands(&mut self) {
        // Pull commands queued by key bindings and QuakeC stuffcmd/localcmd.
        let mut i: usize = 0;
        while i < self.input.pending_commands.len() {
            self.cmds.add_text(&self.input.pending_commands[i]);
            i = i + 1;
        }
        self.input.pending_commands.clear();

        i = 0;
        while i < self.world.pending_stuffed_cmds.len() {
            self.cmds.add_text(&self.world.pending_stuffed_cmds[i]);
            i = i + 1;
        }
        self.world.pending_stuffed_cmds.clear();

        let mut steps: usize = 0;
        while steps < 64 {
            let line = match self.cmds.pop_line() {
                Some(l) => l,
                None => break,
            };
            steps = steps + 1;
            self.exec_line(&line);
            if self.cmds.wait_flag {
                break;
            }
        }
        self.cmds.wait_flag = false;
    }

    pub fn exec_line(&mut self, line: &str) {
        let toks = tokenize_line(line);
        if toks.is_empty() {
            return;
        }
        let name = toks[0].as_str();
        if let Some(alias_val) = self.cmds.find_alias(name) {
            self.cmds.insert_text(&alias_val);
            return;
        }
        if name.as_bytes()[0] == b'+' {
            self.input.apply_action_cmd(name, true);
            return;
        }
        if name.as_bytes()[0] == b'-' {
            let mut plus = String::from("+");
            let nb = name.as_bytes();
            let mut k: usize = 1;
            while k < nb.len() {
                plus.push(nb[k] as char);
                k = k + 1;
            }
            self.input.apply_action_cmd(&plus, false);
            return;
        }

        match classify_command(name) {
            CmdAction::ECHO => {
                let mut msg = String::new();
                let mut i: usize = 1;
                while i < toks.len() {
                    if i > 1 {
                        msg.push(' ');
                    }
                    msg.push_str(&toks[i]);
                    i = i + 1;
                }
                self.console.println(&msg, self.time);
            }
            CmdAction::EXEC => {
                if toks.len() >= 2 {
                    if let Some(bytes) = self.pak.find_file(&toks[1]) {
                        if let Ok(text) = std::str::from_utf8(bytes) {
                            self.cmds.insert_text(text);
                        }
                    }
                }
            }
            CmdAction::ALIAS => {
                if toks.len() >= 3 {
                    let mut val = String::new();
                    let mut i: usize = 2;
                    while i < toks.len() {
                        if i > 2 {
                            val.push(' ');
                        }
                        val.push_str(&toks[i]);
                        i = i + 1;
                    }
                    self.cmds.set_alias(&toks[1], &val);
                }
            }
            CmdAction::BIND => {
                if toks.len() >= 3 {
                    if let Some(k) = name_to_quake_key(&toks[1]) {
                        let mut val = String::new();
                        let mut i: usize = 2;
                        while i < toks.len() {
                            if i > 2 {
                                val.push(' ');
                            }
                            val.push_str(&toks[i]);
                            i = i + 1;
                        }
                        self.input.bind_key(k, &val);
                    }
                }
            }
            CmdAction::UNBIND => {
                if toks.len() >= 2 {
                    if let Some(k) = name_to_quake_key(&toks[1]) {
                        self.input.unbind_key(k);
                    }
                }
            }
            CmdAction::UNBINDALL => {
                self.input.unbind_all();
            }
            CmdAction::WAIT => {
                self.cmds.wait_flag = true;
            }
            CmdAction::CLEAR => {
                self.console.clear();
            }
            CmdAction::TOGGLECONSOLE => {
                self.console.toggle();
            }
            CmdAction::TOGGLEMENU => {
                scan_save_slots(&mut self.menu);
                self.menu.toggle();
            }
            CmdAction::MAP => {
                if toks.len() >= 2 {
                    self.console.active = false;
                    self.menu.page = crate::menu::MenuPage::NONE;
                    self.world.has_saved_parms = false;
                    let _ = self
                        .world
                        .spawn_server(&toks[1], &self.pak, &self.cvars, &mut self.console);
                }
            }
            CmdAction::CHANGELEVEL => {
                if toks.len() >= 2 {
                    self.console.active = false;
                    self.menu.page = crate::menu::MenuPage::NONE;
                    if self.world.server_active {
                        let chg_fn = self.world.vm.get_global_i32(GL_SETCHANGEPARMS) as usize;
                        if chg_fn > 0 {
                            self.world.vm.set_global_i32(GL_SELF, 1);
                            let _ = self.world.vm.execute_program_with_bsp(
                                chg_fn,
                                &mut self.world.fx,
                                self.world.world_bsp.as_ref(),
                            );
                        }
                        let mut pi: usize = 0;
                        while pi < 16 {
                            self.world.saved_parms[pi] = self.world.vm.get_global_f32(GL_PARM1 + pi);
                            pi = pi + 1;
                        }
                        self.world.has_saved_parms = true;
                    }
                    let _ = self
                        .world
                        .spawn_server(&toks[1], &self.pak, &self.cvars, &mut self.console);
                }
            }
            CmdAction::PLAYDEMO => {
                if toks.len() >= 2 {
                    self.console.active = false;
                    let _ = self.world.start_demo(&toks[1], &self.pak, &mut self.console);
                }
            }
            CmdAction::STARTDEMOS => {
                self.demo_playlist.clear();
                let mut i: usize = 1;
                while i < toks.len() {
                    self.demo_playlist.push(toks[i].clone());
                    i = i + 1;
                }
                self.demo_playlist_idx = 0;
                if !self.demo_playlist.is_empty() {
                    let first = self.demo_playlist[0].clone();
                    self.console.active = false;
                    let _ = self.world.start_demo(&first, &self.pak, &mut self.console);
                }
            }
            CmdAction::STOPDEMO | CmdAction::DISCONNECT => {
                self.world.disconnect();
                self.qnet.disconnect();
                self.sound.stop_all();
            }
            CmdAction::SAVE => {
                let slot = if toks.len() >= 2 {
                    parse_save_slot_arg(&toks[1])
                } else {
                    0
                };
                let _ = save_to_slot(slot, &self.world, &self.cvars, &mut self.console);
                scan_save_slots(&mut self.menu);
            }
            CmdAction::LOAD => {
                let slot = if toks.len() >= 2 {
                    parse_save_slot_arg(&toks[1])
                } else {
                    0
                };
                let _ = load_from_slot(
                    slot,
                    &mut self.world,
                    &self.pak,
                    &mut self.cvars,
                    &mut self.console,
                );
            }
            CmdAction::CONNECT => {
                if toks.len() >= 2 {
                    let _ = self.qnet.connect(&toks[1]);
                    self.console.println(&self.qnet.last_status, self.time);
                }
            }
            CmdAction::LISTEN => {
                let bind_addr = if toks.len() >= 2 {
                    toks[1].as_str()
                } else {
                    "0.0.0.0:26000"
                };
                let _ = self.qnet.start_listen(bind_addr);
                self.console.println(&self.qnet.last_status, self.time);
            }
            CmdAction::GOD => {
                if self.world.server_active {
                    let fl = (self.world.vm.edicts[1].get_f32(EV_FLAGS) as i32) ^ 64;
                    self.world.vm.edicts[1].set_f32(EV_FLAGS, fl as f32);
                    self.console.println(
                        if (fl & 64) != 0 { "godmode ON" } else { "godmode OFF" },
                        self.time,
                    );
                }
            }
            CmdAction::NOCLIP => {
                if self.world.server_active {
                    let mt = self.world.vm.edicts[1].get_f32(EV_MOVETYPE) as i32;
                    let next = if mt == MOVETYPE_NOCLIP {
                        MOVETYPE_WALK
                    } else {
                        MOVETYPE_NOCLIP
                    };
                    self.world.vm.edicts[1].set_f32(EV_MOVETYPE, next as f32);
                    self.console.println(
                        if next == MOVETYPE_NOCLIP { "noclip ON" } else { "noclip OFF" },
                        self.time,
                    );
                }
            }
            CmdAction::IMPULSE => {
                if toks.len() >= 2 {
                    self.input.pending_impulse = (parse_f32_simple(&toks[1]) as i32 & 255) as u8;
                }
            }
            CmdAction::BF => {
                self.world.bonus_flash = 0.25;
            }
            CmdAction::QUIT => {
                self.quit_requested = true;
            }
            CmdAction::VERSION => {
                self.console.println("Version 1.09 (GamePKG Rust)", self.time);
            }
            CmdAction::STATUS => {
                let mut msg = String::from("map: ");
                msg.push_str(&self.world.map_name);
                msg.push_str("  net: ");
                msg.push_str(&self.qnet.last_status);
                self.console.println(&msg, self.time);
            }
            CmdAction::CVARLIST => {
                let mut i: usize = 0;
                while i < self.cvars.vars.len() {
                    let mut row = String::new();
                    row.push_str(&self.cvars.vars[i].name);
                    row.push_str(" = ");
                    row.push_str(&self.cvars.vars[i].string);
                    self.console.println(&row, self.time);
                    i = i + 1;
                }
            }
            _ => {
                if ascii_eq_ignore_case(name, "notarget") && self.world.server_active {
                    let fl = (self.world.vm.edicts[1].get_f32(EV_FLAGS) as i32) ^ FL_NOTARGET;
                    self.world.vm.edicts[1].set_f32(EV_FLAGS, fl as f32);
                    self.console.println(
                        if (fl & FL_NOTARGET) != 0 { "notarget ON" } else { "notarget OFF" },
                        self.time,
                    );
                    return;
                }
                if ascii_eq_ignore_case(name, "fly") && self.world.server_active {
                    let mt = self.world.vm.edicts[1].get_f32(EV_MOVETYPE) as i32;
                    let next = if mt == MOVETYPE_FLY {
                        MOVETYPE_WALK
                    } else {
                        MOVETYPE_FLY
                    };
                    self.world.vm.edicts[1].set_f32(EV_MOVETYPE, next as f32);
                    self.console.println(
                        if next == MOVETYPE_FLY { "flymode ON" } else { "flymode OFF" },
                        self.time,
                    );
                    return;
                }
                if ascii_eq_ignore_case(name, "give") && toks.len() >= 2 && self.world.server_active {
                    let val = if toks.len() >= 3 {
                        parse_f32_simple(&toks[2])
                    } else {
                        100.0
                    };
                    let item = toks[1].as_str();
                    let mut items = self.world.vm.edicts[1].get_f32(EV_ITEMS) as u32;
                    if ascii_eq_ignore_case(item, "h") {
                        self.world.vm.edicts[1].set_f32(EV_HEALTH, val);
                    } else if ascii_eq_ignore_case(item, "a") {
                        self.world.vm.edicts[1].set_f32(EV_ARMORVALUE, val);
                    } else if ascii_eq_ignore_case(item, "s") {
                        self.world.vm.edicts[1].set_f32(EV_AMMO_SHELLS, val);
                    } else if ascii_eq_ignore_case(item, "n") {
                        self.world.vm.edicts[1].set_f32(EV_AMMO_NAILS, val);
                    } else if ascii_eq_ignore_case(item, "r") {
                        self.world.vm.edicts[1].set_f32(EV_AMMO_ROCKETS, val);
                    } else if ascii_eq_ignore_case(item, "c") {
                        self.world.vm.edicts[1].set_f32(EV_AMMO_CELLS, val);
                    } else if item == "2" {
                        items = items | IT_SHOTGUN;
                    } else if item == "3" {
                        items = items | IT_SUPER_SHOTGUN;
                    } else if item == "4" {
                        items = items | IT_NAILGUN;
                    } else if item == "5" {
                        items = items | IT_SUPER_NAILGUN;
                    } else if item == "6" {
                        items = items | IT_GRENADE_LAUNCHER;
                    } else if item == "7" {
                        items = items | IT_ROCKET_LAUNCHER;
                    } else if item == "8" {
                        items = items | IT_LIGHTNING;
                    }
                    self.world.vm.edicts[1].set_f32(EV_ITEMS, items as f32);
                    return;
                }
                if self.cvars.find_index(name).is_some() {
                    if toks.len() >= 2 {
                        self.cvars.set(name, &toks[1]);
                    } else {
                        let mut msg = String::from("\"");
                        msg.push_str(name);
                        msg.push_str("\" is \"");
                        msg.push_str(self.cvars.get_string(name));
                        msg.push_str("\"");
                        self.console.println(&msg, self.time);
                    }
                }
            }
        }
    }

    pub fn step_engine_frame(&mut self, dt: f32) {
        self.time = self.time + dt;
        self.exec_pending_commands();

        // Poll gamepad player 0 and route menu edges when menu is open.
        if let Ok(pad) = crate::gamepkg::gamepad(0) {
            self.input.apply_gamepad_snapshot(&pad);
            if self.input.pad_menu_toggle {
                scan_save_slots(&mut self.menu);
                self.menu.toggle();
            } else if self.menu.is_open() {
                if self.input.pad_up_edge {
                    let a = self.menu.handle_key(K_UPARROW, &mut self.input, &mut self.cvars, self.time);
                    self.apply_menu_action(a);
                }
                if self.input.pad_down_edge {
                    let a = self.menu.handle_key(K_DOWNARROW, &mut self.input, &mut self.cvars, self.time);
                    self.apply_menu_action(a);
                }
                if self.input.pad_left_edge {
                    let a = self.menu.handle_key(K_LEFTARROW, &mut self.input, &mut self.cvars, self.time);
                    self.apply_menu_action(a);
                }
                if self.input.pad_right_edge {
                    let a = self.menu.handle_key(K_RIGHTARROW, &mut self.input, &mut self.cvars, self.time);
                    self.apply_menu_action(a);
                }
                if self.input.pad_confirm {
                    let a = self.menu.handle_key(K_ENTER, &mut self.input, &mut self.cvars, self.time);
                    self.apply_menu_action(a);
                }
            }
        }

        // Poll UDP networking and feed any received protocol v15 messages into client.
        if self.qnet.socket.is_some() {
            let host = String::from(self.cvars.get_string("hostname"));
            let cur_map = self.world.map_name.clone();
            self.qnet.poll(&host, &cur_map);
            let mut mi: usize = 0;
            while mi < self.qnet.incoming_messages.len() {
                let msg = self.qnet.incoming_messages[mi].clone();
                self.world.parse_server_message(&msg, &self.pak, &mut self.console);
                mi = mi + 1;
            }
            self.qnet.incoming_messages.clear();
        }

        // Advance simulation: demo playback OR local single-player server.
        if self.world.demo.active {
            let still_playing = self.world.step_demo_frame(dt, &self.pak, &mut self.console);
            if !still_playing && !self.demo_playlist.is_empty() {
                self.demo_playlist_idx = (self.demo_playlist_idx + 1) % self.demo_playlist.len();
                let next_demo = self.demo_playlist[self.demo_playlist_idx].clone();
                let _ = self.world.start_demo(&next_demo, &self.pak, &mut self.console);
            }
        } else if self.world.server_active {
            let ui_open = self.menu.is_open() || self.console.active;
            if !ui_open {
                let mut ang = self.world.viewangles;
                let cmd = self.input.build_usercmd(dt, &mut ang, &self.cvars);
                self.world
                    .step_server_frame(dt, &cmd, &self.pak, &self.cvars, &mut self.console);
            } else if self.qnet.socket.is_some() {
                // Keep multiplayer listen server ticking while preserving current viewangles.
                let mut cmd = crate::physics::UserCmd::zero();
                cmd.viewangles = self.world.viewangles;
                self.world
                    .step_server_frame(dt, &cmd, &self.pak, &self.cvars, &mut self.console);
            }
        }

        // Drain triggered sounds into the 48 kHz SIMD audio mixer.
        let cam_org = self.world.camera_origin();
        let (_fwd, right, _up) = angle_vectors(self.world.viewangles);
        self.sound.update_listener(cam_org, right, self.world.viewentity);

        let mut si: usize = 0;
        while si < self.world.pending_sounds.len() {
            let trig = &self.world.pending_sounds[si];
            if let Some(sfx_idx) = self.sound.load_or_find_from_pak(&trig.sample, &self.pak) {
                self.sound.start_sound(
                    sfx_idx,
                    trig.ent_idx,
                    trig.channel,
                    trig.origin,
                    trig.volume,
                    trig.attenuation,
                    trig.is_ambient,
                );
            }
            si = si + 1;
        }
        self.world.pending_sounds.clear();

        let vol = if self.cvars.get_value("nosound") != 0.0 {
            0.0
        } else {
            self.cvars.get_value("volume")
        };
        let _ = self.sound.submit_for_dt(dt, vol);

        // Render active scene + HUD + menu + console.
        self.video.gamma = self.cvars.get_value("gamma");
        let conspeed = self.cvars.get_value("scr_conspeed");
        self.console.forcedup = !self.world.client_active;
        self.console.update(dt, conspeed);

        self.video.clear(0);
        if self.world.client_active && self.world.world_bsp.is_some() {
            let fov = self.cvars.get_value("fov");
            let fullbright = self.cvars.get_value("r_fullbright") != 0.0;
            self.world.draw_viewmodel = self.cvars.get_value("r_drawviewmodel") != 0.0;
            self.world.render_scene(
                &mut self.video,
                &mut self.gfx,
                if fov > 10.0 { fov } else { 90.0 },
                fullbright,
            );
        } else if let Some(cb) = &self.gfx.conback {
            self.video.draw_pic_scaled_fullscreen(cb, 200);
        }

        self.menu.draw(
            &mut self.video,
            &mut self.gfx,
            &self.pak,
            &self.input,
            &self.cvars,
            self.time,
        );
        self.video.draw_console(&self.console, &self.gfx, self.time);
    }
}

fn parse_save_slot_arg(arg: &str) -> usize {
    if ascii_eq_ignore_case(arg, "quick") {
        return 0;
    }
    let b = arg.as_bytes();
    let start = if !b.is_empty() && (b[0] == b's' || b[0] == b'S') {
        1
    } else {
        0
    };
    let mut v: usize = 0;
    let mut i = start;
    while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
        v = v * 10 + ((b[i] - b'0') as usize);
        i = i + 1;
    }
    if v >= crate::menu::MAX_SAVEGAMES {
        0
    } else {
        v
    }
}

fn strip_map_name(path: &str) -> String {
    let b = path.as_bytes();
    let mut start: usize = 0;
    let mut i: usize = 0;
    while i < b.len() {
        if b[i] == b'/' {
            start = i + 1;
        }
        i = i + 1;
    }
    let mut end = b.len();
    if end >= 4
        && b[end - 4] == b'.'
        && (b[end - 3] == b'b' || b[end - 3] == b'B')
        && (b[end - 2] == b's' || b[end - 2] == b'S')
        && (b[end - 1] == b'p' || b[end - 1] == b'P')
    {
        end = end - 4;
    }
    let mut out = String::new();
    let mut k = start;
    while k < end {
        out.push(b[k] as char);
        k = k + 1;
    }
    out
}
