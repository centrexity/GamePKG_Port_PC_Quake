// Quake (1996, id Tech 2) native-services guest package for GamePKG (`game_main`).
//
// 100% safe, dependency-free Rust port using only GamePKG compatibility-layer
// services. GamePKG injects `mod gamepkg` at build time and invokes `game_main()`.

pub mod bsp;
pub mod console;
pub mod cvar;
pub mod input;
pub mod mdl;
pub mod menu;
pub mod overlay;
pub mod pak;
pub mod physics;
pub mod progs;
pub mod protocol;
pub mod qmath;
pub mod qnet;
pub mod quake;
pub mod render;
pub mod runtime;
pub mod savegame;
pub mod sound;
pub mod spr;
pub mod video;
pub mod wad;
pub mod world;

pub fn game_main() {
    runtime::game_main();
}
