// GamePKG 0.5.x `game_main` native-services runtime scaffold for Quake.

pub const GRANT_KIND_SAVE: u32 = 2;
pub const GRANT_KIND_ROM: u32 = 3;
pub const PAK_MAX_BYTES: u64 = 128 * 1024 * 1024;
pub const PAK_READ_CHUNK: u64 = 1024 * 1024;

pub const HID_ENTER: u32 = 0x28;
pub const HID_BACKQUOTE: u32 = 0x35;
pub const HID_F4: u32 = 0x3d;
pub const HID_LEFT_ALT: u32 = 0xe2;
pub const HID_RIGHT_ALT: u32 = 0xe6;

const NS_PER_SEC: u64 = 1_000_000_000;
const HOST_HZ: u64 = 72;

pub fn read_all_rom_grants() -> Vec<Vec<u8>> {
    let mut paks: Vec<Vec<u8>> = Vec::new();
    let grants = match crate::gamepkg::grants() {
        Ok(g) => g,
        Err(_) => return paks,
    };
    let mut gi: usize = 0;
    while gi < grants.len() {
        if grants[gi].kind == GRANT_KIND_ROM {
            if let Some(data) = read_single_rom(grants[gi].id) {
                paks.push(data);
            }
        }
        gi = gi + 1;
    }
    paks
}

fn read_single_rom(grant_id: u64) -> Option<Vec<u8>> {
    let len = match crate::gamepkg::file_size(grant_id) {
        Ok(n) => n,
        Err(_) => return None,
    };
    if len == 0 || len > PAK_MAX_BYTES {
        return None;
    }
    let view = match crate::gamepkg::file_rom_view(grant_id, 0, len) {
        Ok(v) => v,
        Err(_) => return None,
    };
    let mut data: Vec<u8> = Vec::new();
    data.resize(len as usize, 0u8);
    let mut offset: u64 = 0;
    while offset < len {
        let mut end = offset + PAK_READ_CHUNK;
        if end > len {
            end = len;
        }
        let n = match crate::gamepkg::file_read(
            view,
            offset,
            &mut data[offset as usize..end as usize],
        ) {
            Ok(read_n) => read_n,
            Err(_) => {
                let _ = crate::gamepkg::file_close(view);
                return None;
            }
        };
        if n == 0 {
            let _ = crate::gamepkg::file_close(view);
            return None;
        }
        offset = offset + (n as u64);
    }
    let _ = crate::gamepkg::file_close(view);
    Some(data)
}

pub fn fit_aspect_rect(win_w: u32, win_h: u32, widescreen: bool) -> [f32; 4] {
    let ww = if win_w == 0 { 640.0 } else { win_w as f32 };
    let wh = if win_h == 0 { 480.0 } else { win_h as f32 };
    let target_aspect = if widescreen { 16.0 / 9.0 } else { 4.0 / 3.0 };
    let win_aspect = ww / wh;
    if win_aspect > target_aspect {
        let h = wh;
        let w = h * target_aspect;
        let x = (ww - w) * 0.5;
        [x, 0.0, w, h]
    } else {
        let w = ww;
        let h = w / target_aspect;
        let y = (wh - h) * 0.5;
        [0.0, y, w, h]
    }
}

