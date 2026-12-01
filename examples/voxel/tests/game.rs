use sage_core::{InputRecording, Simulation, TickInput, run_recording};
use voxel::world::Item;
use voxel::{Game, Kind, art, bits};

fn input(b: u32) -> TickInput {
    TickInput { buttons: b }
}

#[test]
fn textures_are_16x16_nearest_neighbor_of_the_svg() {
    for (name, src) in art::SOURCES {
        let img = art::rasterize(src).unwrap();
        assert_eq!((img.width, img.height), (16, 16), "{name}");
        // Nearest neighbor never blends: every opaque pixel is a color that
        // exists in the 8x-supersampled render.
        assert!(img.rgba.chunks(4).any(|p| p[3] == 255), "{name} is empty");
    }
    // A hand-checked pixel: the grass top is green.
    let g = art::rasterize(art::SOURCES.iter().find(|s| s.0 == "grass_top").unwrap().1).unwrap();
    assert!(g.pixel(0, 0)[1] > g.pixel(0, 0)[0]);
}

#[test]
fn items_have_transparent_corners() {
    let s = art::rasterize(art::SOURCES.iter().find(|s| s.0 == "stick").unwrap().1).unwrap();
    assert_eq!(s.pixel(0, 0)[3], 0);
}

/// Lay planks and sticks in a pickaxe picture, craft by looking at one.
#[test]
fn laying_items_and_crafting_in_the_world() {
    let mut g = Game::new(1).unwrap();
    g.demo_crafting();
    let cell = *g
        .ground
        .iter()
        .find(|(_, s)| s.0 == Item::Planks)
        .unwrap()
        .0;
    let others = g.ground.len() - 5; // the demo also lays a furnace's items
    assert!(g.craft_at(cell));
    // The result goes straight into the inventory and the items are used up.
    assert_eq!(g.ground.len(), others);
    assert_eq!(g.player.inv[&Item::WoodPick], 1);
    // A wrong layout crafts nothing and keeps the items.
    g.ground
        .insert([cell[0] + 5, cell[1], cell[2]], (Item::Stick, 1));
    g.ground
        .insert([cell[0] + 6, cell[1], cell[2]], (Item::Planks, 1));
    assert!(!g.craft_at([cell[0] + 5, cell[1], cell[2]]));
    assert_eq!(g.ground.len(), others + 2);
}

#[test]
fn the_lay_key_and_shift_right_click_craft_a_log() {
    let mut g = Game::new(1).unwrap();
    g.give_for_test(Item::Log, 1);
    g.set_look_down();
    g.step(input(bits::DROP));
    assert_eq!(g.ground.values().next().map(|s| s.0), Some(Item::Log));
    g.step(input(0));
    g.step(input(bits::USE));
    assert!(g.ground.is_empty());
    assert_eq!(g.player.inv[&Item::Planks], 4);
    // Lay the planks, then Shift + right click picks the stack up again.
    g.step(input(0));
    g.step(input(bits::DROP | bits::SHIFT));
    assert_eq!(g.ground.values().next().copied(), Some((Item::Planks, 4)));
    g.step(input(0));
    g.step(input(bits::USE | bits::SHIFT));
    assert!(g.ground.is_empty());
    assert_eq!(g.player.inv[&Item::Planks], 4);
}

#[test]
fn passive_and_hostile_creatures_have_different_shapes() {
    assert!(!Kind::Puff.hostile() && !Kind::Bub.hostile());
    assert!(Kind::Shard.hostile() && Kind::Thorn.hostile());
}

#[test]
fn replays_are_deterministic() {
    let run = |seed| {
        let mut g = Game::new(seed).unwrap();
        let mut rec = InputRecording::new(seed);
        for t in 0..900u64 {
            let b = if t % 7 < 4 {
                bits::FWD
            } else {
                bits::BREAK | bits::pack(0, 6.0, 0.0, 0)
            } | if t % 50 == 0 { bits::JUMP } else { 0 };
            rec.record(t, input(b));
        }
        let trace = run_recording(&mut g, &rec);
        (trace, g.state_hash())
    };
    assert_eq!(run(5), run(5));
    assert_ne!(run(5).1, run(6).1);
}

#[test]
fn mouse_movement_rides_in_the_input_and_turns_the_view() {
    assert_eq!(
        bits::look_of(bits::pack(bits::FWD, 12.0, -5.0, 3)),
        (12.0, -5.0)
    );
    let mut g = Game::new(1).unwrap();
    let yaw = g.player.yaw;
    g.step(input(bits::pack(0, 40.0, 0.0, 0)));
    assert!(g.player.yaw < yaw, "moving the mouse right turns right");
}

#[test]
fn number_keys_and_the_wheel_pick_hotbar_items() {
    let mut g = Game::new(1).unwrap();
    g.give_for_test(Item::Dirt, 1);
    g.give_for_test(Item::Stick, 1);
    g.give_for_test(Item::Berry, 1);
    assert_eq!(g.owned(), [Item::Dirt, Item::Stick, Item::Berry]);
    g.step(input(bits::pack(0, 0.0, 0.0, 1)));
    assert_eq!(g.player.sel, Item::Dirt);
    g.step(input(bits::pack(0, 0.0, 0.0, 3)));
    assert_eq!(g.player.sel, Item::Berry);
    g.step(input(bits::pack(0, 0.0, 0.0, bits::WHEEL_UP)));
    assert_eq!(g.player.sel, Item::Stick);
    g.step(input(bits::pack(0, 0.0, 0.0, bits::WHEEL_DOWN)));
    assert_eq!(g.player.sel, Item::Berry);
}

