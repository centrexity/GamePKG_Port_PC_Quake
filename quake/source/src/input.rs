// Quake keyboard, rebindable key table, mouse-look, and gamepad input
// (keys.h, keys.c, cl_input.c, in_win.c).

use crate::cvar::CvarRegistry;
use crate::physics::UserCmd;
use crate::qmath::{ascii_eq_ignore_case, clamp_f32};

// Quake key codes (keys.h).
pub const K_TAB: u8 = 9;
pub const K_ENTER: u8 = 13;
pub const K_ESCAPE: u8 = 27;
pub const K_SPACE: u8 = 32;
pub const K_BACKSPACE: u8 = 127;
pub const K_UPARROW: u8 = 128;
pub const K_DOWNARROW: u8 = 129;
pub const K_LEFTARROW: u8 = 130;
pub const K_RIGHTARROW: u8 = 131;
pub const K_ALT: u8 = 132;
pub const K_CTRL: u8 = 133;
pub const K_SHIFT: u8 = 134;
pub const K_F1: u8 = 135;
pub const K_F2: u8 = 136;
pub const K_F3: u8 = 137;
pub const K_F4: u8 = 138;
pub const K_F5: u8 = 139;
pub const K_F6: u8 = 140;
pub const K_F7: u8 = 141;
pub const K_F8: u8 = 142;
pub const K_F9: u8 = 143;
pub const K_F10: u8 = 144;
pub const K_F11: u8 = 145;
pub const K_F12: u8 = 146;
pub const K_INS: u8 = 147;
pub const K_DEL: u8 = 148;
pub const K_PGDN: u8 = 149;
pub const K_PGUP: u8 = 150;
pub const K_HOME: u8 = 151;
pub const K_END: u8 = 152;
pub const K_PAUSE: u8 = 255;

pub const K_MOUSE1: u8 = 200;
pub const K_MOUSE2: u8 = 201;
pub const K_MOUSE3: u8 = 202;
pub const K_MWHEELUP: u8 = 239;
pub const K_MWHEELDOWN: u8 = 240;

// GamePKG native-input ABI event kinds (include/gamepkg_input.h).
pub const IN_EVT_RESET: u32 = 0;
pub const IN_EVT_KEY_DOWN: u32 = 1;
pub const IN_EVT_KEY_UP: u32 = 2;
pub const IN_EVT_POINTER: u32 = 3;
pub const IN_EVT_RELATIVE: u32 = 4;
pub const IN_EVT_MOUSE_DOWN: u32 = 5;
pub const IN_EVT_MOUSE_UP: u32 = 6;
pub const IN_EVT_WHEEL: u32 = 7;
pub const IN_EVT_FOCUS: u32 = 11;
pub const IN_EVT_TEXT: u32 = 17;

// GamePKG gamepad button masks (include/gamepkg_input.h).
pub const GP_DPAD_UP: u32 = 1 << 0;
pub const GP_DPAD_DOWN: u32 = 1 << 1;
pub const GP_DPAD_LEFT: u32 = 1 << 2;
pub const GP_DPAD_RIGHT: u32 = 1 << 3;
pub const GP_START: u32 = 1 << 4;
pub const GP_BACK: u32 = 1 << 5;
pub const GP_LB: u32 = 1 << 8;
pub const GP_RB: u32 = 1 << 9;
pub const GP_SOUTH: u32 = 1 << 12;
pub const GP_EAST: u32 = 1 << 13;
pub const GP_WEST: u32 = 1 << 14;
pub const GP_NORTH: u32 = 1 << 15;

pub const STICK_DEADZONE: i16 = 6000;
pub const TRIGGER_DEADZONE: u16 = 12000;

