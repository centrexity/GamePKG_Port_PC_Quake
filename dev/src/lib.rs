#![allow(dead_code, unused_imports)]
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
pub mod overlay {
    include!("../../quake/source/src/overlay.rs");
}
pub mod runtime {
    include!("../../quake/source/src/runtime.rs");
}

#[cfg(test)]
mod dev_tests {
    pub mod milestone1;
}