pub fn game_main() {
    let paks = read_all_rom_grants();
    if paks.is_empty() {
        let _ = crate::gamepkg::diagnostic_bytes(
            3,
            1,
            b"Quake: no PAK0.PAK ROM grant supplied",
        );
        return;
    }

    let mut render_scale: u32 = 2;
    let mut widescreen = false;
    let mut linear_filter = false;
    if let Ok(ls) = crate::gamepkg::launch_settings() {
        if let Some(s) = ls.render_scale {
            if s >= 1 && s <= 4 {
                render_scale = s as u32;
            }
        }
        if let Some(ws) = ls.widescreen {
            widescreen = ws;
        }
        if let Some(aa) = ls.antialiasing {
            linear_filter = aa != 0;
        }
        if let Some(want_fs) = ls.fullscreen {
            if let Ok(ws) = crate::gamepkg::window_state() {
                if ws.fullscreen != want_fs {
                    let _ = crate::gamepkg::fullscreen(want_fs);
                }
            }
        }
    }

    let iw = 320u32 * render_scale;
    let ih = 200u32 * render_scale;
    let mut rgba: Vec<u8> = Vec::new();
    rgba.resize((iw as usize) * (ih as usize) * 4, 0u8);
    let mut overlay_rgba: Vec<u8> = Vec::new();
    overlay_rgba.resize(crate::overlay::OVERLAY_BYTES, 0u8);

    let mut left_alt = false;
    let mut right_alt = false;
    let mut stats_visible = false;
    let mut frame: u64 = 0;
    let mut tick: u64 = 0;
    let mut prev_frame_img: Option<u64> = None;
    let mut prev_overlay_img: Option<u64> = None;

    let (mut now_ns, _) = match crate::gamepkg::monotonic() {
        Ok(t) => t,
        Err(_) => (0, 0),
    };
    let mut next_tick_ns = now_ns;
    let mut tick_rem: u64 = 0;
    let mut last_present_ns = now_ns;
    let mut last_present_dt_us: u64 = 0;
    let mut last_work_us: u64 = 0;

    loop {
        let (loop_start_ns, loop_gen) = match crate::gamepkg::monotonic() {
            Ok(t) => t,
            Err(_) => break,
        };
        now_ns = loop_start_ns;
        let ws = match crate::gamepkg::window_state() {
            Ok(w) => w,
            Err(_) => break,
        };
        if ws.closed {
            break;
        }

        let mut quit_now = false;
        let mut toggle_fs = false;
        if let Ok(events) = crate::gamepkg::input_events() {
            let mut i: usize = 0;
            while i < events.len() {
                let ev = events[i];
                if ev.kind == 1 || ev.kind == 2 {
                    let down = ev.kind == 1;
                    if ev.code == HID_LEFT_ALT {
                        left_alt = down;
                    } else if ev.code == HID_RIGHT_ALT {
                        right_alt = down;
                    }
                    if down {
                        let alt = left_alt || right_alt;
                        if ev.code == HID_BACKQUOTE {
                            stats_visible = !stats_visible;
                        } else if ev.code == HID_F4 && alt {
                            quit_now = true;
                        } else if ev.code == HID_ENTER && alt {
                            toggle_fs = true;
                        }
                    }
                }
                i = i + 1;
            }
        }
        if quit_now {
            break;
        }
        if toggle_fs {
            let _ = crate::gamepkg::fullscreen(!ws.fullscreen);
        }

        if now_ns >= next_tick_ns {
            tick = tick.wrapping_add(1);
            let step = (NS_PER_SEC + tick_rem) / HOST_HZ;
            tick_rem = (NS_PER_SEC + tick_rem) % HOST_HZ;
            next_tick_ns = next_tick_ns.wrapping_add(step);
        }

        if ws.width > 0 && ws.height > 0 {
            let mut idx: usize = 0;
            while idx + 3 < rgba.len() {
                rgba[idx] = 32;
                rgba[idx + 1] = 24;
                rgba[idx + 2] = 18;
                rgba[idx + 3] = 255;
                idx = idx + 4;
            }
            if let Ok(frame_img) = crate::gamepkg::image_create(iw, ih, &rgba) {
                let dst = fit_aspect_rect(ws.width, ws.height, widescreen);
                let mut draws: Vec<crate::gamepkg::ImageDraw> = Vec::new();
                draws.push(crate::gamepkg::ImageDraw {
                    image: frame_img,
                    rect: dst,
                    linear: linear_filter,
                    shader: None,
                });
                let mut new_overlay_img: Option<u64> = None;
                if stats_visible {
                    let ms_tenths: u32 = ((last_work_us * 10) / 1000) as u32;
                    let fps: u32 = if last_present_dt_us == 0 {
                        0
                    } else {
                        (1_000_000 / last_present_dt_us.max(1)) as u32
                    };
                    let stats = crate::overlay::OverlayStats {
                        frame_ms_tenths: ms_tenths,
                        fps: fps,
                        tick: tick,
                        frame: frame,
                        scale: render_scale,
                        internal_w: iw,
                        internal_h: ih,
                        win_w: ws.width,
                        win_h: ws.height,
                    };
                    crate::overlay::render_overlay_rgba(&stats, &mut overlay_rgba);
                    if let Ok(ov_img) = crate::gamepkg::image_create(
                        crate::overlay::OVERLAY_W as u32,
                        crate::overlay::OVERLAY_H as u32,
                        &overlay_rgba,
                    ) {
                        let ov_scale = if ws.height >= 1080 { 1.5 } else { 1.0 };
                        draws.push(crate::gamepkg::ImageDraw {
                            image: ov_img,
                            rect: [
                                12.0,
                                12.0,
                                (crate::overlay::OVERLAY_W as f32) * ov_scale,
                                (crate::overlay::OVERLAY_H as f32) * ov_scale,
                            ],
                            linear: false,
                            shader: None,
                        });
                        new_overlay_img = Some(ov_img);
                    }
                }
                let _ = crate::gamepkg::present(0x000000ff, &draws);
                if let Some(old) = prev_frame_img {
                    let _ = crate::gamepkg::image_release(old);
                }
                if let Some(old) = prev_overlay_img {
                    let _ = crate::gamepkg::image_release(old);
                }
                prev_frame_img = Some(frame_img);
                prev_overlay_img = new_overlay_img;
                frame = frame.wrapping_add(1);
                if let Ok((after_ns, _)) = crate::gamepkg::monotonic() {
                    last_work_us = after_ns.saturating_sub(loop_start_ns) / 1000;
                    last_present_dt_us = after_ns.saturating_sub(last_present_ns) / 1000;
                    last_present_ns = after_ns;
                }
            }
        }

        let (t_now, _) = match crate::gamepkg::monotonic() {
            Ok(t) => t,
            Err(_) => break,
        };
        if next_tick_ns > t_now {
            let max_wait = t_now.wrapping_add(NS_PER_SEC / 10);
            let deadline = if next_tick_ns < max_wait {
                next_tick_ns
            } else {
                max_wait
            };
            let _ = crate::gamepkg::wait_until(deadline, loop_gen);
        }
    }

    if let Some(old) = prev_frame_img {
        let _ = crate::gamepkg::image_release(old);
    }
    if let Some(old) = prev_overlay_img {
        let _ = crate::gamepkg::image_release(old);
    }
}
