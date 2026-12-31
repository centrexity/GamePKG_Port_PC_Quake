// Quake drop-down console ring buffer, notify overlay, and input line (console.c).

pub const CON_MAX_LINES: usize = 256;
pub const CON_NOTIFY_LINES: usize = 4;
pub const CON_HISTORY_MAX: usize = 32;

pub struct Console {
    pub lines: Vec<String>,
    pub current_line: String,
    pub notify_times: [f32; CON_NOTIFY_LINES],
    pub notify_lines: [String; CON_NOTIFY_LINES],
    pub notify_head: usize,
    pub input_line: String,
    pub history: Vec<String>,
    pub history_pos: usize,
    pub backscroll: usize,
    pub active: bool,
    pub forcedup: bool,
    pub current_frac: f32,
    pub dest_frac: f32,
}

impl Console {
    pub fn new() -> Console {
        Console {
            lines: Vec::new(),
            current_line: String::new(),
            notify_times: [0.0; CON_NOTIFY_LINES],
            notify_lines: [
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
            notify_head: 0,
            input_line: String::new(),
            history: Vec::new(),
            history_pos: 0,
            backscroll: 0,
            active: false,
            forcedup: true,
            current_frac: 1.0,
            dest_frac: 1.0,
        }
    }

    pub fn print(&mut self, text: &str, time: f32) {
        let bytes = text.as_bytes();
        let mut i: usize = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'\n' {
                self.commit_line(time);
            } else if b == b'\r' {
                self.current_line.clear();
            } else if b >= 32 && b < 127 {
                self.current_line.push(b as char);
                if self.current_line.len() >= 38 {
                    self.commit_line(time);
                }
            }
            i = i + 1;
        }
    }

    pub fn println(&mut self, text: &str, time: f32) {
        self.print(text, time);
        self.commit_line(time);
    }

    fn commit_line(&mut self, time: f32) {
        let line = self.current_line.clone();
        self.current_line.clear();
        if self.lines.len() >= CON_MAX_LINES {
            let mut k: usize = 1;
            while k < self.lines.len() {
                self.lines[k - 1] = self.lines[k].clone();
                k = k + 1;
            }
            let _ = self.lines.pop();
        }
        self.lines.push(line.clone());
        let slot = self.notify_head % CON_NOTIFY_LINES;
        self.notify_lines[slot] = line;
        self.notify_times[slot] = time;
        self.notify_head = self.notify_head.wrapping_add(1);
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.current_line.clear();
        self.backscroll = 0;
    }

    pub fn toggle(&mut self) {
        self.active = !self.active;
        self.dest_frac = if self.active { 0.5 } else { 0.0 };
    }

    pub fn update(&mut self, dt: f32, conspeed: f32) {
        let target = if self.forcedup {
            1.0
        } else if self.active {
            0.5
        } else {
            0.0
        };
        self.dest_frac = target;
        let step = (conspeed / 200.0) * dt;
        if self.current_frac < target {
            self.current_frac = self.current_frac + step;
            if self.current_frac > target {
                self.current_frac = target;
            }
        } else if self.current_frac > target {
            self.current_frac = self.current_frac - step;
            if self.current_frac < target {
                self.current_frac = target;
            }
        }
    }

    pub fn key_char(&mut self, ch: u8) {
        if ch >= 32 && ch < 127 && self.input_line.len() < 120 {
            self.input_line.push(ch as char);
        }
    }

    pub fn key_backspace(&mut self) {
        let _ = self.input_line.pop();
    }

    pub fn key_enter(&mut self, time: f32) -> Option<String> {
        let cmd = self.input_line.clone();
        self.input_line.clear();
        let mut echo = String::from("]");
        echo.push_str(&cmd);
        self.println(&echo, time);
        if cmd.is_empty() {
            return None;
        }
        if self.history.len() >= CON_HISTORY_MAX {
            let mut k: usize = 1;
            while k < self.history.len() {
                self.history[k - 1] = self.history[k].clone();
                k = k + 1;
            }
            let _ = self.history.pop();
        }
        self.history.push(cmd.clone());
        self.history_pos = self.history.len();
        self.backscroll = 0;
        Some(cmd)
    }

    pub fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        if self.history_pos > 0 {
            self.history_pos = self.history_pos - 1;
        }
        self.input_line = self.history[self.history_pos].clone();
    }

    pub fn history_down(&mut self) {
        if self.history.is_empty() {
            return;
        }
        if self.history_pos + 1 < self.history.len() {
            self.history_pos = self.history_pos + 1;
            self.input_line = self.history[self.history_pos].clone();
        } else {
            self.history_pos = self.history.len();
            self.input_line.clear();
        }
    }
}