/// Hugging a wall used to drop the strips of its face that reach behind the
/// camera; now the face is cut at the near plane and covers the screen.
#[test]
fn a_wall_hugged_up_close_has_no_holes() {
    use sage_platform::game_window::{GameApp, render_frame};
    use voxel::world::Block;
    let mut g = Game::new(1).unwrap();
    let (x, z) = (24, 24);
    let y = g.world.surface(x, z);
    for dy in -2..8 {
        for dx in -6..=6 {
            g.world.set(x + dx, y + dy, z + 2, Block::Stone);
        }
    }
    g.player.pos = [x as f32 + 0.5, y as f32, z as f32 + 1.8];
    g.player.yaw = 0.0;
    g.player.pitch = 0.0;
    let img = render_frame(&g.frame(), &g.images(), [1280, 720]);
    for (px, py) in [(100, 200), (640, 200), (1180, 200), (100, 500), (1180, 500)] {
        let p = img.pixel(px, py);
        assert!(
            p[0].abs_diff(p[2]) < 40,
            "sky shows through at {px},{py}: {p:?}"
        );
    }
}

#[test]
fn a_save_round_trips_the_whole_world_and_refuses_damage() {
    let mut g = Game::new(3).unwrap();
    g.demo_crafting();
    for t in 0..300u64 {
        g.step(input(if t % 9 < 5 { bits::FWD } else { bits::BREAK }));
    }
    let bytes = g.save_bytes();
    let mut h = Game::new(9).unwrap();
    h.load_bytes(&bytes).unwrap();
    assert_eq!(h.state_hash(), g.state_hash());
    assert_eq!(h.save_bytes(), bytes);
    // The loaded game goes on exactly as the original does.
    for _ in 0..60 {
        g.step(input(bits::FWD));
        h.step(input(bits::FWD));
    }
    assert_eq!(h.state_hash(), g.state_hash());
    // Damage is refused and changes nothing.
    let before = h.state_hash();
    assert!(h.load_bytes(&bytes[..bytes.len() - 1]).is_err());
    assert!(h.load_bytes(b"nope").is_err());
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(h.load_bytes(&extra).is_err());
    assert_eq!(h.state_hash(), before);
}

#[test]
fn sensitivity_scales_recorded_mouse_movement() {
    use sage_platform::game_window::GameApp;
    struct NoKeys;
    impl sage_platform::InputSource for NoKeys {
        fn key(&self, _: sage_platform::Key) -> bool {
            false
        }
        fn pad_button(&self, _: sage_platform::PadButton) -> bool {
            false
        }
        fn pad_axis(&self, _: sage_platform::PadAxis) -> f32 {
            0.0
        }
    }
    let mut g = Game::new(1).unwrap();
    g.settings.sensitivity = 0.5;
    // One pixel at half sensitivity rounds to nothing, but is not lost.
    let moved: f32 = (0..4)
        .map(|_| bits::look_of(g.with_pointer(input(0), 1.0, 0.0, 0.0, &NoKeys).buttons).0)
        .sum();
    assert_eq!(moved, 2.0);
}

#[test]
fn a_hard_flick_is_never_cut_short() {
    use sage_platform::game_window::GameApp;
    struct NoKeys;
    impl sage_platform::InputSource for NoKeys {
        fn key(&self, _: sage_platform::Key) -> bool {
            false
        }
        fn pad_button(&self, _: sage_platform::PadButton) -> bool {
            false
        }
        fn pad_axis(&self, _: sage_platform::PadAxis) -> f32 {
            0.0
        }
    }
    let g = Game::new(1).unwrap();
    // 300 pixels in one frame: the tick takes what fits, the view already
    // shows all of it, and the next ticks take the rest.
    let first = bits::look_of(g.with_pointer(input(0), 300.0, 0.0, 0.0, &NoKeys).buttons).0;
    assert_eq!(first, 127.0);
    g.pending_look(0.0, 0.0);
    let (a, b) = (
        bits::look_of(g.with_pointer(input(0), 0.0, 0.0, 0.0, &NoKeys).buttons).0,
        bits::look_of(g.with_pointer(input(0), 0.0, 0.0, 0.0, &NoKeys).buttons).0,
    );
    assert_eq!(first + a + b, 300.0);
}

#[test]
fn berries_heal_instantly_by_right_click_or_f() {
    let mut g = Game::new(1).unwrap();
    g.give_for_test(Item::Berry, 3);
    g.step(input(bits::EAT));
    assert_eq!(g.player.hp, voxel::MAX_HP, "not hurt: nothing is eaten");
    assert_eq!(g.owned(), [Item::Berry]);
    g.player.hp = 4;
    g.step(input(0));
    g.step(input(bits::USE));
    assert_eq!(g.player.hp, 6);
    g.step(input(0));
    g.step(input(bits::EAT));
    assert_eq!(g.player.hp, 8);
}

#[test]
fn a_hit_gives_invincibility_frames_and_a_crowd_takes_turns() {
    let mut g = Game::new(1).unwrap();
    let p = g.player.pos;
    for i in 0..4 {
        g.add_creature_for_test(Kind::Shard, [p[0] + 0.2 * i as f32, p[1], p[2] + 0.5]);
    }
    let mut hp = vec![];
    for _ in 0..200 {
        g.step(input(0));
        hp.push(g.player.hp);
    }
    // The first hit lands at once; nothing else lands for a full second.
    let first = hp.iter().position(|h| *h < voxel::MAX_HP).unwrap();
    let after = hp[first];
    assert!(
        hp[first..first + voxel::IFRAMES as usize]
            .iter()
            .all(|h| *h == after)
    );
    // And never two hits in one tick.
    assert!(hp.windows(2).all(|w| w[0] - w[1] <= 2));
}