pub fn hid_to_quake_key(hid: u32) -> Option<u8> {
    let code = hid & 0xffff;
    if code >= 0x04 && code <= 0x1d {
        return Some(b'a' + ((code - 0x04) as u8));
    }
    if code >= 0x1e && code <= 0x26 {
        return Some(b'1' + ((code - 0x1e) as u8));
    }
    match code {
        0x27 => Some(b'0'),
        0x28 | 0x58 => Some(K_ENTER),
        0x29 => Some(K_ESCAPE),
        0x2a => Some(K_BACKSPACE),
        0x2b => Some(K_TAB),
        0x2c => Some(K_SPACE),
        0x2d | 0x56 => Some(b'-'),
        0x2e | 0x57 => Some(b'='),
        0x2f => Some(b'['),
        0x30 => Some(b']'),
        0x31 => Some(b'\\'),
        0x33 => Some(b';'),
        0x34 => Some(b'\''),
        0x35 => Some(b'`'),
        0x36 => Some(b','),
        0x37 => Some(b'.'),
        0x38 => Some(b'/'),
        0x3a..=0x45 => Some(K_F1 + ((code - 0x3a) as u8)),
        0x48 => Some(K_PAUSE),
        0x49 => Some(K_INS),
        0x4a => Some(K_HOME),
        0x4b => Some(K_PGUP),
        0x4c => Some(K_DEL),
        0x4d => Some(K_END),
        0x4e => Some(K_PGDN),
        0x4f => Some(K_RIGHTARROW),
        0x50 => Some(K_LEFTARROW),
        0x51 => Some(K_DOWNARROW),
        0x52 => Some(K_UPARROW),
        0xe0 | 0xe4 => Some(K_CTRL),
        0xe1 | 0xe5 => Some(K_SHIFT),
        0xe2 | 0xe6 => Some(K_ALT),
        _ => None,
    }
}

pub fn quake_key_to_name(key: u8) -> String {
    if key >= b'!' && key <= b'~' && key != b'\\' {
        let mut s = String::new();
        s.push(key as char);
        return s;
    }
    match key {
        K_TAB => String::from("TAB"),
        K_ENTER => String::from("ENTER"),
        K_ESCAPE => String::from("ESCAPE"),
        K_SPACE => String::from("SPACE"),
        K_BACKSPACE => String::from("BACKSPACE"),
        K_UPARROW => String::from("UPARROW"),
        K_DOWNARROW => String::from("DOWNARROW"),
        K_LEFTARROW => String::from("LEFTARROW"),
        K_RIGHTARROW => String::from("RIGHTARROW"),
        K_ALT => String::from("ALT"),
        K_CTRL => String::from("CTRL"),
        K_SHIFT => String::from("SHIFT"),
        K_F1 => String::from("F1"),
        K_F2 => String::from("F2"),
        K_F3 => String::from("F3"),
        K_F4 => String::from("F4"),
        K_F5 => String::from("F5"),
        K_F6 => String::from("F6"),
        K_F7 => String::from("F7"),
        K_F8 => String::from("F8"),
        K_F9 => String::from("F9"),
        K_F10 => String::from("F10"),
        K_F11 => String::from("F11"),
        K_F12 => String::from("F12"),
        K_INS => String::from("INS"),
        K_DEL => String::from("DEL"),
        K_PGDN => String::from("PGDN"),
        K_PGUP => String::from("PGUP"),
        K_HOME => String::from("HOME"),
        K_END => String::from("END"),
        K_MOUSE1 => String::from("MOUSE1"),
        K_MOUSE2 => String::from("MOUSE2"),
        K_MOUSE3 => String::from("MOUSE3"),
        K_MWHEELUP => String::from("MWHEELUP"),
        K_MWHEELDOWN => String::from("MWHEELDOWN"),
        K_PAUSE => String::from("PAUSE"),
        _ => String::from("UNKNOWN"),
    }
}

