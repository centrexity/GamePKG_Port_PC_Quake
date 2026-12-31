#![allow(dead_code, unused_imports, non_camel_case_types)]
pub mod gamepkg;

pub mod qmath {
    include!("../../quake/source/src/qmath.rs");
}
pub mod pak {
    include!("../../quake/source/src/pak.rs");
}
pub mod wad {
    include!("../../quake/source/src/wad.rs");
}
pub mod cvar {
    include!("../../quake/source/src/cvar.rs");
}
pub mod console {
    include!("../../quake/source/src/console.rs");
}
pub mod video {
    include!("../../quake/source/src/video.rs");
}
pub mod bsp {
    include!("../../quake/source/src/bsp.rs");
}
pub mod mdl {
    include!("../../quake/source/src/mdl.rs");
}
pub mod spr {
    include!("../../quake/source/src/spr.rs");
}
pub mod render {
    include!("../../quake/source/src/render.rs");
}
pub mod progs {
    include!("../../quake/source/src/progs.rs");
}
pub mod physics {
    include!("../../quake/source/src/physics.rs");
}
pub mod protocol {
    include!("../../quake/source/src/protocol.rs");
}
pub mod world {
    include!("../../quake/source/src/world.rs");
}
pub mod input {
    include!("../../quake/source/src/input.rs");
}
pub mod menu {
    include!("../../quake/source/src/menu.rs");
}
pub mod savegame {
    include!("../../quake/source/src/savegame.rs");
}
pub mod sound {
    include!("../../quake/source/src/sound.rs");
}
pub mod qnet {
    include!("../../quake/source/src/qnet.rs");
}
pub mod quake {
    include!("../../quake/source/src/quake.rs");
}
pub mod overlay {
    include!("../../quake/source/src/overlay.rs");
}
pub mod runtime {
    include!("../../quake/source/src/runtime.rs");
}

#[cfg(test)]
mod dev_tests {
    pub mod milestone1;
    pub mod milestone2;
    pub mod milestone3;
    pub mod milestone4;
    pub mod milestone5;
    pub mod milestone6;
    pub mod milestone7_exact_opt;
    pub mod milestone8_gameplay_fidelity;
    pub mod milestone9_shareware_accuracy;
}
