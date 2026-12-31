// Milestone 5 tests: WAV parsing (8-bit, 16-bit, cue loop), 3D spatial stereo
// panning, bit-exact SIMD vs scalar mixer equivalence, and GamePKG audio submission.

use crate::dev_tests::milestone1::build_synthetic_pak;
use crate::gamepkg::audio_capture_take;
use crate::pak::PakFilesystem;
use crate::sound::{SoundMixer, WavSample};

pub fn build_synthetic_wav_pcm16(sample_rate: u32, samples: &[i16], cue_loop: Option<u32>) -> Vec<u8> {
    let mut chunks = Vec::new();
    // fmt chunk
    chunks.extend_from_slice(b"fmt ");
    chunks.extend_from_slice(&16u32.to_le_bytes());
    chunks.extend_from_slice(&1u16.to_le_bytes()); // PCM
    chunks.extend_from_slice(&1u16.to_le_bytes()); // mono
    chunks.extend_from_slice(&sample_rate.to_le_bytes());
    chunks.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    chunks.extend_from_slice(&2u16.to_le_bytes());
    chunks.extend_from_slice(&16u16.to_le_bytes());

    if let Some(loop_pt) = cue_loop {
        chunks.extend_from_slice(b"cue ");
        chunks.extend_from_slice(&28u32.to_le_bytes());
        chunks.extend_from_slice(&1u32.to_le_bytes()); // 1 cue point
        chunks.extend_from_slice(&0u32.to_le_bytes()); // dwIdentifier
        chunks.extend_from_slice(&0u32.to_le_bytes()); // dwPosition
        chunks.extend_from_slice(b"data");
        chunks.extend_from_slice(&0u32.to_le_bytes());
        chunks.extend_from_slice(&0u32.to_le_bytes());
        chunks.extend_from_slice(&loop_pt.to_le_bytes()); // dwSampleOffset
    }

    // data chunk
    chunks.extend_from_slice(b"data");
    chunks.extend_from_slice(&((samples.len() * 2) as u32).to_le_bytes());
    for &s in samples {
        chunks.extend_from_slice(&s.to_le_bytes());
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + chunks.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&chunks);
    out
}

fn build_synthetic_wav_pcm8(sample_rate: u32, samples: &[u8]) -> Vec<u8> {
    let mut chunks = Vec::new();
    chunks.extend_from_slice(b"fmt ");
    chunks.extend_from_slice(&16u32.to_le_bytes());
    chunks.extend_from_slice(&1u16.to_le_bytes());
    chunks.extend_from_slice(&1u16.to_le_bytes());
    chunks.extend_from_slice(&sample_rate.to_le_bytes());
    chunks.extend_from_slice(&sample_rate.to_le_bytes());
    chunks.extend_from_slice(&1u16.to_le_bytes());
    chunks.extend_from_slice(&8u16.to_le_bytes());
    chunks.extend_from_slice(b"data");
    chunks.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    chunks.extend_from_slice(samples);
    if samples.len() % 2 == 1 {
        chunks.push(0);
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + chunks.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&chunks);
    out
}

#[test]
fn wav_parser_supports_8bit_16bit_and_quake_cue_loop() {
    let pcm8 = build_synthetic_wav_pcm8(11025, &[128, 255, 0, 192]);
    let w8 = WavSample::parse("weapons/shot.wav", &pcm8).expect("parse 8-bit wav");
    assert_eq!(w8.sample_rate, 11025);
    assert_eq!(w8.samples.len(), 4);
    assert!(w8.samples[0].abs() < 0.01);
    assert!(w8.samples[1] > 0.95);
    assert!(w8.samples[2] < -0.95);
    assert!(w8.loop_start.is_none());

    let pcm16 = build_synthetic_wav_pcm16(22050, &[0, 16384, -16384, 32767], Some(1));
    let w16 = WavSample::parse("ambience/hum.wav", &pcm16).expect("parse 16-bit looped wav");
    assert_eq!(w16.sample_rate, 22050);
    assert_eq!(w16.loop_start, Some(1));
    assert!((w16.samples[1] - 0.5).abs() < 0.001);
    assert!((w16.samples[2] + 0.5).abs() < 0.001);
}