pub fn name_to_quake_key(name: &str) -> Option<u8> {
    let b = name.as_bytes();
    if b.len() == 1 && b[0] >= 32 && b[0] < 127 {
        let ch = if b[0] >= b'A' && b[0] <= b'Z' {
            b[0] + 32
        } else {
            b[0]
        };
        return Some(ch);
    }
    if ascii_eq_ignore_case(name, "TAB") { return Some(K_TAB); }
    if ascii_eq_ignore_case(name, "ENTER") { return Some(K_ENTER); }
    if ascii_eq_ignore_case(name, "ESCAPE") { return Some(K_ESCAPE); }
    if ascii_eq_ignore_case(name, "SPACE") { return Some(K_SPACE); }
    if ascii_eq_ignore_case(name, "BACKSPACE") { return Some(K_BACKSPACE); }
    if ascii_eq_ignore_case(name, "UPARROW") { return Some(K_UPARROW); }
    if ascii_eq_ignore_case(name, "DOWNARROW") { return Some(K_DOWNARROW); }
    if ascii_eq_ignore_case(name, "LEFTARROW") { return Some(K_LEFTARROW); }
    if ascii_eq_ignore_case(name, "RIGHTARROW") { return Some(K_RIGHTARROW); }
    if ascii_eq_ignore_case(name, "ALT") { return Some(K_ALT); }
    if ascii_eq_ignore_case(name, "CTRL") { return Some(K_CTRL); }
    if ascii_eq_ignore_case(name, "SHIFT") { return Some(K_SHIFT); }
    if ascii_eq_ignore_case(name, "F1") { return Some(K_F1); }
    if ascii_eq_ignore_case(name, "F2") { return Some(K_F2); }
    if ascii_eq_ignore_case(name, "F3") { return Some(K_F3); }
    if ascii_eq_ignore_case(name, "F4") { return Some(K_F4); }
    if ascii_eq_ignore_case(name, "F5") { return Some(K_F5); }
    if ascii_eq_ignore_case(name, "F6") { return Some(K_F6); }
    if ascii_eq_ignore_case(name, "F7") { return Some(K_F7); }
    if ascii_eq_ignore_case(name, "F8") { return Some(K_F8); }
    if ascii_eq_ignore_case(name, "F9") { return Some(K_F9); }
    if ascii_eq_ignore_case(name, "F10") { return Some(K_F10); }
    if ascii_eq_ignore_case(name, "F11") { return Some(K_F11); }
    if ascii_eq_ignore_case(name, "F12") { return Some(K_F12); }
    if ascii_eq_ignore_case(name, "INS") { return Some(K_INS); }
    if ascii_eq_ignore_case(name, "DEL") { return Some(K_DEL); }
    if ascii_eq_ignore_case(name, "PGDN") { return Some(K_PGDN); }
    if ascii_eq_ignore_case(name, "PGUP") { return Some(K_PGUP); }
    if ascii_eq_ignore_case(name, "HOME") { return Some(K_HOME); }
    if ascii_eq_ignore_case(name, "END") { return Some(K_END); }
    if ascii_eq_ignore_case(name, "MOUSE1") { return Some(K_MOUSE1); }
    if ascii_eq_ignore_case(name, "MOUSE2") { return Some(K_MOUSE2); }
    if ascii_eq_ignore_case(name, "MOUSE3") { return Some(K_MOUSE3); }
    if ascii_eq_ignore_case(name, "MWHEELUP") { return Some(K_MWHEELUP); }
    if ascii_eq_ignore_case(name, "MWHEELDOWN") { return Some(K_MWHEELDOWN); }
    if ascii_eq_ignore_case(name, "PAUSE") { return Some(K_PAUSE); }
    None
}

