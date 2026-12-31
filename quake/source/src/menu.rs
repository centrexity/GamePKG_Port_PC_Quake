// Quake menu system: Main, Single Player, Load, Save, Multiplayer, Options,
// Customize Controls (live key rebinding), and Quit confirmation (menu.c).

use crate::cvar::CvarRegistry;
use crate::input::{
    quake_key_to_name, InputState, K_BACKSPACE, K_DOWNARROW, K_ENTER, K_ESCAPE, K_LEFTARROW,
    K_RIGHTARROW, K_UPARROW,
};
use crate::qmath::{clamp_f32, format_i32};
use crate::video::{Video, BASE_H, BASE_W};
use crate::wad::GfxCache;

pub const MAX_SAVEGAMES: usize = 12;

pub enum MenuPage {
    NONE,
    MAIN,
    SINGLE_PLAYER,
    LOAD,
    SAVE,
    MULTIPLAYER,
    OPTIONS,
    KEYS,
    QUIT,
}

pub enum MenuAction {
    NONE,
    NEW_GAME,
    LOAD_SLOT(usize),
    SAVE_SLOT(usize),
    OPEN_CONSOLE,
    QUIT_GAME,
}

pub struct MenuState {
    pub page: MenuPage,
    pub cursor: usize,
    pub bind_grab: bool,
    pub save_descriptions: Vec<String>,
    pub save_loadable: [bool; MAX_SAVEGAMES],
    pub status_msg: String,
    pub status_until: f32,
}

const KEY_BIND_COUNT: usize = 10;

fn key_bind_label(idx: usize) -> &'static str {
    match idx {
        0 => "Attack",
        1 => "Change Weapon",
        2 => "Jump / Swim Up",
        3 => "Walk Forward",
        4 => "Backpedal",
        5 => "Turn Left",
        6 => "Turn Right",
        7 => "Step Left",
        8 => "Step Right",
        _ => "Run",
    }
}

fn key_bind_cmd(idx: usize) -> &'static str {
    match idx {
        0 => "+attack",
        1 => "impulse 10",
        2 => "+jump",
        3 => "+forward",
        4 => "+back",
        5 => "+left",
        6 => "+right",
        7 => "+moveleft",
        8 => "+moveright",
        _ => "+speed",
    }
}

impl MenuState {
    pub fn new() -> MenuState {
        let mut save_descriptions: Vec<String> = Vec::with_capacity(MAX_SAVEGAMES);
        let mut i: usize = 0;
        while i < MAX_SAVEGAMES {
            save_descriptions.push(String::from("--- UNUSED SLOT ---"));
            i = i + 1;
        }
        MenuState {
            page: MenuPage::NONE,
            cursor: 0,
            bind_grab: false,
            save_descriptions: save_descriptions,
            save_loadable: [false; MAX_SAVEGAMES],
            status_msg: String::new(),
            status_until: 0.0,
        }
    }

    pub fn is_open(&self) -> bool {
        match self.page {
            MenuPage::NONE => false,
            _ => true,
        }
    }

    pub fn toggle(&mut self) {
        if self.is_open() {
            self.page = MenuPage::NONE;
            self.bind_grab = false;
        } else {
            self.page = MenuPage::MAIN;
            self.cursor = 0;
            self.bind_grab = false;
        }
    }

    pub fn set_slot_info(&mut self, slot: usize, desc: &str, loadable: bool) {
        if slot < MAX_SAVEGAMES {
            self.save_descriptions[slot] = String::from(desc);
            self.save_loadable[slot] = loadable;
        }
    }

    pub fn set_status(&mut self, msg: &str, until: f32) {
        self.status_msg = String::from(msg);
        self.status_until = until;
    }

    fn item_count(&self) -> usize {
        match self.page {
            MenuPage::NONE => 0,
            MenuPage::MAIN => 5,
            MenuPage::SINGLE_PLAYER => 3,
            MenuPage::LOAD | MenuPage::SAVE => MAX_SAVEGAMES,
            MenuPage::MULTIPLAYER => 2,
            MenuPage::OPTIONS => 7,
            MenuPage::KEYS => KEY_BIND_COUNT,
            MenuPage::QUIT => 2,
        }
    }

