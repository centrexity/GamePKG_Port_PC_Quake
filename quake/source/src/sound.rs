// Authentic Quake WAV loader, 3D spatial stereo mixer, and 48 kHz PCM16
// SIMD mixing pipeline using GamePKG's compile-time `simd_f32x8_*` helpers
// (snd_mem.c, snd_dma.c, snd_mix.c).

use crate::pak::PakFilesystem;
use crate::qmath::{
    ascii_eq_ignore_case, clamp_f32, read_i16_le, read_u16_le, read_u32_le, vec3_dot, vec3_length,
    vec3_sub,
};

pub const MIX_RATE: u32 = 48_000;
pub const MAX_AUDIO_CHUNK_FRAMES: usize = 1600;
pub const MAX_SOUND_CHANNELS: usize = 64;
const NOMINAL_CLIP_DIST: f32 = 1000.0;

pub struct WavSample {
    pub name: String,
    pub sample_rate: u32,
    pub loop_start: Option<usize>,
    pub samples: Vec<f32>,
}

impl WavSample {
    pub fn parse(name: &str, data: &[u8]) -> Option<WavSample> {
        if data.len() < 44 {
            return None;
        }
        if data[0] != b'R' || data[1] != b'I' || data[2] != b'F' || data[3] != b'F' {
            return None;
        }
        if data[8] != b'W' || data[9] != b'A' || data[10] != b'V' || data[11] != b'E' {
            return None;
        }

        let mut pos: usize = 12;
        let mut channels: u16 = 1;
        let mut sample_rate: u32 = 11025;
        let mut bits_per_sample: u16 = 8;
        let mut has_fmt = false;
        let mut loop_start: Option<usize> = None;
        let mut data_start: usize = 0;
        let mut data_len: usize = 0;

        while pos + 8 <= data.len() {
            let tag0 = data[pos];
            let tag1 = data[pos + 1];
            let tag2 = data[pos + 2];
            let tag3 = data[pos + 3];
            let chunk_len = read_u32_le(data, pos + 4)? as usize;
            let body = pos + 8;
            if body + chunk_len > data.len() {
                break;
            }

            if tag0 == b'f' && tag1 == b'm' && tag2 == b't' && tag3 == b' ' {
                if chunk_len >= 16 {
                    let format_tag = read_u16_le(data, body)?;
                    if format_tag != 1 {
                        return None;
                    }
                    channels = read_u16_le(data, body + 2)?;
                    sample_rate = read_u32_le(data, body + 4)?;
                    bits_per_sample = read_u16_le(data, body + 14)?;
                    has_fmt = true;
                }
            } else if tag0 == b'c' && tag1 == b'u' && tag2 == b'e' && tag3 == b' ' {
                // Quake snd_mem.c reads dwSampleOffset at offset +24 in cue chunk.
                if chunk_len >= 28 {
                    let cue_count = read_u32_le(data, body)?;
                    if cue_count > 0 {
                        let sample_ofs = read_u32_le(data, body + 24)? as usize;
                        loop_start = Some(sample_ofs);
                    }
                }
            } else if tag0 == b'd' && tag1 == b'a' && tag2 == b't' && tag3 == b'a' {
                data_start = body;
                data_len = chunk_len;
            }

            let aligned = (chunk_len + 1) & !1;
            pos = body + aligned;
        }

        if !has_fmt || data_len == 0 || sample_rate == 0 || (channels != 1 && channels != 2) {
            return None;
        }
        if bits_per_sample != 8 && bits_per_sample != 16 {
            return None;
        }

        let bytes_per_sample = (bits_per_sample / 8) as usize;
        let frame_bytes = bytes_per_sample * (channels as usize);
        let frame_count = data_len / frame_bytes;
        if frame_count == 0 {
            return None;
        }

        let mut samples: Vec<f32> = Vec::with_capacity(frame_count);
        let mut i: usize = 0;
        while i < frame_count {
            let ofs = data_start + i * frame_bytes;
            let s = if bits_per_sample == 8 {
                if channels == 1 {
                    (((data[ofs] as i32) - 128) as f32) / 128.0
                } else {
                    let l = (((data[ofs] as i32) - 128) as f32) / 128.0;
                    let r = (((data[ofs + 1] as i32) - 128) as f32) / 128.0;
                    (l + r) * 0.5
                }
            } else if channels == 1 {
                (read_i16_le(data, ofs).unwrap_or(0) as f32) / 32768.0
            } else {
                let l = (read_i16_le(data, ofs).unwrap_or(0) as f32) / 32768.0;
                let r = (read_i16_le(data, ofs + 2).unwrap_or(0) as f32) / 32768.0;
                (l + r) * 0.5
            };
            samples.push(s);
            i = i + 1;
        }

        if let Some(ls) = loop_start {
            if ls >= samples.len() {
                loop_start = None;
            }
        }

        Some(WavSample {
            name: String::from(name),
            sample_rate: sample_rate,
            loop_start: loop_start,
            samples: samples,
        })
    }
}