pub struct InputState {
    pub key_down: [bool; 256],
    pub bindings: Vec<String>,
    pub mouse_dx: f32,
    pub mouse_dy: f32,
    pub pending_impulse: u8,
    pub pending_commands: Vec<String>,
    pub in_forward: bool,
    pub in_back: bool,
    pub in_moveleft: bool,
    pub in_moveright: bool,
    pub in_left: bool,
    pub in_right: bool,
    pub in_up: bool,
    pub in_down: bool,
    pub in_lookup: bool,
    pub in_lookdown: bool,
    pub in_strafe: bool,
    pub in_speed: bool,
    pub in_attack: bool,
    pub in_jump: bool,
    pub in_mlook: bool,
    pub in_klook: bool,
    pub prev_pad_buttons: u32,
    pub pad_forward: f32,
    pub pad_side: f32,
    pub pad_yaw: f32,
    pub pad_pitch: f32,
    pub pad_attack: bool,
    pub pad_jump: bool,
    pub pad_menu_toggle: bool,
    pub pad_confirm: bool,
    pub pad_up_edge: bool,
    pub pad_down_edge: bool,
    pub pad_left_edge: bool,
    pub pad_right_edge: bool,
}

impl InputState {
    pub fn new() -> InputState {
        let mut bindings: Vec<String> = Vec::with_capacity(256);
        let mut i: usize = 0;
        while i < 256 {
            bindings.push(String::new());
            i = i + 1;
        }
        let mut st = InputState {
            key_down: [false; 256],
            bindings: bindings,
            mouse_dx: 0.0,
            mouse_dy: 0.0,
            pending_impulse: 0,
            pending_commands: Vec::new(),
            in_forward: false,
            in_back: false,
            in_moveleft: false,
            in_moveright: false,
            in_left: false,
            in_right: false,
            in_up: false,
            in_down: false,
            in_lookup: false,
            in_lookdown: false,
            in_strafe: false,
            in_speed: false,
            in_attack: false,
            in_jump: false,
            in_mlook: false,
            in_klook: false,
            prev_pad_buttons: 0,
            pad_forward: 0.0,
            pad_side: 0.0,
            pad_yaw: 0.0,
            pad_pitch: 0.0,
            pad_attack: false,
            pad_jump: false,
            pad_menu_toggle: false,
            pad_confirm: false,
            pad_up_edge: false,
            pad_down_edge: false,
            pad_left_edge: false,
            pad_right_edge: false,
        };
        st.set_default_bindings();
        st
    }

    pub fn set_default_bindings(&mut self) {
        self.unbind_all();
        // Modern WASD + classic arrow bindings.
        self.bind_key(b'w', "+forward");
        self.bind_key(b's', "+back");
        self.bind_key(b'a', "+moveleft");
        self.bind_key(b'd', "+moveright");
        self.bind_key(K_UPARROW, "+forward");
        self.bind_key(K_DOWNARROW, "+back");
        self.bind_key(K_LEFTARROW, "+left");
        self.bind_key(K_RIGHTARROW, "+right");
        self.bind_key(b',', "+moveleft");
        self.bind_key(b'.', "+moveright");
        self.bind_key(K_SPACE, "+jump");
        self.bind_key(K_CTRL, "+attack");
        self.bind_key(K_MOUSE1, "+attack");
        self.bind_key(K_MOUSE2, "+jump");
        self.bind_key(K_SHIFT, "+speed");
        self.bind_key(K_ALT, "+strafe");
        self.bind_key(b'/', "impulse 10");
        self.bind_key(b'q', "impulse 10");
        self.bind_key(K_MWHEELUP, "impulse 10");
        self.bind_key(K_MWHEELDOWN, "impulse 12");
        self.bind_key(b'1', "impulse 1");
        self.bind_key(b'2', "impulse 2");
        self.bind_key(b'3', "impulse 3");
        self.bind_key(b'4', "impulse 4");
        self.bind_key(b'5', "impulse 5");
        self.bind_key(b'6', "impulse 6");
        self.bind_key(b'7', "impulse 7");
        self.bind_key(b'8', "impulse 8");
        self.bind_key(K_F6, "echo Quicksaving...; save quick");
        self.bind_key(K_F9, "echo Quickloading...; load quick");
        self.bind_key(K_ESCAPE, "togglemenu");
    }

    pub fn bind_key(&mut self, key: u8, cmd: &str) {
        self.bindings[key as usize] = String::from(cmd);
    }