    pub fn handle_key(
        &mut self,
        key: u8,
        input: &mut InputState,
        cvars: &mut CvarRegistry,
        time: f32,
    ) -> MenuAction {
        if !self.is_open() {
            return MenuAction::NONE;
        }

        // Interactive key rebind capture.
        if self.bind_grab {
            if key == K_ESCAPE {
                self.bind_grab = false;
                return MenuAction::NONE;
            }
            let cmd = key_bind_cmd(self.cursor);
            input.bind_key(key, cmd);
            self.bind_grab = false;
            self.set_status("Key bound", time + 1.5);
            return MenuAction::NONE;
        }

        if key == K_ESCAPE {
            match self.page {
                MenuPage::MAIN => {
                    self.page = MenuPage::NONE;
                }
                MenuPage::LOAD | MenuPage::SAVE => {
                    self.page = MenuPage::SINGLE_PLAYER;
                    self.cursor = 0;
                }
                MenuPage::KEYS => {
                    self.page = MenuPage::OPTIONS;
                    self.cursor = 0;
                }
                _ => {
                    self.page = MenuPage::MAIN;
                    self.cursor = 0;
                }
            }
            return MenuAction::NONE;
        }

        let count = self.item_count();
        if count == 0 {
            return MenuAction::NONE;
        }

        if key == K_UPARROW {
            if self.cursor == 0 {
                self.cursor = count - 1;
            } else {
                self.cursor = self.cursor - 1;
            }
            return MenuAction::NONE;
        }
        if key == K_DOWNARROW {
            self.cursor = (self.cursor + 1) % count;
            return MenuAction::NONE;
        }

        match self.page {
            MenuPage::MAIN => {
                if key == K_ENTER {
                    if self.cursor == 0 {
                        self.page = MenuPage::SINGLE_PLAYER;
                        self.cursor = 0;
                    } else if self.cursor == 1 {
                        self.page = MenuPage::MULTIPLAYER;
                        self.cursor = 0;
                    } else if self.cursor == 2 {
                        self.page = MenuPage::OPTIONS;
                        self.cursor = 0;
                    } else if self.cursor == 3 {
                        self.set_status("GamePKG Pure-Rust Quake 1.09", time + 2.5);
                    } else if self.cursor == 4 {
                        self.page = MenuPage::QUIT;
                        self.cursor = 0;
                    }
                }
            }
            MenuPage::SINGLE_PLAYER => {
                if key == K_ENTER {
                    if self.cursor == 0 {
                        self.page = MenuPage::NONE;
                        return MenuAction::NEW_GAME;
                    } else if self.cursor == 1 {
                        self.page = MenuPage::LOAD;
                        self.cursor = 0;
                    } else if self.cursor == 2 {
                        self.page = MenuPage::SAVE;
                        self.cursor = 0;
                    }
                }
            }
            MenuPage::LOAD => {
                if key == K_ENTER && self.cursor < MAX_SAVEGAMES {
                    if self.save_loadable[self.cursor] {
                        let slot = self.cursor;
                        self.page = MenuPage::NONE;
                        return MenuAction::LOAD_SLOT(slot);
                    }
                    self.set_status("Slot is empty", time + 1.5);
                }
            }
            MenuPage::SAVE => {
                if key == K_ENTER && self.cursor < MAX_SAVEGAMES {
                    let slot = self.cursor;
                    self.page = MenuPage::NONE;
                    return MenuAction::SAVE_SLOT(slot);
                }
            }
            MenuPage::MULTIPLAYER => {
                if key == K_ENTER {
                    if self.cursor == 0 {
                        self.set_status("Use console: connect <ip:port>", time + 2.5);
                    } else {
                        self.page = MenuPage::MAIN;
                        self.cursor = 0;
                    }
                }
            }
            MenuPage::OPTIONS => {
                if key == K_LEFTARROW || key == K_RIGHTARROW {
                    let dir = if key == K_RIGHTARROW { 1.0 } else { -1.0 };
                    self.adjust_option(dir, cvars);
                } else if key == K_ENTER {
                    if self.cursor == 0 {
                        self.page = MenuPage::KEYS;
                        self.cursor = 0;
                    } else if self.cursor == 1 {
                        self.page = MenuPage::NONE;
                        return MenuAction::OPEN_CONSOLE;
                    } else if self.cursor == 2 {
                        input.set_default_bindings();
                        cvars.set_value("sensitivity", 3.0);
                        cvars.set_value("volume", 0.7);
                        cvars.set_value("m_pitch", 0.022);
                        cvars.set_value("freelook", 1.0);
                        self.set_status("Defaults restored", time + 1.5);
                    } else {
                        self.adjust_option(1.0, cvars);
                    }
                }
            }
            MenuPage::KEYS => {
                if key == K_ENTER {
                    self.bind_grab = true;
                } else if key == K_BACKSPACE {
                    let cmd = key_bind_cmd(self.cursor);
                    let (k1, k2) = input.find_keys_for_command(cmd);
                    if let Some(k) = k1 {
                        input.unbind_key(k);
                    }
                    if let Some(k) = k2 {
                        input.unbind_key(k);
                    }
                }
            }
            MenuPage::QUIT => {
                if key == b'y' || key == b'Y' || (key == K_ENTER && self.cursor == 0) {
                    return MenuAction::QUIT_GAME;
                }
                if key == b'n' || key == b'N' || (key == K_ENTER && self.cursor == 1) {
                    self.page = MenuPage::MAIN;
                    self.cursor = 0;
                }
            }
            MenuPage::NONE => {}
        }
        MenuAction::NONE
    }

