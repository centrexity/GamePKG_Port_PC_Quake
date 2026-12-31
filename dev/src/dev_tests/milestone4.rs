// Milestone 4 tests: keyboard/mouse-look/gamepad input & rebinding, interactive menus,
// and atomic scoped save/load slots via GamePKG save grant.

use crate::console::Console;
use crate::cvar::CvarRegistry;
use crate::dev_tests::milestone1::build_synthetic_pak;
use crate::dev_tests::milestone3::{build_synthetic_bsp_box, build_synthetic_progs};
use crate::gamepkg::{mock_save_reset, Gamepad};
use crate::input::{
    hid_to_quake_key, name_to_quake_key, quake_key_to_name, InputState, GP_RB, GP_SOUTH,
    K_DOWNARROW, K_ENTER, K_ESCAPE, K_MOUSE1, K_SPACE,
};
use crate::menu::{MenuAction, MenuPage, MenuState};
use crate::pak::PakFilesystem;
use crate::progs::{EV_AMMO_SHELLS, EV_ARMORVALUE, EV_CURRENTAMMO, EV_HEALTH, EV_ORIGIN};
use crate::protocol::{STAT_AMMO, STAT_ARMOR, STAT_HEALTH};
use crate::savegame::{load_from_slot, save_to_slot, scan_save_slots};
use crate::video::Video;
use crate::wad::GfxCache;
use crate::world::QuakeWorld;

#[test]
fn input_keyboard_rebinding_mouselook_and_gamepad_merge() {
    let mut input = InputState::new();
    let cvars = CvarRegistry::new();

    // HID scancode mapping checks.
    assert_eq!(hid_to_quake_key(0x1a), Some(b'w'));
    assert_eq!(hid_to_quake_key(0x2c), Some(K_SPACE));
    assert_eq!(hid_to_quake_key(0x29), Some(K_ESCAPE));
    assert_eq!(name_to_quake_key("MOUSE1"), Some(K_MOUSE1));
    assert_eq!(quake_key_to_name(K_SPACE), "SPACE");

    // Hold W + mouse-look delta + fire.
    input.key_event(b'w', true);
    input.key_event(K_MOUSE1, true);
    input.add_mouse_delta(100.0, -50.0);

    let mut ang = [0.0f32, 90.0, 0.0];
    let cmd = input.build_usercmd(1.0 / 60.0, &mut ang, &cvars);
    assert!(cmd.forwardmove > 150.0, "W moves forward");
    assert_ne!(cmd.buttons & 1, 0, "MOUSE1 fires");
    assert!(ang[1] < 90.0, "positive mouse_dx turns right (decreases yaw)");
    assert!(ang[0] < 0.0, "negative mouse_dy pitches up when freelook is enabled");

    // Pitch clamp stays within Quake [-70, 80].
    input.add_mouse_delta(0.0, 50_000.0);
    let _ = input.build_usercmd(1.0 / 60.0, &mut ang, &cvars);
    assert!((ang[0] - 80.0).abs() < 0.01);

    // Gamepad merges non-destructively while keyboard W is still held.
    let pad = Gamepad {
        device: 1,
        timestamp_ns: 100,
        buttons: GP_SOUTH | GP_RB,
        left_x: 24000,
        left_y: 0,
        right_x: -20000,
        right_y: 0,
        left_trigger: 0,
        right_trigger: 40000,
    };
    input.apply_gamepad_snapshot(&pad);
    let mut ang2 = [0.0f32, 90.0, 0.0];
    let cmd2 = input.build_usercmd(0.1, &mut ang2, &cvars);
    assert!(cmd2.forwardmove > 150.0, "keyboard W stays active alongside gamepad");
    assert!(cmd2.sidemove > 50.0, "gamepad left_x strafes right");
    assert_ne!(cmd2.buttons & 2, 0, "gamepad SOUTH jumps");
    assert_eq!(cmd2.impulse, 10, "gamepad RB cycles weapon (impulse 10)");
    assert!(ang2[1] > 90.0, "gamepad negative right_x turns left");

    // Rebinding a key changes its action immediately.
    input.bind_key(b'f', "+jump");
    input.key_event(b'f', true);
    assert!(input.in_jump);
    input.key_event(b'f', false);
    assert!(!input.in_jump);
}