pub struct SoundChannel {
    pub active: bool,
    pub sfx_idx: usize,
    pub ent_idx: usize,
    pub ent_channel: i32,
    pub origin: [f32; 3],
    pub master_vol: f32,
    pub attenuation: f32,
    pub left_gain: f32,
    pub right_gain: f32,
    pub phase: f32,
    pub is_ambient: bool,
}

impl SoundChannel {
    pub fn empty() -> SoundChannel {
        SoundChannel {
            active: false,
            sfx_idx: 0,
            ent_idx: 0,
            ent_channel: 0,
            origin: [0.0, 0.0, 0.0],
            master_vol: 1.0,
            attenuation: 1.0,
            left_gain: 0.0,
            right_gain: 0.0,
            phase: 0.0,
            is_ambient: false,
        }
    }
}

pub struct SoundMixer {
    pub samples: Vec<WavSample>,
    pub channels: Vec<SoundChannel>,
    pub listener_origin: [f32; 3],
    pub listener_right: [f32; 3],
    pub listener_ent: usize,
    pub mix_left: Vec<f32>,
    pub mix_right: Vec<f32>,
    pub pcm_out: Vec<i16>,
    pub sample_accum: f32,
    pub total_frames_mixed: u64,
}

impl SoundMixer {
    pub fn new() -> SoundMixer {
        let mut channels = Vec::with_capacity(MAX_SOUND_CHANNELS);
        let mut i: usize = 0;
        while i < MAX_SOUND_CHANNELS {
            channels.push(SoundChannel::empty());
            i = i + 1;
        }
        let mut mix_left = Vec::new();
        mix_left.resize(MAX_AUDIO_CHUNK_FRAMES, 0.0f32);
        let mut mix_right = Vec::new();
        mix_right.resize(MAX_AUDIO_CHUNK_FRAMES, 0.0f32);
        let mut pcm_out = Vec::new();
        pcm_out.resize(MAX_AUDIO_CHUNK_FRAMES * 2, 0i16);

        SoundMixer {
            samples: Vec::new(),
            channels: channels,
            listener_origin: [0.0, 0.0, 0.0],
            listener_right: [0.0, -1.0, 0.0],
            listener_ent: 1,
            mix_left: mix_left,
            mix_right: mix_right,
            pcm_out: pcm_out,
            sample_accum: 0.0,
            total_frames_mixed: 0,
        }
    }

    pub fn stop_all(&mut self) {
        let mut i: usize = 0;
        while i < self.channels.len() {
            self.channels[i].active = false;
            i = i + 1;
        }
    }

    pub fn register_sample(&mut self, sample: WavSample) -> usize {
        let mut i: usize = 0;
        while i < self.samples.len() {
            if ascii_eq_ignore_case(&self.samples[i].name, &sample.name) {
                return i;
            }
            i = i + 1;
        }
        let idx = self.samples.len();
        self.samples.push(sample);
        idx
    }

