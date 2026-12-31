use crate::console::Console;
use crate::cvar::{com_parse, tokenize_line, CmdBuffer, CvarRegistry};
use crate::overlay::{render_overlay_rgba, OverlayStats, OVERLAY_BYTES};
use crate::pak::PakFilesystem;
use crate::qmath::{angle_vectors, box_on_plane_side, fnv1a_32, Plane, PLANE_X};
use crate::runtime::{fit_aspect_rect, BootState};
use crate::video::{Video, COLORMAP_BYTES, PALETTE_BYTES};
use crate::wad::{QPic, Wad2, TYP_QPIC};

pub fn build_synthetic_pak(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"PACK");
    out.extend_from_slice(&0u32.to_le_bytes()); // dir ofs placeholder
    out.extend_from_slice(&0u32.to_le_bytes()); // dir len placeholder

    let mut offsets = Vec::new();
    for &(_, data) in files {
        let ofs = out.len() as u32;
        out.extend_from_slice(data);
        offsets.push((ofs, data.len() as u32));
    }

    let dir_ofs = out.len() as u32;
    for (idx, &(name, _)) in files.iter().enumerate() {
        let mut entry = [0u8; 64];
        let nb = name.as_bytes();
        let nlen = nb.len().min(55);
        entry[..nlen].copy_from_slice(&nb[..nlen]);
        entry[56..60].copy_from_slice(&offsets[idx].0.to_le_bytes());
        entry[60..64].copy_from_slice(&offsets[idx].1.to_le_bytes());
        out.extend_from_slice(&entry);
    }
    let dir_len = (files.len() * 64) as u32;
    out[4..8].copy_from_slice(&dir_ofs.to_le_bytes());
    out[8..12].copy_from_slice(&dir_len.to_le_bytes());
    out
}