#[test]
fn spatial_stereo_panning_and_simd_vs_scalar_bit_exact_equivalence() {
    // Generate a 11025 Hz sine wave tone and a looped ambient hum.
    let mut tone = Vec::new();
    for i in 0..512 {
        let s = (((i as f32) * 0.25).sin() * 24000.0) as i16;
        tone.push(s);
    }
    let wav_right = build_synthetic_wav_pcm16(11025, &tone, None);
    let wav_loop = build_synthetic_wav_pcm16(22050, &tone[..64], Some(16));

    let pak_bytes = build_synthetic_pak(&[
        ("sound/weapons/shot.wav", &wav_right),
        ("sound/ambience/hum.wav", &wav_loop),
    ]);
    let mut pak = PakFilesystem::new();
    assert!(pak.mount_pak(pak_bytes).is_ok());

    // Build two identical mixers: one runs SIMD, the other runs scalar.
    let mut m_simd = SoundMixer::new();
    let mut m_scalar = SoundMixer::new();
    m_simd.update_listener([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1);
    m_scalar.update_listener([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1);

    let s1_a = m_simd.load_or_find_from_pak("weapons/shot.wav", &pak).expect("load shot");
    let s2_a = m_simd.load_or_find_from_pak("ambience/hum.wav", &pak).expect("load hum");
    let s1_b = m_scalar.load_or_find_from_pak("weapons/shot.wav", &pak).expect("load shot");
    let s2_b = m_scalar.load_or_find_from_pak("ambience/hum.wav", &pak).expect("load hum");

    // Place shot strictly to the right (+X) and hum to the left (-X).
    m_simd.start_sound(s1_a, 2, 1, [200.0, 0.0, 0.0], 0.9, 1.0, false);
    m_simd.start_sound(s2_a, 3, 2, [-250.0, 0.0, 0.0], 0.5, 1.0, true);
    m_scalar.start_sound(s1_b, 2, 1, [200.0, 0.0, 0.0], 0.9, 1.0, false);
    m_scalar.start_sound(s2_b, 3, 2, [-250.0, 0.0, 0.0], 0.5, 1.0, true);

    // Verify 3D stereo panning: channel 0 (at +X, aligned with listener_right) has right_gain > left_gain.
    assert!(m_simd.channels[0].right_gain > 0.5);
    assert!(m_simd.channels[0].left_gain < 0.01);
    assert!(m_simd.channels[1].left_gain > 0.3);
    assert!(m_simd.channels[1].right_gain < 0.01);

    let frames = 800;
    let mut out_simd = vec![0i16; frames * 2];
    let mut out_scalar = vec![0i16; frames * 2];
    m_simd.mix_frames_simd(frames, 0.8, &mut out_simd);
    m_scalar.mix_frames_scalar(frames, 0.8, &mut out_scalar);

    assert_eq!(out_simd, out_scalar, "SIMD mixer must be bit-exact with scalar reference");
    assert!(out_simd.iter().any(|&v| v.abs() > 1000), "mixed audio must contain non-zero signal");

    // Verify GamePKG audio submission respects 1600-frame chunking and delivers stereo PCM16.
    let _ = audio_capture_take();
    let submitted = m_simd.submit_for_dt(1.0 / 30.0, 0.8);
    assert_eq!(submitted, 1600);
    let (captured, submits) = audio_capture_take();
    assert_eq!(submits, 1);
    assert_eq!(captured.len(), 3200);
    // Looped hum channel should still be active after 2400 frames (>64 source samples).
    assert!(m_simd.channels[1].active, "looped cue WAV must keep playing");
}