#[test]
fn menu_navigation_live_rebind_and_draw() {
    let mut menu = MenuState::new();
    let mut input = InputState::new();
    let mut cvars = CvarRegistry::new();
    let pak = PakFilesystem::new();
    let mut gfx = GfxCache::new();
    let mut vid = Video::new(1);

    assert!(!menu.is_open());
    menu.toggle();
    assert!(menu.is_open());

    // Navigate Main -> Options (index 2) -> Customize Controls (index 0).
    let _ = menu.handle_key(K_DOWNARROW, &mut input, &mut cvars, 1.0);
    let _ = menu.handle_key(K_DOWNARROW, &mut input, &mut cvars, 1.0);
    let _ = menu.handle_key(K_ENTER, &mut input, &mut cvars, 1.0);
    assert!(matches!(menu.page, MenuPage::OPTIONS));

    let _ = menu.handle_key(K_ENTER, &mut input, &mut cvars, 1.0);
    assert!(matches!(menu.page, MenuPage::KEYS));

    // Rebind item 0 (+attack) to 'x'.
    let _ = menu.handle_key(K_ENTER, &mut input, &mut cvars, 1.0);
    assert!(menu.bind_grab);
    let _ = menu.handle_key(b'x', &mut input, &mut cvars, 1.0);
    assert!(!menu.bind_grab);
    assert_eq!(input.bindings[b'x' as usize], "+attack");

    // Draw menu into framebuffer cleanly.
    menu.draw(&mut vid, &mut gfx, &pak, &input, &cvars, 1.0);

    // Back out to Main -> Single Player -> New Game.
    let _ = menu.handle_key(K_ESCAPE, &mut input, &mut cvars, 1.0);
    let _ = menu.handle_key(K_ESCAPE, &mut input, &mut cvars, 1.0);
    assert!(matches!(menu.page, MenuPage::MAIN));
    let _ = menu.handle_key(K_ENTER, &mut input, &mut cvars, 1.0);
    assert!(matches!(menu.page, MenuPage::SINGLE_PLAYER));
    let act = menu.handle_key(K_ENTER, &mut input, &mut cvars, 1.0);
    assert!(matches!(act, MenuAction::NEW_GAME));
    assert!(!menu.is_open());
}

#[test]
fn scoped_savegame_round_trip_via_gamepkg_save_grant() {
    mock_save_reset(true);

    let bsp = build_synthetic_bsp_box();
    let progs = build_synthetic_progs();
    let pak_bytes = build_synthetic_pak(&[("maps/e1m1.bsp", &bsp), ("progs.dat", &progs)]);
    let mut pak = PakFilesystem::new();
    assert!(pak.mount_pak(pak_bytes).is_ok());

    let mut cvars = CvarRegistry::new();
    cvars.set_value("skill", 2.0);
    let mut con = Console::new();
    let mut world = QuakeWorld::new();
    assert!(world.spawn_server("e1m1", &pak, &cvars, &mut con));

    // Modify player state before saving.
    world.sv_time = 42.5;
    world.cl_time = 42.5;
    world.vm.edicts[1].set_vec3(EV_ORIGIN, [12.0, -34.0, -50.0]);
    world.vm.edicts[1].set_f32(EV_HEALTH, 73.0);
    world.vm.edicts[1].set_f32(EV_ARMORVALUE, 125.0);
    world.vm.edicts[1].set_f32(EV_AMMO_SHELLS, 44.0);
    world.vm.edicts[1].set_f32(EV_CURRENTAMMO, 44.0);
    world.stats[STAT_HEALTH] = 73;

    assert!(save_to_slot(3, &world, &cvars, &mut con));

    let mut menu = MenuState::new();
    scan_save_slots(&mut menu);
    assert!(menu.save_loadable[3]);
    assert!(menu.save_descriptions[3].contains("e1m1"));
    assert!(!menu.save_loadable[4]);

    // Load into a fresh QuakeWorld and verify exact state restoration.
    let mut world2 = QuakeWorld::new();
    let mut cvars2 = CvarRegistry::new();
    assert!(load_from_slot(3, &mut world2, &pak, &mut cvars2, &mut con));

    assert_eq!(world2.map_name, "e1m1");
    assert!((world2.sv_time - 42.5).abs() < 0.05);
    assert!((cvars2.get_value("skill") - 2.0).abs() < 0.01);
    assert_eq!(world2.stats[STAT_HEALTH], 73);
    assert_eq!(world2.stats[STAT_ARMOR], 125);
    assert_eq!(world2.stats[STAT_AMMO], 44);
    let org = world2.vm.edicts[1].get_vec3(EV_ORIGIN);
    assert!((org[0] - 12.0).abs() < 0.1 && (org[1] + 34.0).abs() < 0.1 && (org[2] + 50.0).abs() < 0.1);
}