    pub fn load_or_find_from_pak(&mut self, name: &str, pak: &PakFilesystem) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.samples.len() {
            if ascii_eq_ignore_case(&self.samples[i].name, name) {
                return Some(i);
            }
            i = i + 1;
        }
        // Quake paths inside PAK are rooted at `sound/<name>`.
        let mut full = String::from("sound/");
        full.push_str(name);
        let bytes = match pak.find_file(&full) {
            Some(b) => b,
            None => match pak.find_file(name) {
                Some(b2) => b2,
                None => return None,
            },
        };
        let wav = WavSample::parse(name, bytes)?;
        Some(self.register_sample(wav))
    }

    pub fn start_sound(
        &mut self,
        sfx_idx: usize,
        ent_idx: usize,
        ent_channel: i32,
        origin: [f32; 3],
        volume: f32,
        attenuation: f32,
        is_ambient: bool,
    ) {
        if sfx_idx >= self.samples.len() {
            return;
        }
        // Pick channel: reuse matching (ent, channel) when channel != 0, else first inactive slot.
        let mut chosen: Option<usize> = None;
        if ent_channel != 0 && ent_idx != 0 {
            let mut i: usize = 0;
            while i < self.channels.len() {
                if self.channels[i].active
                    && self.channels[i].ent_idx == ent_idx
                    && self.channels[i].ent_channel == ent_channel
                {
                    chosen = Some(i);
                    break;
                }
                i = i + 1;
            }
        }
        if chosen.is_none() {
            let mut i: usize = 0;
            while i < self.channels.len() {
                if !self.channels[i].active {
                    chosen = Some(i);
                    break;
                }
                i = i + 1;
            }
        }
        let slot = match chosen {
            Some(idx) => idx,
            None => 0,
        };
        let ch = &mut self.channels[slot];
        ch.active = true;
        ch.sfx_idx = sfx_idx;
        ch.ent_idx = ent_idx;
        ch.ent_channel = ent_channel;
        ch.origin = origin;
        ch.master_vol = clamp_f32(volume, 0.0, 1.0);
        ch.attenuation = if attenuation < 0.0 { 0.0 } else { attenuation };
        ch.phase = 0.0;
        ch.is_ambient = is_ambient;
        self.spatialize_channel(slot);
    }

    pub fn update_listener(&mut self, origin: [f32; 3], right: [f32; 3], listener_ent: usize) {
        self.listener_origin = origin;
        self.listener_right = right;
        self.listener_ent = listener_ent;
        let mut i: usize = 0;
        while i < self.channels.len() {
            if self.channels[i].active {
                self.spatialize_channel(i);
            }
            i = i + 1;
        }
    }

    fn spatialize_channel(&mut self, slot: usize) {
        let ch = &mut self.channels[slot];
        if ch.ent_idx == self.listener_ent || ch.attenuation <= 0.0001 {
            ch.left_gain = ch.master_vol;
            ch.right_gain = ch.master_vol;
            return;
        }
        let delta = vec3_sub(ch.origin, self.listener_origin);
        let dist = vec3_length(delta);
        let dist_mult = ch.attenuation / NOMINAL_CLIP_DIST;
        let scale_dist = 1.0 - dist * dist_mult;
        if scale_dist <= 0.0 {
            ch.left_gain = 0.0;
            ch.right_gain = 0.0;
            return;
        }
        let dot = if dist > 0.001 {
            vec3_dot(self.listener_right, [delta[0] / dist, delta[1] / dist, delta[2] / dist])
        } else {
            0.0
        };
        let rscale = clamp_f32((1.0 + dot) * 0.5 + 0.5 * (1.0 - dot.abs()), 0.0, 1.0);
        let lscale = clamp_f32((1.0 - dot) * 0.5 + 0.5 * (1.0 - dot.abs()), 0.0, 1.0);
        // Authentic Quake pan weighting: right channel louder when dot > 0, left when dot < 0.
        let r_pan = clamp_f32(1.0 + dot, 0.0, 1.0);
        let l_pan = clamp_f32(1.0 - dot, 0.0, 1.0);
        let _ = rscale;
        let _ = lscale;
        ch.left_gain = clamp_f32(ch.master_vol * scale_dist * l_pan, 0.0, 1.0);
        ch.right_gain = clamp_f32(ch.master_vol * scale_dist * r_pan, 0.0, 1.0);
    }

    // Mix `num_frames` stereo frames at 48 kHz using GamePKG's `simd_f32x8_*` helpers.
    pub fn mix_frames_simd(&mut self, num_frames: usize, global_vol: f32, out_stereo: &mut [i16]) {
        let frames = if num_frames > MAX_AUDIO_CHUNK_FRAMES {
            MAX_AUDIO_CHUNK_FRAMES
        } else {
            num_frames
        };
        if out_stereo.len() < frames * 2 {
            return;
        }

        self.mix_left[..frames].fill(0.0);
        self.mix_right[..frames].fill(0.0);

        let mut ci: usize = 0;
        while ci < self.channels.len() {
            if !self.channels[ci].active {
                ci = ci + 1;
                continue;
            }
            let sfx_idx = self.channels[ci].sfx_idx;
            if sfx_idx >= self.samples.len() {
                self.channels[ci].active = false;
                ci = ci + 1;
                continue;
            }
            let sample_rate = self.samples[sfx_idx].sample_rate;
            let sample_len = self.samples[sfx_idx].samples.len();
            let loop_start = self.samples[sfx_idx].loop_start;
            let step_rate = (sample_rate as f32) / (MIX_RATE as f32);
            let lg = self.channels[ci].left_gain;
            let rg = self.channels[ci].right_gain;
            let mut phase = self.channels[ci].phase;
            let mut alive = true;

            if lg <= 0.00001 && rg <= 0.00001 {
                // Silent/out-of-range channel: advance phase without mixing.
                phase = phase + step_rate * (frames as f32);
                if (phase as usize) >= sample_len {
                    match loop_start {
                        Some(ls) => {
                            let loop_len = sample_len - ls;
                            if loop_len == 0 {
                                alive = false;
                            } else {
                                while (phase as usize) >= sample_len {
                                    phase = phase - (loop_len as f32);
                                }
                            }
                        }
                        None => {
                            alive = false;
                        }
                    }
                }
                self.channels[ci].phase = phase;
                if !alive {
                    self.channels[ci].active = false;
                }
                ci = ci + 1;
                continue;
            }

            let lg_v = [lg; 8];
            let rg_v = [rg; 8];

            let mut f: usize = 0;
            while f + 8 <= frames && alive {
                let mut src = [0.0f32; 8];
                let mut lane: usize = 0;
                while lane < 8 {
                    let s_opt = sample_at_phase(
                        &self.samples[sfx_idx].samples,
                        sample_len,
                        loop_start,
                        &mut phase,
                        step_rate,
                    );
                    match s_opt {
                        Some(v) => src[lane] = v,
                        None => {
                            alive = false;
                            break;
                        }
                    }
                    lane = lane + 1;
                }
                let mut acc_l = [0.0f32; 8];
                let mut acc_r = [0.0f32; 8];
                acc_l.copy_from_slice(&self.mix_left[f..f + 8]);
                acc_r.copy_from_slice(&self.mix_right[f..f + 8]);
                let new_l = crate::gamepkg::simd_f32x8_mul_add(src, lg_v, acc_l);
                let new_r = crate::gamepkg::simd_f32x8_mul_add(src, rg_v, acc_r);
                self.mix_left[f..f + 8].copy_from_slice(&new_l);
                self.mix_right[f..f + 8].copy_from_slice(&new_r);
                f = f + 8;
            }

            while f < frames && alive {
                match sample_at_phase(
                    &self.samples[sfx_idx].samples,
                    sample_len,
                    loop_start,
                    &mut phase,
                    step_rate,
                ) {
                    Some(v) => {
                        self.mix_left[f] = self.mix_left[f] + v * lg;
                        self.mix_right[f] = self.mix_right[f] + v * rg;
                    }
                    None => {
                        alive = false;
                    }
                }
                f = f + 1;
            }

            self.channels[ci].phase = phase;
            if !alive {
                self.channels[ci].active = false;
            }
            ci = ci + 1;
        }

        // Apply master volume and convert to interleaved PCM16 using SIMD 8-wide scaling.
        let vol_scale = clamp_f32(global_vol, 0.0, 2.0) * 32767.0;
        let vol_v = [vol_scale; 8];
        let mut f: usize = 0;
        while f + 8 <= frames {
            let mut l_blk = [0.0f32; 8];
            let mut r_blk = [0.0f32; 8];
            l_blk.copy_from_slice(&self.mix_left[f..f + 8]);
            r_blk.copy_from_slice(&self.mix_right[f..f + 8]);
            let sl = crate::gamepkg::simd_f32x8_mul(l_blk, vol_v);
            let sr = crate::gamepkg::simd_f32x8_mul(r_blk, vol_v);
            let mut k: usize = 0;
            while k < 8 {
                let dst = (f + k) * 2;
                out_stereo[dst] = float_to_pcm16(sl[k]);
                out_stereo[dst + 1] = float_to_pcm16(sr[k]);
                k = k + 1;
            }
            f = f + 8;
        }
        while f < frames {
            let dst = f * 2;
            out_stereo[dst] = float_to_pcm16(self.mix_left[f] * vol_scale);
            out_stereo[dst + 1] = float_to_pcm16(self.mix_right[f] * vol_scale);
            f = f + 1;
        }
        self.total_frames_mixed = self.total_frames_mixed + (frames as u64);
    }

    // Pure scalar reference mixer for bit-exact equivalence verification.
    pub fn mix_frames_scalar(&mut self, num_frames: usize, global_vol: f32, out_stereo: &mut [i16]) {
        let frames = if num_frames > MAX_AUDIO_CHUNK_FRAMES {
            MAX_AUDIO_CHUNK_FRAMES
        } else {
            num_frames
        };
        if out_stereo.len() < frames * 2 {
            return;
        }
        self.mix_left[..frames].fill(0.0);
        self.mix_right[..frames].fill(0.0);

        let mut ci: usize = 0;
        while ci < self.channels.len() {
            if !self.channels[ci].active {
                ci = ci + 1;
                continue;
            }
            let sfx_idx = self.channels[ci].sfx_idx;
            if sfx_idx >= self.samples.len() {
                self.channels[ci].active = false;
                ci = ci + 1;
                continue;
            }
            let sample_rate = self.samples[sfx_idx].sample_rate;
            let sample_len = self.samples[sfx_idx].samples.len();
            let loop_start = self.samples[sfx_idx].loop_start;
            let step_rate = (sample_rate as f32) / (MIX_RATE as f32);
            let lg = self.channels[ci].left_gain;
            let rg = self.channels[ci].right_gain;
            let mut phase = self.channels[ci].phase;
            let mut alive = true;

            let mut f: usize = 0;
            while f < frames && alive {
                match sample_at_phase(
                    &self.samples[sfx_idx].samples,
                    sample_len,
                    loop_start,
                    &mut phase,
                    step_rate,
                ) {
                    Some(v) => {
                        self.mix_left[f] = v * lg + self.mix_left[f];
                        self.mix_right[f] = v * rg + self.mix_right[f];
                    }
                    None => {
                        alive = false;
                    }
                }
                f = f + 1;
            }

            self.channels[ci].phase = phase;
            if !alive {
                self.channels[ci].active = false;
            }
            ci = ci + 1;
        }

        let vol_scale = clamp_f32(global_vol, 0.0, 2.0) * 32767.0;
        let mut f: usize = 0;
        while f < frames {
            let dst = f * 2;
            out_stereo[dst] = float_to_pcm16(self.mix_left[f] * vol_scale);
            out_stereo[dst + 1] = float_to_pcm16(self.mix_right[f] * vol_scale);
            f = f + 1;
        }
        self.total_frames_mixed = self.total_frames_mixed + (frames as u64);
    }

    // Mix and submit stereo 48 kHz audio for elapsed frame duration `dt` without heap allocation.
    pub fn submit_for_dt(&mut self, dt: f32, global_vol: f32) -> usize {
        let clamped_dt = clamp_f32(dt, 0.0, 0.1);
        self.sample_accum = self.sample_accum + clamped_dt * (MIX_RATE as f32);
        let mut frames_left = self.sample_accum as usize;
        self.sample_accum = self.sample_accum - (frames_left as f32);
        let mut submitted: usize = 0;
        let mut local_buf = [0i16; MAX_AUDIO_CHUNK_FRAMES * 2];

        while frames_left > 0 {
            let chunk = if frames_left > MAX_AUDIO_CHUNK_FRAMES {
                MAX_AUDIO_CHUNK_FRAMES
            } else {
                frames_left
            };
            let slice_len = chunk * 2;
            self.mix_frames_simd(chunk, global_vol, &mut local_buf[..slice_len]);
            let _ = crate::gamepkg::audio(&local_buf[..slice_len], 2);
            submitted = submitted + chunk;
            frames_left = frames_left - chunk;
        }
        submitted
    }
}

fn sample_at_phase(
    samples: &[f32],
    sample_len: usize,
    loop_start: Option<usize>,
    phase: &mut f32,
    step_rate: f32,
) -> Option<f32> {
    if sample_len == 0 {
        return None;
    }
    let idx0 = *phase as usize;
    if idx0 >= sample_len {
        match loop_start {
            Some(ls) => {
                let loop_len = sample_len - ls;
                if loop_len == 0 {
                    return None;
                }
                while (*phase as usize) >= sample_len {
                    *phase = *phase - (loop_len as f32);
                }
            }
            None => return None,
        }
    }
    let i0 = *phase as usize;
    if i0 >= sample_len {
        return None;
    }
    let frac = *phase - (i0 as f32);
    let i1 = if i0 + 1 < sample_len {
        i0 + 1
    } else {
        match loop_start {
            Some(ls) => ls,
            None => i0,
        }
    };
    let val = samples[i0] + (samples[i1] - samples[i0]) * frac;
    *phase = *phase + step_rate;
    Some(val)
}

fn float_to_pcm16(v: f32) -> i16 {
    if v >= 32767.0 {
        32767
    } else if v <= -32767.0 {
        -32767
    } else {
        v as i16
    }
}