    pub fn unbind_key(&mut self, key: u8) {
        self.bindings[key as usize].clear();
    }

    pub fn unbind_all(&mut self) {
        let mut i: usize = 0;
        while i < 256 {
            self.bindings[i].clear();
            i = i + 1;
        }
    }

    pub fn find_keys_for_command(&self, cmd: &str) -> (Option<u8>, Option<u8>) {
        let mut first: Option<u8> = None;
        let mut second: Option<u8> = None;
        let mut i: usize = 0;
        while i < 256 {
            if !self.bindings[i].is_empty() && ascii_eq_ignore_case(&self.bindings[i], cmd) {
                if first.is_none() {
                    first = Some(i as u8);
                } else {
                    second = Some(i as u8);
                    break;
                }
            }
            i = i + 1;
        }
        (first, second)
    }

    pub fn clear_held_keys(&mut self) {
        let mut i: usize = 0;
        while i < 256 {
            self.key_down[i] = false;
            i = i + 1;
        }
        self.in_forward = false;
        self.in_back = false;
        self.in_moveleft = false;
        self.in_moveright = false;
        self.in_left = false;
        self.in_right = false;
        self.in_up = false;
        self.in_down = false;
        self.in_lookup = false;
        self.in_lookdown = false;
        self.in_strafe = false;
        self.in_speed = false;
        self.in_attack = false;
        self.in_jump = false;
        self.in_mlook = false;
        self.in_klook = false;
        self.mouse_dx = 0.0;
        self.mouse_dy = 0.0;
    }

    pub fn key_event(&mut self, key: u8, down: bool) {
        self.key_down[key as usize] = down;
        let binding = self.bindings[key as usize].clone();
        if binding.is_empty() {
            return;
        }
        let b = binding.as_bytes();
        if b[0] == b'+' {
            self.apply_action_cmd(&binding, down);
        } else if down {
            if binding.starts_with("impulse ") {
                let imp = parse_small_u8(&binding, 8);
                self.pending_impulse = imp;
            } else {
                self.pending_commands.push(binding);
            }
        }
    }

    pub fn apply_action_cmd(&mut self, cmd: &str, down: bool) {
        if ascii_eq_ignore_case(cmd, "+forward") { self.in_forward = down; }
        else if ascii_eq_ignore_case(cmd, "+back") { self.in_back = down; }
        else if ascii_eq_ignore_case(cmd, "+moveleft") { self.in_moveleft = down; }
        else if ascii_eq_ignore_case(cmd, "+moveright") { self.in_moveright = down; }
        else if ascii_eq_ignore_case(cmd, "+left") { self.in_left = down; }
        else if ascii_eq_ignore_case(cmd, "+right") { self.in_right = down; }
        else if ascii_eq_ignore_case(cmd, "+moveup") { self.in_up = down; }
        else if ascii_eq_ignore_case(cmd, "+movedown") { self.in_down = down; }
        else if ascii_eq_ignore_case(cmd, "+lookup") { self.in_lookup = down; }
        else if ascii_eq_ignore_case(cmd, "+lookdown") { self.in_lookdown = down; }
        else if ascii_eq_ignore_case(cmd, "+strafe") { self.in_strafe = down; }
        else if ascii_eq_ignore_case(cmd, "+speed") { self.in_speed = down; }
        else if ascii_eq_ignore_case(cmd, "+attack") { self.in_attack = down; }
        else if ascii_eq_ignore_case(cmd, "+jump") { self.in_jump = down; }
        else if ascii_eq_ignore_case(cmd, "+mlook") { self.in_mlook = down; }
        else if ascii_eq_ignore_case(cmd, "+klook") { self.in_klook = down; }
    }

    pub fn add_mouse_delta(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() {
            self.mouse_dx = self.mouse_dx + dx;
        }
        if dy.is_finite() {
            self.mouse_dy = self.mouse_dy + dy;
        }
    }

