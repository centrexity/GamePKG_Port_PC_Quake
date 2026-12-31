#![allow(dead_code, unused_imports)]
pub mod gamepkg;

pub mod overlay {
    include!("../../quake/source/src/overlay.rs");
}

pub mod runtime {
    include!("../../quake/source/src/runtime.rs");
}

#[cfg(test)]
mod scaffold_tests {
    use crate::overlay::{render_overlay_rgba, OverlayStats, OVERLAY_BYTES};
    use crate::runtime::fit_aspect_rect;

    #[test]
    fn aspect_fit_4_3_and_16_9() {
        let r43 = fit_aspect_rect(1280, 720, false);
        assert!((r43[2] - 960.0).abs() < 0.01);
        assert!((r43[3] - 720.0).abs() < 0.01);
        assert!((r43[0] - 160.0).abs() < 0.01);

        let r169 = fit_aspect_rect(1280, 720, true);
        assert!((r169[2] - 1280.0).abs() < 0.01);
        assert!((r169[3] - 720.0).abs() < 0.01);
        assert!(r169[0].abs() < 0.01);
    }

    #[test]
    fn stats_overlay_renders_nonempty_rgba() {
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
}