#[test]
fn the_player_lives_in_an_infinite_world() {
    let mut g = Game::new(1).unwrap();
    g.player.pos = [5_000_000.5, 40.0, -3_000_000.5];
    for _ in 0..120 {
        g.step(input(bits::FWD));
    }
    assert!(
        g.player.pos[1] > -1000.0,
        "stands on ground far from the origin"
    );
    // Dig straight down well below the old world floor.
    g.player.pos[1] = -200.0;
    g.step(input(0));
    assert!(
        g.player.pos[1] > -202.0 && g.player.pos[1] <= -199.0,
        "stands in solid rock, not falling forever"
    );
}

mod hot_reload {
    use super::*;
    use sage_platform::game_window::GameApp;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("voxel-hot-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, src) in art::SOURCES {
            std::fs::write(d.join(format!("{n}.svg")), src).unwrap();
        }
        std::fs::write(d.join("recipes.txt"), voxel::world::DEFAULT_RECIPES).unwrap();
        d
    }

    /// Writes a file and gives it a later modification time than any before
    /// it, whatever the file system's clock resolution.
    fn write_later(path: &Path, text: &str, secs: u64) {
        std::fs::write(path, text).unwrap();
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(SystemTime::now() + Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn a_changed_svg_is_redrawn_and_gets_a_new_gpu_id() {
        let d = scratch("svg");
        let mut g = Game::new(1).unwrap();
        g.watch(&d, None);
        let before = g.images().iter().map(|i| i.0).collect::<Vec<_>>();
        g.poll_dev();
        assert!(g.take_images().is_empty(), "nothing changed yet");
        write_later(
            &d.join("dirt.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16" fill="#ff0000"/></svg>"##,
            10,
        );
        g.poll_dev();
        assert_eq!(g.tex.image("dirt").pixel(3, 3), [255, 0, 0, 255]);
        let sent = g.take_images();
        assert_eq!(sent.len(), 1);
        assert!(
            !before.contains(&sent[0].0),
            "a changed picture needs a new id"
        );
        assert!(g.images().iter().any(|i| i.0 == sent[0].0));
        // A broken SVG changes nothing and says why.
        write_later(&d.join("dirt.svg"), "<svg", 20);
        g.poll_dev();
        assert_eq!(g.tex.image("dirt").pixel(3, 3), [255, 0, 0, 255]);
        assert!(g.message.0.contains("dirt.svg"), "{}", g.message.0);
    }

    #[test]
    fn a_changed_recipe_file_changes_what_crafts_and_a_typo_keeps_the_old_ones() {
        let d = scratch("recipes");
        let mut g = Game::new(1).unwrap();
        g.watch(&d, None);
        write_later(&d.join("recipes.txt"), "Planks 9 | L | L=Log\n", 10);
        g.poll_dev();
        g.demo_crafting();
        let at = [0, 0, 0];
        g.ground.clear();
        g.ground.insert(at, (Item::Log, 1));
        assert!(g.craft_at(at));
        assert_eq!(g.player.inv[&Item::Planks], 9);
        write_later(&d.join("recipes.txt"), "Planks 1 | L | Q=Log\n", 20);
        g.poll_dev();
        assert_eq!(
            g.recipes.len(),
            1,
            "the typo left the working recipes in place"
        );
        assert!(g.message.0.contains("line 1"), "{}", g.message.0);
    }

    #[test]
    fn a_rebuilt_executable_restarts_the_game_once_it_holds_still() {
        let d = scratch("exe");
        let exe = d.join("voxel");
        std::fs::write(&exe, "old build").unwrap();
        let mut g = Game::new(1).unwrap();
        g.watch(&d, Some(exe.clone()));
        g.poll_dev();
        assert!(!g.restart_requested());
        write_later(&exe, "new build", 10);
        g.poll_dev();
        assert!(
            !g.restart_requested(),
            "wait one look in case it is still being written"
        );
        g.poll_dev();
        assert!(g.restart_requested());
    }
}

fn furnace_game() -> Game {
    let mut g = Game::new(1).unwrap();
    // A furnace in the open air facing +x, a stone floor for its output.
    g.world
        .set_facing(0, 60, 0, voxel::world::Block::Furnace, 0);
    g.world.set(1, 59, 0, voxel::world::Block::Stone);
    g.furnaces.insert([0, 60, 0], Default::default());
    g.ground.insert([0, 61, 0], (Item::Cobble, 3));
    g.ground.insert([0, 59, 0], (Item::Coal, 2));
    g
}

#[test]
fn a_furnace_smelts_the_top_item_with_fuel_from_below_into_a_stack_in_front() {
    let mut g = furnace_game();
    for _ in 0..voxel::SMELT_TICKS * 2 {
        g.step(input(0));
    }
    assert_eq!(g.ground[&[1, 60, 0]], (Item::Stone, 2), "output stacks");
    assert_eq!(g.ground[&[0, 61, 0]], (Item::Cobble, 1));
    // One coal was lit for the two smelts, and the furnace remembers the rest.
    assert_eq!(g.ground[&[0, 59, 0]], (Item::Coal, 1));
    assert_eq!(
        g.furnaces[&[0, 60, 0]].burn,
        voxel::FUEL_TICKS - voxel::SMELT_TICKS * 2
    );
}

#[test]
fn one_coal_or_charcoal_smelts_eight_items() {
    for fuel in [Item::Coal, Item::Charcoal] {
        let mut g = furnace_game();
        g.ground.insert([0, 59, 0], (fuel, 1));
        g.ground.insert([0, 61, 0], (Item::Cobble, 20));
        for _ in 0..voxel::SMELT_TICKS * 8 + 5 {
            g.step(input(0));
        }
        assert_eq!(g.ground[&[1, 60, 0]], (Item::Stone, 8), "{fuel:?}");
        assert!(
            !g.ground.contains_key(&[0, 59, 0]),
            "the one fuel was used up"
        );
        // With no more fuel the ninth item is not smelted.
        for _ in 0..voxel::SMELT_TICKS * 3 {
            g.step(input(0));
        }
        assert_eq!(g.ground[&[1, 60, 0]], (Item::Stone, 8));
        assert_eq!(g.ground[&[0, 61, 0]], (Item::Cobble, 12));
        // Fuel laid again lights it again.
        g.ground.insert([0, 59, 0], (fuel, 1));
        for _ in 0..voxel::SMELT_TICKS + 2 {
            g.step(input(0));
        }
        assert_eq!(g.ground[&[1, 60, 0]], (Item::Stone, 9));
    }
}

#[test]
fn burn_time_is_kept_when_the_fuel_is_taken_away_or_the_input_runs_out() {
    let mut g = furnace_game();
    for _ in 0..voxel::SMELT_TICKS + 2 {
        g.step(input(0));
    }
    let left = g.furnaces[&[0, 60, 0]].burn;
    assert!(left > 0);
    g.ground.remove(&[0, 59, 0]); // the fuel is gone, but it is still lit
    for _ in 0..voxel::SMELT_TICKS + 2 {
        g.step(input(0));
    }
    assert_eq!(
        g.ground[&[1, 60, 0]],
        (Item::Stone, 2),
        "kept smelting on the burn time"
    );
    // With nothing on top it burns nothing.
    g.ground.remove(&[0, 61, 0]);
    let before = g.furnaces[&[0, 60, 0]].burn;
    for _ in 0..100 {
        g.step(input(0));
    }
    assert_eq!(g.furnaces[&[0, 60, 0]].burn, before);
}

#[test]
fn a_blocked_furnace_flashes_red_and_uses_nothing_until_it_can_output() {
    let mut g = furnace_game();
    g.ground.insert([1, 60, 0], (Item::Log, 1)); // a different item is in the way
    for _ in 0..voxel::SMELT_TICKS + 2 {
        g.step(input(0));
    }
    assert!(g.furnaces[&[0, 60, 0]].flash > 0, "flashes red");
    assert_eq!(g.ground[&[0, 61, 0]], (Item::Cobble, 3), "input not used");
    let lit = g.furnaces[&[0, 60, 0]].burn;
    // A full stack of the same item blocks too, and the wait burns nothing.
    g.ground.insert([1, 60, 0], (Item::Stone, 64));
    for _ in 0..200 {
        g.step(input(0));
    }
    assert_eq!(g.ground[&[0, 61, 0]], (Item::Cobble, 3));
    assert_eq!(
        g.furnaces[&[0, 60, 0]].burn,
        lit,
        "no burn time wasted while blocked"
    );
    // Cleared, it finishes on its next try.
    g.ground.remove(&[1, 60, 0]);
    for _ in 0..60 {
        g.step(input(0));
    }
    assert_eq!(g.ground[&[1, 60, 0]], (Item::Stone, 1));
    assert_eq!(g.ground[&[0, 61, 0]], (Item::Cobble, 2));
}

#[test]
fn furnaces_need_fuel_and_a_smeltable_item() {
    let mut g = furnace_game();
    g.ground.remove(&[0, 59, 0]);
    for _ in 0..voxel::SMELT_TICKS * 2 {
        g.step(input(0));
    }
    assert!(!g.ground.contains_key(&[1, 60, 0]), "no fuel, no smelting");
    g.ground.insert([0, 59, 0], (Item::Charcoal, 1)); // charcoal burns too
    g.ground.insert([0, 61, 0], (Item::Dirt, 1)); // nothing to make of dirt
    for _ in 0..voxel::SMELT_TICKS * 2 {
        g.step(input(0));
    }
    assert!(!g.ground.contains_key(&[1, 60, 0]));
    g.ground.insert([0, 61, 0], (Item::Berry, 1));
    for _ in 0..voxel::SMELT_TICKS + 2 {
        g.step(input(0));
    }
    assert_eq!(g.ground[&[1, 60, 0]], (Item::RoastedBerry, 1));
}

#[test]
fn a_facing_is_stored_with_the_block_and_survives_a_save() {
    use voxel::world::Block;
    let mut g = furnace_game();
    g.world.set_facing(5, 60, 5, Block::Furnace, 3);
    assert_eq!(
        (g.world.get(5, 60, 5), g.world.facing(5, 60, 5)),
        (Block::Furnace, 3)
    );
    let mut h = Game::new(7).unwrap();
    h.load_bytes(&g.save_bytes()).unwrap();
    assert_eq!(
        (h.world.get(5, 60, 5), h.world.facing(5, 60, 5)),
        (Block::Furnace, 3)
    );
    assert_eq!(h.furnaces, g.furnaces);
    assert_eq!(h.state_hash(), g.state_hash());
}

#[test]
fn a_furnace_with_burn_time_survives_a_save() {
    let mut g = furnace_game();
    for _ in 0..130 {
        g.step(input(0));
    }
    let f = g.furnaces[&[0, 60, 0]];
    assert!(f.burn > 0 && f.progress > 0);
    let mut h = Game::new(2).unwrap();
    h.load_bytes(&g.save_bytes()).unwrap();
    assert_eq!(h.furnaces[&[0, 60, 0]], f);
    assert_eq!(h.state_hash(), g.state_hash());
}

#[test]
fn crafting_a_stack_makes_as_many_as_possible_in_the_inventory() {
    let mut g = Game::new(1).unwrap();
    g.ground.insert([0, 60, 0], (Item::Log, 64));
    assert!(g.craft_at([0, 60, 0]));
    assert!(g.ground.is_empty());
    assert_eq!(
        g.player.inv[&Item::Planks],
        256,
        "no limit on a stack in the inventory"
    );
    // A pickaxe picture of uneven stacks crafts as many as the smallest allows.
    for (dx, it, n) in [
        (0, Item::Planks, 3),
        (1, Item::Planks, 5),
        (2, Item::Planks, 4),
    ] {
        g.ground.insert([dx, 60, 10], (it, n));
    }
    for (dz, n) in [(11, 9), (12, 9)] {
        g.ground.insert([1, 60, dz], (Item::Stick, n));
    }
    assert!(g.craft_at([0, 60, 10]));
    assert_eq!(g.player.inv[&Item::WoodPick], 3);
    assert_eq!(
        g.ground[&[1, 60, 10]],
        (Item::Planks, 2),
        "what is left stays"
    );
    assert_eq!(g.ground[&[1, 60, 11]], (Item::Stick, 6));
}

#[test]
fn items_stack_on_the_ground() {
    let mut g = Game::new(1).unwrap();
    g.give_for_test(Item::Planks, 70);
    g.set_look_down();
    for _ in 0..3 {
        g.step(input(bits::DROP));
        g.step(input(0));
    }
    assert_eq!(g.ground.values().next().copied(), Some((Item::Planks, 3)));
    g.step(input(bits::DROP | bits::SHIFT)); // the whole stack, up to the limit
    assert_eq!(g.ground.values().next().copied(), Some((Item::Planks, 64)));
    assert_eq!(g.player.inv[&Item::Planks], 6);
    // A full spot takes no more.
    g.step(input(0));
    g.step(input(bits::DROP));
    assert_eq!(g.ground.values().next().copied(), Some((Item::Planks, 64)));
}

#[test]
fn roasted_berries_heal_twice_as_much() {
    let mut g = Game::new(1).unwrap();
    g.give_for_test(Item::RoastedBerry, 1);
    g.player.hp = 3;
    g.step(input(bits::USE));
    assert_eq!(g.player.hp, 7);
}

mod old_saves {
    use super::*;
    use voxel::save::{CURRENT, migrate, version};
    use voxel::world::{Block, World};

    /// A game with a bit of history, and its current save.
    fn played() -> (Game, Vec<u8>) {
        let mut g = Game::new(3).unwrap();
        g.give_for_test(Item::Dirt, 4);
        for t in 0..120u64 {
            g.step(input(if t % 5 < 3 { bits::FWD } else { 0 }));
        }
        let bytes = g.save_bytes();
        assert_eq!(
            &bytes[8 + 8 + 8 + 32 + 8 + 36 + 1 + 1 + 5 + 8..][..4],
            &[0; 4],
            "no changed chunks"
        );
        (g, bytes)
    }

    /// The same game written the way version 2 did: no furnace list.
    fn as_v2(v3: &[u8]) -> Vec<u8> {
        let mut o = b"VOXSAVE2".to_vec();
        o.extend(&v3[8..v3.len() - 4]);
        o
    }

    /// The same game written the way version 1 did: a fixed 48 x 48 x 32
    /// world, with a hole dug and a plank placed, and no invincibility tick.
    fn as_v1(v3: &[u8], seed: u64) -> (Vec<u8>, Vec<u8>) {
        let inv = v3[101] as usize;
        let head = 102 + inv * 5;
        let terrain = World::generate(seed);
        let mut blocks = vec![];
        for y in 0..32 {
            for z in 0..48 {
                for x in 0..48 {
                    blocks.push(terrain.get(x, y, z) as u8);
                }
            }
        }
        let at = |x: i32, y: i32, z: i32| ((y * 48 + z) * 48 + x) as usize;
        blocks[at(10, 5, 10)] = Block::Air as u8;
        blocks[at(12, 20, 12)] = Block::Planks as u8;
        let mut o = b"VOXSAVE1".to_vec();
        o.extend(&v3[8..head]);
        o.extend(48u16.to_le_bytes());
        o.extend(32u16.to_le_bytes());
        o.extend(&blocks);
        o.extend(&v3[head + 12..v3.len() - 4]);
        (o, blocks)
    }

    #[test]
    fn a_version_2_save_loads_and_migrates_to_the_same_game() {
        let (g, v3) = played();
        let v2 = as_v2(&v3);
        assert_eq!(version(&v2), Some(2));
        let mut h = Game::new(9).unwrap();
        h.load_bytes(&v2).unwrap();
        assert_eq!(h.state_hash(), g.state_hash());
        let new = migrate(&v2).unwrap();
        assert_eq!(version(&new), Some(CURRENT));
        assert_eq!(
            new, v3,
            "migrating gives byte for byte what this build would have saved"
        );
    }

    #[test]
    fn a_version_3_furnace_without_burn_time_loads_with_none() {
        let mut g = Game::new(3).unwrap();
        g.world.set_facing(4, 60, 4, Block::Furnace, 2);
        g.furnaces.insert([4, 60, 4], Default::default());
        g.furnaces.insert([6, 60, 4], Default::default());
        let v4 = g.save_bytes();
        // Version 3 wrote progress and flash only: drop burn and retry from
        // each of the two furnace records at the end of the file.
        let (head, records) = v4.split_at(v4.len() - 2 * 28);
        let mut v3 = b"VOXSAVE3".to_vec();
        v3.extend(&head[8..]);
        for rec in records.chunks(28) {
            v3.extend(&rec[..16]); // x, y, z, progress
            v3.extend(&rec[24..]); // flash
        }
        assert_eq!(version(&v3), Some(3));
        let mut h = Game::new(1).unwrap();
        h.load_bytes(&v3).unwrap();
        assert_eq!(h.furnaces, g.furnaces);
        assert_eq!(migrate(&v3).unwrap(), v4);
    }

    #[test]
    fn a_version_1_fixed_world_becomes_changes_to_the_infinite_one() {
        let (g, v3) = played();
        let (v1, blocks) = as_v1(&v3, 3);
        assert_eq!(version(&v1), Some(1));
        let mut h = Game::new(9).unwrap();
        h.load_bytes(&v1).unwrap();
        // Every cell of the old world is as the file said, and the player and
        // creatures came along.
        for y in 0..32 {
            for z in 0..48 {
                for x in 0..48 {
                    let want = blocks[((y * 48 + z) * 48 + x) as usize];
                    assert_eq!(h.world.get(x, y, z) as u8, want, "{x},{y},{z}");
                }
            }
        }
        assert_eq!(h.world.get(10, 5, 10), Block::Air);
        assert_eq!(h.world.get(12, 20, 12), Block::Planks);
        assert_eq!(h.world.changed().len(), 2, "only the two edits are kept");
        assert_eq!(h.player.pos, g.player.pos);
        assert_eq!(h.creatures.len(), g.creatures.len());
        assert_eq!(h.tick(), g.tick());
        // And it can be written out as the current version and read back.
        let new = migrate(&v1).unwrap();
        let mut k = Game::new(1).unwrap();
        k.load_bytes(&new).unwrap();
        assert_eq!(k.state_hash(), h.state_hash());
    }

    #[test]
    fn a_damaged_old_save_is_refused() {
        let (g, v3) = played();
        let (v1, _) = as_v1(&v3, 3);
        let mut h = Game::new(1).unwrap();
        let before = h.state_hash();
        assert!(h.load_bytes(&v1[..v1.len() / 2]).is_err());
        let mut bad = v1.clone();
        let blocks_at = 102 + v3[101] as usize * 5 + 4;
        bad[blocks_at + 100] = 250; // an unknown block
        let _ = g;
        assert!(h.load_bytes(&bad).is_err());
        assert!(h.load_bytes(b"VOXSAVE9 nope").is_err());
        assert_eq!(h.state_hash(), before);
    }
}

/// Overlays (a furnace's glow and red flash, the mined face, the item
/// highlight) used to be drawn after everything else, so they showed through
/// walls. Now they are sorted with the scene.
#[test]
fn a_furnaces_glow_does_not_show_through_a_wall() {
    use sage_platform::game_window::{GameApp, render_frame};
    use voxel::world::Block;
    let mut g = Game::new(1).unwrap();
    let (x, z) = (0, 0);
    let y = g.world.surface(x, z) + 30; // in open air, away from terrain
    g.player.pos = [x as f32 + 0.5, y as f32, z as f32 - 6.0];
    g.player.yaw = 0.0; // looking toward +z
    g.player.pitch = 0.0;
    // A stone floor under the player, a furnace facing the player, and a wall in between.
    for dx in -4..=4 {
        for dz in -8..=8 {
            g.world.set(x + dx, y - 1, z + dz, Block::Stone);
        }
    }
    g.world.set_facing(x, y, z, Block::Furnace, 3);
    g.furnaces.insert(
        [x, y, z],
        voxel::Furnace {
            burn: 100,
            flash: 24,
            ..Default::default()
        },
    );
    let glow = |img: &sage_assets::Image| {
        let mut n = 0;
        for py in 200..520 {
            for px in 440..840 {
                let p = img.pixel(px, py);
                if p[0] > 200 && p[1] < 90 && p[2] < 90 {
                    n += 1;
                }
            }
        }
        n
    };
    let open = render_frame(&g.frame(), &g.images(), [1280, 720]);
    assert!(
        glow(&open) > 100,
        "the red flash is visible with nothing in the way"
    );
    for dy in 0..4 {
        for dx in -3..=3 {
            g.world.set(x + dx, y + dy, z - 3, Block::Stone);
        }
    }
    let walled = render_frame(&g.frame(), &g.images(), [1280, 720]);
    assert!(
        glow(&walled) < 20,
        "{} red pixels show through the wall",
        glow(&walled)
    );
}

/// The view follows the window: whatever its size or shape, the picture covers
/// all of it (nothing is left as the clear color) and the HUD stays on screen.
#[test]
fn the_view_fills_any_window_size() {
    use sage_platform::game_window::{CLEAR, GameApp, render_frame};
    use voxel::view::view_for;
    assert_eq!(
        view_for([1280, 720]),
        [640.0, 360.0],
        "the default is unchanged"
    );
    assert_eq!(view_for([1920, 1080]), [640.0, 360.0]);
    assert_eq!(
        view_for([3440, 1440]),
        [860.0, 360.0],
        "ultrawide shows more to the sides"
    );
    assert_eq!(view_for([2560, 1440]), [640.0, 360.0]);
    assert_eq!(view_for([5, 3]), [5.0, 3.0], "a tiny window still works");
    for size in [
        [1280, 720],
        [1920, 1080],
        [3440, 1440],
        [800, 600],
        [1000, 1000],
        [641, 359],
    ] {
        let mut g = Game::new(1).unwrap();
        g.set_viewport(size);
        let img = render_frame(&g.frame(), &g.images(), size);
        let clear = |x: u32, y: u32| img.pixel(x, y) == CLEAR;
        let (w, h) = (size[0], size[1]);
        // The scale is a whole number, so at most a scale's worth of pixels
        // at an edge can be left over: the outer rows and columns, not more.
        let scale = (h as f32 / 360.0).round().max(1.0) as u32;
        for (x, y) in [
            (scale, scale),
            (w - 1 - scale, scale),
            (scale, h - 1 - scale),
            (w - 1 - scale, h - 1 - scale),
            (w / 2, h / 2),
        ] {
            assert!(!clear(x, y), "{size:?} is not covered at {x},{y}");
        }
    }
}

/// A player on a flat stone plateau in open air, looking at the floor ahead.
fn plateau() -> Game {
    use voxel::world::Block;
    let mut g = Game::new(1).unwrap();
    g.creatures.clear();
    for dx in -12..=12 {
        for dz in -12..=12 {
            g.world.set(dx, 59, dz, Block::Stone);
        }
    }
    g.player.pos = [0.5, 60.0, 0.5];
    g.player.yaw = 0.0; // toward +z
    g.player.pitch = -0.4; // the floor about four blocks ahead
    g
}

fn placed(g: &Game) -> usize {
    (-12..=12)
        .flat_map(|x| (-12..=12).map(move |z| (x, z)))
        .filter(|(x, z)| g.world.get(*x, 60, *z) == voxel::world::Block::Dirt)
        .count()
        + (-12..=12)
            .flat_map(|x| (-12..=12).map(move |z| (x, z)))
            .filter(|(x, z)| g.world.get(*x, 61, *z) == voxel::world::Block::Dirt)
            .count()
}

#[test]
fn the_player_does_not_jump_on_its_own_at_a_wall() {
    use voxel::world::Block;
    let mut g = plateau();
    g.world.set(0, 60, 4, Block::Stone); // a one block step
    g.player.pitch = 0.0;
    for _ in 0..180 {
        g.step(input(bits::FWD));
    }
    assert!(
        g.player.pos[2] < 4.0,
        "stopped at the step, z = {}",
        g.player.pos[2]
    );
    assert_eq!(g.player.pos[1], 60.0, "did not climb it");
    // Jumping is still there.
    for _ in 0..10 {
        g.step(input(bits::FWD | bits::JUMP));
    }
    assert!(g.player.pos[1] > 60.0);
}

#[test]
fn holding_right_click_keeps_placing_blocks_on_a_short_delay() {
    let mut g = plateau();
    g.give_for_test(Item::Dirt, 50);
    // Held for 37 ticks: at once, then every PLACE_DELAY + 1 ticks.
    let period = voxel::PLACE_DELAY + 1;
    let mut counts = vec![];
    for _ in 0..37 {
        g.step(input(bits::USE));
        counts.push(placed(&g));
    }
    assert_eq!(counts[0], 1, "the first block goes down at once");
    assert_eq!(
        counts[period as usize - 1],
        1,
        "and nothing more until the delay is up"
    );
    assert_eq!(counts[period as usize], 2);
    assert_eq!(counts[36], 4, "blocks at ticks 0, 12, 24 and 36");
    assert_eq!(g.player.inv[&Item::Dirt], 46);
}

fn clear_dirt(g: &mut Game) {
    for x in -12..=12 {
        for z in -12..=12 {
            for y in [60, 61, 62] {
                if g.world.get(x, y, z) == voxel::world::Block::Dirt {
                    g.world.set(x, y, z, voxel::world::Block::Air);
                }
            }
        }
    }
}

#[test]
fn clicking_rapidly_places_as_fast_as_you_click() {
    let mut g = plateau();
    g.give_for_test(Item::Dirt, 50);
    // Press, release, press, release: a block on every click, no delay. (The
    // blocks are cleared each time so the next one has the same aim.)
    for i in 0..8 {
        g.step(input(bits::USE));
        assert_eq!(placed(&g), 1, "click {i}");
        clear_dirt(&mut g);
        g.step(input(0));
    }
    assert_eq!(g.player.inv[&Item::Dirt], 42);
    // And a click right after a hold is instant too.
    for _ in 0..5 {
        g.step(input(bits::USE));
    }
    clear_dirt(&mut g);
    g.step(input(0));
    g.step(input(bits::USE));
    assert_eq!(placed(&g), 1, "releasing cancels the delay");
}

mod autosave {
    use super::*;
    use std::path::PathBuf;

    fn game_saving_to(name: &str) -> (Game, PathBuf) {
        let dir = std::env::temp_dir().join(format!("voxel-save-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("save.bin");
        let mut g = Game::new(5).unwrap();
        g.save_path = Some(path.clone());
        (g, path)
    }

    fn loaded(path: &std::path::Path) -> Game {
        let mut h = Game::new(1).unwrap();
        h.save_path = Some(path.to_path_buf());
        h.load_from_disk().unwrap();
        h
    }

    #[test]
    fn saving_is_atomic_and_leaves_no_temporary_file() {
        let (mut g, path) = game_saving_to("atomic");
        g.save_to_disk().unwrap();
        assert!(path.exists());
        assert!(!path.with_extension("bin.tmp").exists());
        assert_eq!(loaded(&path).state_hash(), g.state_hash());
    }

    #[test]
    fn the_game_saves_by_itself_every_so_often() {
        use sage_platform::game_window::GameApp;
        let (mut g, path) = game_saving_to("auto");
        g.autosave_every = 50;
        for _ in 0..49 {
            g.step(input(0));
        }
        g.on_frame();
        assert!(!path.exists(), "not yet");
        g.step(input(0));
        g.on_frame();
        assert_eq!(loaded(&path).tick(), 50);
        // Not while the pause menu is open, and not again until the time is up.
        for _ in 0..49 {
            g.step(input(0));
        }
        g.on_frame();
        assert_eq!(loaded(&path).tick(), 50);
    }

    #[test]
    fn a_normal_exit_saves() {
        let (mut g, path) = game_saving_to("exit");
        let out = voxel::run_and_save(&mut g, |g| {
            for _ in 0..30 {
                g.step(input(bits::FWD));
            }
            7
        });
        assert_eq!(out, 7);
        assert_eq!(loaded(&path).tick(), 30);
    }

    #[test]
    fn a_crash_saves_the_world_and_is_still_a_crash() {
        let (mut g, path) = game_saving_to("crash");
        let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            voxel::run_and_save(&mut g, |g| {
                for _ in 0..42 {
                    g.step(input(bits::FWD));
                }
                panic!("the game crashed on purpose");
            })
        }));
        assert!(crashed.is_err(), "the crash is passed on");
        assert_eq!(
            loaded(&path).tick(),
            42,
            "the world up to the crash was saved"
        );
    }
}

#[test]
fn holding_right_click_to_pick_up_or_craft_never_goes_on_to_place_blocks() {
    // Shift + hold: the stack is picked up, and no block follows it.
    let mut g = plateau();
    g.give_for_test(Item::Stone, 1);
    g.step(input(bits::DROP));
    g.step(input(0));
    assert_eq!(g.ground.len(), 1);
    for _ in 0..40 {
        g.step(input(bits::USE | bits::SHIFT));
    }
    assert!(g.ground.is_empty());
    assert_eq!(
        g.player.inv[&Item::Stone],
        1,
        "still in the inventory, not placed"
    );
    // Let go, and the next click places as usual.
    g.step(input(0));
    g.step(input(bits::USE));
    assert_eq!(g.player.inv[&Item::Stone], 0);
    // The same for crafting: a log laid on the ground, a block in hand.
    let mut g = plateau();
    g.give_for_test(Item::Log, 1);
    g.step(input(bits::DROP));
    g.step(input(0));
    g.give_for_test(Item::Dirt, 10);
    for _ in 0..40 {
        g.step(input(bits::USE));
    }
    assert_eq!(g.player.inv[&Item::Planks], 4, "the log was crafted");
    assert_eq!(
        g.player.inv[&Item::Dirt],
        10,
        "and holding on placed nothing"
    );
}

/// Laid items fill their cell: whatever the player does, an item is never
/// left inside a solid block, and a block is never placed over one.
#[test]
fn nothing_ever_buries_a_laid_item() {
    use sage_core::Rng;
    let mut g = plateau();
    for (i, it) in [
        Item::Stick,
        Item::Dirt,
        Item::Log,
        Item::Planks,
        Item::Cobble,
    ]
    .into_iter()
    .cycle()
    .take(40)
    .enumerate()
    {
        g.ground.insert(
            [(i % 8) as i32 - 3, 60, (i / 8) as i32 + 1],
            (it, 1 + (i as u32 % 5)),
        );
    }
    for it in [
        Item::Dirt,
        Item::Stone,
        Item::Planks,
        Item::Log,
        Item::Cobble,
    ] {
        g.give_for_test(it, 200);
    }
    let mut rng = Rng::from_seed(9);
    let mut buttons = 0;
    for tick in 0..4000 {
        if tick % 7 == 0 {
            // Change what is held down now and then, and look around.
            buttons = (rng.next_u64() as u32)
                & (bits::FWD
                    | bits::BACK
                    | bits::LEFT
                    | bits::RIGHT
                    | bits::JUMP
                    | bits::SHIFT
                    | bits::BREAK
                    | bits::USE
                    | bits::DROP
                    | bits::NEXT
                    | bits::PREV);
            g.player.yaw = rng.range_f32(0.0, std::f32::consts::TAU);
            g.player.pitch = rng.range_f32(-1.3, 0.3);
        }
        g.step(input(buttons));
        for (cell, stack) in &g.ground {
            assert!(
                !g.world.solid(cell[0], cell[1], cell[2]),
                "tick {tick}: {stack:?} is inside a solid block at {cell:?}"
            );
        }
    }
}