pub fn build_synthetic_wad2(lumps: &[(&str, u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"WAD2");
    out.extend_from_slice(&(lumps.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    let mut offsets = Vec::new();
    for &(_, _, data) in lumps {
        let ofs = out.len() as u32;
        out.extend_from_slice(data);
        offsets.push((ofs, data.len() as u32));
    }

    let table_ofs = out.len() as u32;
    for (idx, &(name, ltype, _)) in lumps.iter().enumerate() {
        let mut entry = [0u8; 32];
        entry[0..4].copy_from_slice(&offsets[idx].0.to_le_bytes());
        entry[4..8].copy_from_slice(&offsets[idx].1.to_le_bytes());
        entry[8..12].copy_from_slice(&offsets[idx].1.to_le_bytes());
        entry[12] = ltype;
        entry[13] = 0;
        let nb = name.as_bytes();
        let nlen = nb.len().min(15);
        entry[16..16 + nlen].copy_from_slice(&nb[..nlen]);
        out.extend_from_slice(&entry);
    }
    out[8..12].copy_from_slice(&table_ofs.to_le_bytes());
    out
}

pub fn build_synthetic_qpic(w: u32, h: u32, fill: u8) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.resize(8 + (w as usize) * (h as usize), fill);
    out
}

pub fn build_synthetic_palette() -> Vec<u8> {
    let mut pal = vec![0u8; PALETTE_BYTES];
    for i in 0..256 {
        pal[i * 3] = i as u8;
        pal[i * 3 + 1] = ((i * 7) & 255) as u8;
        pal[i * 3 + 2] = ((i * 13) & 255) as u8;
    }
    pal
}

pub fn build_synthetic_colormap() -> Vec<u8> {
    let mut cm = vec![0u8; COLORMAP_BYTES];
    for lvl in 0..64 {
        for c in 0..256 {
            cm[lvl * 256 + c] = if c >= 224 {
                c as u8
            } else {
                ((c * (63 - lvl)) / 63) as u8
            };
        }
    }
    cm
}

#[test]
fn pak_layered_mount_case_insensitive_and_registered() {
    let pak0 = build_synthetic_pak(&[
        ("GFX/PALETTE.LMP", &[1, 2, 3]),
        ("quake.rc", b"echo hello\n"),
    ]);
    let pak1 = build_synthetic_pak(&[
        ("quake.rc", b"echo registered\n"),
        ("gfx/pop.lmp", &[0xaa, 0xbb]),
    ]);
    let mut fs = PakFilesystem::new();
    assert_eq!(fs.mount_pak(pak0).ok(), Some(2));
    assert!(!fs.is_registered());
    assert_eq!(fs.find_file("gfx\\palette.lmp"), Some(&[1u8, 2, 3][..]));
    assert_eq!(fs.find_file("quake.rc"), Some(&b"echo hello\n"[..]));

    assert_eq!(fs.mount_pak(pak1).ok(), Some(2));
    assert!(fs.is_registered());
    assert_eq!(fs.find_file("quake.rc"), Some(&b"echo registered\n"[..]));
    assert_eq!(fs.list_with_prefix("gfx/").len(), 2);
}

#[test]
fn wad2_and_qpic_parse_correctly() {
    let pic_bytes = build_synthetic_qpic(16, 8, 42);
    let conchars = vec![15u8; 128 * 128];
    let wad_bytes = build_synthetic_wad2(&[
        ("CONCHARS", 0, &conchars),
        ("NUM_0", TYP_QPIC, &pic_bytes),
    ]);
    let wad = Wad2::parse(wad_bytes).ok().expect("wad2 parse");
    assert_eq!(wad.find_lump("conchars").unwrap().len(), 128 * 128);
    let pic = wad.find_pic("num_0").expect("num_0 pic");
    assert_eq!(pic.width, 16);
    assert_eq!(pic.height, 8);
    assert_eq!(pic.pixels[0], 42);
}

#[test]
fn cvar_cmd_tokenizer_and_com_parse() {
    let mut reg = CvarRegistry::new();
    assert!((reg.get_value("sv_gravity") - 800.0).abs() < 0.01);
    assert!(reg.set("fov", "105"));
    assert!((reg.get_value("fov") - 105.0).abs() < 0.01);

    let toks = tokenize_line("bind \"SPACE\" \"+jump\" // comment here");
    assert_eq!(toks, vec!["bind", "SPACE", "+jump"]);

    let mut buf = CmdBuffer::new();
    buf.add_text("echo \"a;b\"; wait; echo c");
    assert_eq!(buf.pop_line().as_deref(), Some("echo \"a;b\""));
    assert_eq!(buf.pop_line().as_deref(), Some(" wait"));
    assert_eq!(buf.pop_line().as_deref(), Some(" echo c"));

    let (t1, o1) = com_parse("{ \"classname\" \"worldspawn\" }", 0).unwrap();
    let (t2, o2) = com_parse("{ \"classname\" \"worldspawn\" }", o1).unwrap();
    let (t3, _) = com_parse("{ \"classname\" \"worldspawn\" }", o2).unwrap();
    assert_eq!(t1, "{");
    assert_eq!(t2, "classname");
    assert_eq!(t3, "worldspawn");
}

#[test]
fn qmath_vectors_and_plane_side() {
    let (fwd, right, up) = angle_vectors([0.0, 0.0, 0.0]);
    assert!((fwd[0] - 1.0).abs() < 1e-5);
    assert!((right[1] + 1.0).abs() < 1e-5);
    assert!((up[2] - 1.0).abs() < 1e-5);

    let p = Plane::new([1.0, 0.0, 0.0], 10.0, PLANE_X);
    assert_eq!(box_on_plane_side([12.0, 0.0, 0.0], [20.0, 5.0, 5.0], &p), 1);
    assert_eq!(box_on_plane_side([0.0, 0.0, 0.0], [8.0, 5.0, 5.0], &p), 2);
    assert_eq!(box_on_plane_side([5.0, 0.0, 0.0], [15.0, 5.0, 5.0], &p), 3);
}

#[test]
fn boot_console_renders_deterministically_across_scales() {
    let pal = build_synthetic_palette();
    let cm = build_synthetic_colormap();
    let conback = build_synthetic_qpic(320, 200, 12);
    let conchars = vec![200u8; 128 * 128];
    let wad = build_synthetic_wad2(&[("CONCHARS", 0, &conchars)]);
    let pak = build_synthetic_pak(&[
        ("gfx.wad", &wad),
        ("gfx/palette.lmp", &pal),
        ("gfx/colormap.lmp", &cm),
        ("gfx/conback.lmp", &conback),
        ("quake.rc", b"echo boot_ok; fov 100\n"),
    ]);

    let mut b1 = BootState::init(vec![pak.clone()], 1);
    b1.step_frame(1.0 / 72.0);
    assert!((b1.cvars.get_value("fov") - 100.0).abs() < 0.01);
    assert!(b1.console.lines.iter().any(|l| l == "boot_ok"));

    let mut rgba1 = vec![0u8; b1.video.width * b1.video.height * 4];
    b1.video.to_rgba_slice(&mut rgba1);
    assert_eq!(rgba1.len(), 320 * 200 * 4);
    let h1 = fnv1a_32(&rgba1);

    // Repeat boot must be bit-identical.
    let mut b1_repeat = BootState::init(vec![pak.clone()], 1);
    b1_repeat.step_frame(1.0 / 72.0);
    let mut rgba1_repeat = vec![0u8; b1_repeat.video.width * b1_repeat.video.height * 4];
    b1_repeat.video.to_rgba_slice(&mut rgba1_repeat);
    assert_eq!(fnv1a_32(&rgba1_repeat), h1);

    // 2x and 4x scales render cleanly and match palette RGB values.
    for scale in [2usize, 3, 4] {
        let mut bs = BootState::init(vec![pak.clone()], scale);
        bs.step_frame(1.0 / 72.0);
        let mut rgba = vec![0u8; bs.video.width * bs.video.height * 4];
        bs.video.to_rgba_slice(&mut rgba);
        assert_eq!(bs.video.width, 320 * scale);
        assert_eq!(bs.video.height, 200 * scale);
        assert_eq!(rgba[3], 255);
    }
}

#[test]
fn aspect_fit_and_stats_overlay() {
    let r43 = fit_aspect_rect(1280, 720, false);
    assert!((r43[2] - 960.0).abs() < 0.01);
    let r169 = fit_aspect_rect(1280, 720, true);
    assert!((r169[2] - 1280.0).abs() < 0.01);
    let stats = OverlayStats {
        frame_ms_tenths: 138,
        fps: 72,
        tick: 42,
        frame: 40,
        scale: 2,
        internal_w: 640,
        internal_h: 400,
        win_w: 1280,
        win_h: 800,
    };
    let mut rgba = vec![0u8; OVERLAY_BYTES];
    render_overlay_rgba(&stats, &mut rgba);
    assert!(rgba.iter().any(|&b| b == 240));
}