    pub fn apply_gamepad_snapshot(&mut self, pad: &crate::gamepkg::Gamepad) {
        self.pad_menu_toggle = false;
        self.pad_confirm = false;
        self.pad_up_edge = false;
        self.pad_down_edge = false;
        self.pad_left_edge = false;
        self.pad_right_edge = false;

        if pad.device == 0 {
            self.pad_forward = 0.0;
            self.pad_side = 0.0;
            self.pad_yaw = 0.0;
            self.pad_pitch = 0.0;
            self.pad_attack = false;
            self.pad_jump = false;
            self.prev_pad_buttons = 0;
            return;
        }

        let b = pad.buttons;
        let pressed = b & !self.prev_pad_buttons;
        self.prev_pad_buttons = b;

        if (pressed & GP_START) != 0 || (pressed & GP_BACK) != 0 {
            self.pad_menu_toggle = true;
        }
        if (pressed & GP_SOUTH) != 0 {
            self.pad_confirm = true;
        }
        if (pressed & GP_DPAD_UP) != 0 {
            self.pad_up_edge = true;
        }
        if (pressed & GP_DPAD_DOWN) != 0 {
            self.pad_down_edge = true;
        }
        if (pressed & GP_DPAD_LEFT) != 0 {
            self.pad_left_edge = true;
        }
        if (pressed & GP_DPAD_RIGHT) != 0 {
            self.pad_right_edge = true;
        }
        if (pressed & GP_RB) != 0 {
            self.pending_impulse = 10;
        } else if (pressed & GP_LB) != 0 {
            self.pending_impulse = 12;
        }

        let lx = normalize_stick(pad.left_x, STICK_DEADZONE);
        let ly = normalize_stick(pad.left_y, STICK_DEADZONE);
        let rx = normalize_stick(pad.right_x, STICK_DEADZONE);
        let ry = normalize_stick(pad.right_y, STICK_DEADZONE);

        let dpad_f = if (b & GP_DPAD_UP) != 0 {
            1.0
        } else if (b & GP_DPAD_DOWN) != 0 {
            -1.0
        } else {
            0.0
        };
        let dpad_s = if (b & GP_DPAD_RIGHT) != 0 {
            1.0
        } else if (b & GP_DPAD_LEFT) != 0 {
            -1.0
        } else {
            0.0
        };

        self.pad_forward = clamp_f32(ly + dpad_f, -1.0, 1.0);
        self.pad_side = clamp_f32(lx + dpad_s, -1.0, 1.0);
        self.pad_yaw = rx;
        self.pad_pitch = ry;
        self.pad_attack = pad.right_trigger > TRIGGER_DEADZONE || (b & GP_EAST) != 0;
        self.pad_jump = pad.left_trigger > TRIGGER_DEADZONE || (b & GP_SOUTH) != 0;
    }