    fn adjust_option(&mut self, dir: f32, cvars: &mut CvarRegistry) {
        if self.cursor == 3 {
            let s = clamp_f32(cvars.get_value("sensitivity") + dir * 0.5, 1.0, 11.0);
            cvars.set_value("sensitivity", s);
        } else if self.cursor == 4 {
            let v = clamp_f32(cvars.get_value("volume") + dir * 0.1, 0.0, 1.0);
            cvars.set_value("volume", v);
        } else if self.cursor == 5 {
            let cur = cvars.get_value("cl_forwardspeed");
            cvars.set_value("cl_forwardspeed", if cur > 250.0 { 200.0 } else { 400.0 });
        } else if self.cursor == 6 {
            let cur = cvars.get_value("m_pitch");
            cvars.set_value("m_pitch", -cur);
        }
    }

    pub fn draw(
        &self,
        video: &mut Video,
        gfx: &mut GfxCache,
        pak: &crate::pak::PakFilesystem,
        input: &InputState,
        cvars: &CvarRegistry,
        time: f32,
    ) {
        if !self.is_open() {
            return;
        }
        // Subtle menu backdrop panel.
        video.draw_fill(24, 16, (BASE_W as i32) - 48, (BASE_H as i32) - 44, 4);
        video.draw_fill(24, 16, (BASE_W as i32) - 48, 1, 110);
        video.draw_fill(24, (BASE_H as i32) - 29, (BASE_W as i32) - 48, 1, 110);

        if let Some(plaque) = gfx.load_pak_pic(pak, "gfx/qplaque.lmp") {
            video.draw_pic(16, 4, plaque, true);
        }

        match self.page {
            MenuPage::MAIN => {
                video.draw_string(104, 24, "QUAKE MAIN MENU", true, &gfx.conchars);
                let labels = [
                    "Single Player",
                    "Multiplayer",
                    "Options",
                    "Help / Info",
                    "Quit",
                ];
                let mut i: usize = 0;
                while i < labels.len() {
                    let y = 52 + (i as i32) * 16;
                    if i == self.cursor {
                        video.draw_char(64, y, 13, &gfx.conchars);
                    }
                    video.draw_string(80, y, labels[i], i == self.cursor, &gfx.conchars);
                    i = i + 1;
                }
            }
            MenuPage::SINGLE_PLAYER => {
                video.draw_string(96, 24, "SINGLE PLAYER", true, &gfx.conchars);
                let labels = ["New Game", "Load Game", "Save Game"];
                let mut i: usize = 0;
                while i < labels.len() {
                    let y = 56 + (i as i32) * 16;
                    if i == self.cursor {
                        video.draw_char(64, y, 13, &gfx.conchars);
                    }
                    video.draw_string(80, y, labels[i], i == self.cursor, &gfx.conchars);
                    i = i + 1;
                }
            }
            MenuPage::LOAD | MenuPage::SAVE => {
                let title = match self.page {
                    MenuPage::LOAD => "LOAD GAME",
                    _ => "SAVE GAME",
                };
                video.draw_string(112, 22, title, true, &gfx.conchars);
                let mut i: usize = 0;
                while i < MAX_SAVEGAMES {
                    let y = 40 + (i as i32) * 10;
                    if i == self.cursor {
                        video.draw_char(32, y, 13, &gfx.conchars);
                    }
                    let mut line = String::from("S");
                    line.push_str(&format_i32(i as i32));
                    line.push_str(": ");
                    line.push_str(&self.save_descriptions[i]);
                    video.draw_string(44, y, &line, i == self.cursor, &gfx.conchars);
                    i = i + 1;
                }
            }
            MenuPage::MULTIPLAYER => {
                video.draw_string(108, 24, "MULTIPLAYER", true, &gfx.conchars);
                let labels = ["Join UDP Server (console)", "Back"];
                let mut i: usize = 0;
                while i < labels.len() {
                    let y = 56 + (i as i32) * 16;
                    if i == self.cursor {
                        video.draw_char(48, y, 13, &gfx.conchars);
                    }
                    video.draw_string(64, y, labels[i], i == self.cursor, &gfx.conchars);
                    i = i + 1;
                }
            }
            MenuPage::OPTIONS => {
                video.draw_string(120, 24, "OPTIONS", true, &gfx.conchars);
                let sens_pct = (cvars.get_value("sensitivity") * 10.0) as i32;
                let vol_pct = (cvars.get_value("volume") * 100.0) as i32;
                let run_on = cvars.get_value("cl_forwardspeed") > 250.0;
                let inv_on = cvars.get_value("m_pitch") < 0.0;

                let mut l_sens = String::from("Mouse Speed:   ");
                l_sens.push_str(&format_i32(sens_pct));
                let mut l_vol = String::from("Sound Volume:  ");
                l_vol.push_str(&format_i32(vol_pct));
                l_vol.push('%');
                let l_run = if run_on {
                    "Always Run:    ON"
                } else {
                    "Always Run:    OFF"
                };
                let l_inv = if inv_on {
                    "Invert Mouse:  ON"
                } else {
                    "Invert Mouse:  OFF"
                };

                let rows: [&str; 7] = [
                    "Customize Controls",
                    "Go to Console",
                    "Reset to Defaults",
                    &l_sens,
                    &l_vol,
                    l_run,
                    l_inv,
                ];
                let mut i: usize = 0;
                while i < rows.len() {
                    let y = 46 + (i as i32) * 14;
                    if i == self.cursor {
                        video.draw_char(40, y, 13, &gfx.conchars);
                    }
                    video.draw_string(52, y, rows[i], i == self.cursor, &gfx.conchars);
                    i = i + 1;
                }
            }
            MenuPage::KEYS => {
                video.draw_string(80, 22, "CUSTOMIZE CONTROLS", true, &gfx.conchars);
                let mut i: usize = 0;
                while i < KEY_BIND_COUNT {
                    let y = 40 + (i as i32) * 11;
                    if i == self.cursor {
                        video.draw_char(32, y, if self.bind_grab { b'=' } else { 13 }, &gfx.conchars);
                    }
                    video.draw_string(44, y, key_bind_label(i), i == self.cursor, &gfx.conchars);
                    let (k1, _) = input.find_keys_for_command(key_bind_cmd(i));
                    let ktext = if self.bind_grab && i == self.cursor {
                        String::from("PRESS KEY")
                    } else if let Some(k) = k1 {
                        quake_key_to_name(k)
                    } else {
                        String::from("---")
                    };
                    video.draw_string(180, y, &ktext, i == self.cursor, &gfx.conchars);
                    i = i + 1;
                }
            }
            MenuPage::QUIT => {
                video.draw_string(76, 56, "ARE YOU SURE YOU WANT", true, &gfx.conchars);
                video.draw_string(108, 68, "TO QUIT? (Y/N)", true, &gfx.conchars);
                let labels = ["Yes - Quit", "No - Stay"];
                let mut i: usize = 0;
                while i < 2 {
                    let y = 96 + (i as i32) * 14;
                    if i == self.cursor {
                        video.draw_char(88, y, 13, &gfx.conchars);
                    }
                    video.draw_string(104, y, labels[i], i == self.cursor, &gfx.conchars);
                    i = i + 1;
                }
            }
            MenuPage::NONE => {}
        }

        if time < self.status_until && !self.status_msg.is_empty() {
            video.draw_string(40, (BASE_H as i32) - 42, &self.status_msg, true, &gfx.conchars);
        }
    }
}
