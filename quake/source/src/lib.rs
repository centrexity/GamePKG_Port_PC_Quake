// Quake (1996, id Tech 2) native-services guest package for GamePKG (`game_main`).
//
// 100% safe, dependency-free Rust port using only GamePKG compatibility-layer
// services. GamePKG injects `mod gamepkg` at build time and invokes `game_main()`.

pub mod overlay;
pub mod runtime;

pub fn game_main() {
    runtime::game_main();
}