    pub fn build_usercmd(
        &mut self,
        dt: f32,
        viewangles: &mut [f32; 3],
        cvars: &CvarRegistry,
    ) -> UserCmd {
        let mut sens = cvars.get_value("sensitivity");
        if sens <= 0.0 {
            sens = 3.0;
        }
        let m_yaw = cvars.get_value("m_yaw");
        let yaw_scale = if m_yaw == 0.0 { 0.022 } else { m_yaw };
        let m_pitch = cvars.get_value("m_pitch");
        let pitch_scale = if m_pitch == 0.0 { 0.022 } else { m_pitch };
        let freelook = cvars.get_value("freelook") != 0.0 || self.in_mlook;
        let always_run = cvars.get_value("cl_forwardspeed") > 250.0;
        let run_mult = if self.in_speed ^ always_run { 1.6 } else { 1.0 };

        let base_fwd = 200.0 * run_mult;
        let base_side = 220.0 * run_mult;
        let turn_speed = 140.0 * run_mult;
        let pitch_speed = 150.0;

        let mut forwardmove: f32 = 0.0;
        let mut sidemove: f32 = 0.0;
        let mut upmove: f32 = 0.0;

        if self.in_forward {
            forwardmove = forwardmove + base_fwd;
        }
        if self.in_back {
            forwardmove = forwardmove - base_fwd;
        }
        if self.in_moveright {
            sidemove = sidemove + base_side;
        }
        if self.in_moveleft {
            sidemove = sidemove - base_side;
        }
        if self.in_up {
            upmove = upmove + 200.0;
        }
        if self.in_down {
            upmove = upmove - 200.0;
        }

        if self.in_strafe {
            if self.in_right {
                sidemove = sidemove + base_side;
            }
            if self.in_left {
                sidemove = sidemove - base_side;
            }
        } else {
            if self.in_left {
                viewangles[1] = viewangles[1] + turn_speed * dt;
            }
            if self.in_right {
                viewangles[1] = viewangles[1] - turn_speed * dt;
            }
        }

        if self.in_lookup {
            viewangles[0] = viewangles[0] - pitch_speed * dt;
        }
        if self.in_lookdown {
            viewangles[0] = viewangles[0] + pitch_speed * dt;
        }

        // Mouse-look (consumes accumulated relative deltas).
        let mx = self.mouse_dx * sens;
        let my = self.mouse_dy * sens;
        self.mouse_dx = 0.0;
        self.mouse_dy = 0.0;

        if self.in_strafe {
            sidemove = sidemove + mx * 4.0;
        } else {
            viewangles[1] = viewangles[1] - mx * yaw_scale;
        }
        if freelook {
            viewangles[0] = viewangles[0] + my * pitch_scale;
        } else {
            forwardmove = forwardmove - my * 2.0;
        }

        // Merge gamepad analog sticks without clobbering keyboard inputs.
        forwardmove = forwardmove + self.pad_forward * base_fwd;
        sidemove = sidemove + self.pad_side * base_side;
        viewangles[1] = viewangles[1] - self.pad_yaw * 180.0 * dt;
        viewangles[0] = viewangles[0] - self.pad_pitch * 130.0 * dt;

        // Clamp Quake view pitch to [-70, +80] degrees and wrap yaw to [0, 360).
        viewangles[0] = clamp_f32(viewangles[0], -70.0, 80.0);
        while viewangles[1] < 0.0 {
            viewangles[1] = viewangles[1] + 360.0;
        }
        while viewangles[1] >= 360.0 {
            viewangles[1] = viewangles[1] - 360.0;
        }

        let mut buttons: u8 = 0;
        if self.in_attack || self.pad_attack {
            buttons = buttons | 1;
        }
        if self.in_jump || self.pad_jump {
            buttons = buttons | 2;
        }
        let imp = self.pending_impulse;
        self.pending_impulse = 0;

        UserCmd {
            viewangles: *viewangles,
            forwardmove: clamp_f32(forwardmove, -400.0, 400.0),
            sidemove: clamp_f32(sidemove, -400.0, 400.0),
            upmove: clamp_f32(upmove, -200.0, 200.0),
            buttons: buttons,
            impulse: imp,
        }
    }
}

fn normalize_stick(raw: i16, deadzone: i16) -> f32 {
    let v = raw as i32;
    let dz = deadzone as i32;
    if v > dz {
        ((v - dz) as f32) / ((32767 - dz) as f32)
    } else if v < -dz {
        ((v + dz) as f32) / ((32768 - dz) as f32)
    } else {
        0.0
    }
}

fn parse_small_u8(s: &str, start: usize) -> u8 {
    let b = s.as_bytes();
    let mut i = start;
    while i < b.len() && b[i] == b' ' {
        i = i + 1;
    }
    let mut v: u32 = 0;
    while i < b.len() && b[i] >= b'0' && b[i] <= b'9' {
        v = v * 10 + ((b[i] - b'0') as u32);
        i = i + 1;
    }
    if v > 255 { 255 } else { v as u8 }
}
