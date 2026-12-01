//! A voxel survival game. The simulation is plain deterministic Rust: seeded
//! terrain, a fixed tick, input as bits. `view` draws it.

pub mod art;
mod dev;
pub mod save;
pub mod settings;
pub mod view;
pub mod world;

use std::collections::BTreeMap;

use parry3d::math::Vec3;
use sage_core::{Rng, Simulation, StateHasher, TICK_DT, TickInput};
use world::{Block, Item, NORMALS, Recipe, World, match_recipe};

pub mod bits {
    pub const FWD: u32 = 1;
    pub const BACK: u32 = 1 << 1;
    pub const LEFT: u32 = 1 << 2;
    pub const RIGHT: u32 = 1 << 3;
    pub const JUMP: u32 = 1 << 4;
    pub const SHIFT: u32 = 1 << 5;
    /// Left click: break or attack.
    pub const BREAK: u32 = 1 << 6;
    /// Right click: place a block, or craft from a laid item; with Shift, pick the item up.
    pub const USE: u32 = 1 << 7;
    /// Put one held item on the ground where you look.
    pub const DROP: u32 = 1 << 8;
    pub const NEXT: u32 = 1 << 9;
    pub const PREV: u32 = 1 << 10;
    pub const EAT: u32 = 1 << 11;
    /// Bits 12-31 carry what buttons cannot: a hotbar code (0 none, 1 to 9
    /// a slot, 10 wheel up, 11 wheel down) in 12-15, then the looking done
    /// in the tick (mouse pixels and arrow keys), a signed byte each: x in
    /// 16-23, y in 24-31.
    pub const CODE: u32 = 12;
    pub const LOOK_X: u32 = 16;
    pub const LOOK_Y: u32 = 24;
    pub const WHEEL_UP: u32 = 10;
    pub const WHEEL_DOWN: u32 = 11;
    /// The most looking one tick can hold; more is carried to the next.
    pub const LOOK_MAX: f32 = 127.0;

    pub fn pack(buttons: u32, dx: f32, dy: f32, code: u32) -> u32 {
        let byte = |v: f32| (v.round().clamp(-LOOK_MAX, LOOK_MAX) as i32 as u32) & 0xFF;
        (buttons & 0xFFF) | code << CODE | byte(dx) << LOOK_X | byte(dy) << LOOK_Y
    }

    pub fn look_of(buttons: u32) -> (f32, f32) {
        let byte = |s: u32| f32::from((buttons >> s) as u8 as i8);
        (byte(LOOK_X), byte(LOOK_Y))
    }

    pub fn code_of(buttons: u32) -> u32 {
        (buttons >> CODE) & 0xF
    }
}
use bits::*;

pub fn input_map() -> sage_platform::InputMap {
    use sage_platform::Binding::Mouse;
    use sage_platform::Key as K;
    let mut m = sage_platform::InputMap::default();
    for (k, b) in [
        (K::W, FWD),
        (K::S, BACK),
        (K::A, LEFT),
        (K::D, RIGHT),
        (K::Space, JUMP),
        (K::LShift, SHIFT),
        (K::RShift, SHIFT),
        (K::Z, BREAK),
        (K::X, USE),
        (K::Q, DROP),
        (K::E, NEXT),
        (K::R, PREV),
        (K::F, EAT),
    ] {
        m = m.bind(k, b);
    }
    m.bind_input(Mouse(1), BREAK).bind_input(Mouse(3), USE)
}

pub const DAY: u64 = 60 * 90;
pub const MAX_HP: i32 = 10;
/// How often the game saves by itself (one minute).
pub const AUTOSAVE_TICKS: u64 = 60 * 60;
/// Ticks between blocks placed while right click is held (0.2 s).
pub const PLACE_DELAY: u32 = 11;
/// The most items one spot on the ground holds.
pub const STACK_MAX: u32 = 64;
/// Ticks a furnace takes to smelt one item, and how long it flashes red when
/// its output is blocked.
pub const SMELT_TICKS: u32 = 90;
/// Items one coal or charcoal smelts.
pub const FUEL_SMELTS: u32 = 8;
/// How long a fuel burns once lit.
pub const FUEL_TICKS: u32 = SMELT_TICKS * FUEL_SMELTS;
const FLASH_TICKS: u32 = 24;
/// A blocked furnace tries again after this many ticks.
const RETRY_TICKS: u32 = 30;
/// After a hit you cannot be hurt for this many ticks (one second).
pub const IFRAMES: u64 = 60;
/// Radians of turning per unit of looking (a mouse pixel at sensitivity 1).
const LOOK_RAD: f32 = 0.0025;
const REACH: f32 = 5.0;
const EYE: f32 = 1.6;
const PLAYER_W: f32 = 0.3;
const PLAYER_H: f32 = 1.8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Passive: two stacked spheres.
    Puff,
    /// Passive: one squashy ball.
    Bub,
    /// Hostile: a tall spear-shaped crystal.
    Shard,
    /// Hostile: a spiked star.
    Thorn,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Puff, Kind::Bub, Kind::Shard, Kind::Thorn];
    pub fn hostile(self) -> bool {
        matches!(self, Kind::Shard | Kind::Thorn)
    }
    fn hp(self) -> i32 {
        [4, 4, 8, 5][self as usize]
    }
    fn speed(self) -> f32 {
        [1.2, 1.0, 2.4, 3.4][self as usize]
    }
    fn radius(self) -> f32 {
        [0.5, 0.5, 0.6, 0.6][self as usize]
    }
    fn size(self) -> (f32, f32) {
        [(0.4, 1.3), (0.45, 0.9), (0.4, 1.8), (0.5, 0.9)][self as usize]
    }
    fn damage(self) -> i32 {
        [0, 0, 2, 1][self as usize]
    }
}

#[derive(Clone, Debug)]
pub struct Creature {
    pub kind: Kind,
    pub pos: [f32; 3],
    vel: [f32; 3],
    pub yaw: f32,
    pub hp: i32,
    timer: u32,
    cool: u32,
    flee: u32,
    idle: bool,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub pos: [f32; 3],
    vel: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub hp: i32,
    pub inv: BTreeMap<Item, u32>,
    pub sel: Item,
}

/// The state of a furnace block (a block entity). It works on items lying on
/// the ground: the one on top, coal or charcoal in the cell under it, the
/// result laid in front. A fuel is used up when it is lit and then burns for
/// `FUEL_TICKS`, however many items that smelts; the burn time is kept here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Furnace {
    /// Ticks into the smelt of the current item.
    pub progress: u32,
    /// Ticks the last fuel can still burn for. Counts down only while smelting.
    pub burn: u32,
    /// Ticks until a blocked output is tried again.
    pub retry: u32,
    /// Ticks left of the red flash for a blocked output.
    pub flash: u32,
}

/// What the crosshair is on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Target {
    /// Block cell, the air cell in front of it, and the distance.
    pub block: Option<([i32; 3], [i32; 3], f32)>,
    /// A ground item cell and the distance.
    pub item: Option<([i32; 3], f32)>,
    pub creature: Option<(usize, f32)>,
}

pub struct Game {
    pub seed: u64,
    tick: u64,
    rng: Rng,
    pub world: World,
    pub player: Player,
    pub creatures: Vec<Creature>,
    /// Items lying on the ground: one stack per air cell.
    pub ground: BTreeMap<[i32; 3], (Item, u32)>,
    mining: Option<([i32; 3], u32)>,
    /// Ticks until held right click places another block.
    place_wait: u32,
    /// This right click picked something up, crafted or ate, so holding it
    /// must not go on to place blocks.
    use_blocked: bool,
    /// The tick of the last save, and how often to save by itself.
    autosaved_at: u64,
    pub autosave_every: u64,
    prev: u32,
    hurt_at: u64,
    /// Hits do nothing before this tick.
    pub invuln_until: u64,
    pub message: (String, u64),
    pub kills: u32,
    pub crafted: u32,
    pub tex: view::Textures,
    pub menu: Menu,
    /// The size of the view in UI units; follows the window.
    pub view: [f32; 2],
    /// What can be crafted; reloaded from `assets/recipes.txt` while running.
    pub recipes: Vec<Recipe>,
    /// What a furnace turns an item into; from the same file.
    pub smelting: Vec<(Item, Item)>,
    /// Furnace blocks and how far along each is.
    pub furnaces: BTreeMap<[i32; 3], Furnace>,
    dev: dev::Dev,
    pub settings: settings::Settings,
    pub settings_path: Option<std::path::PathBuf>,
    pub save_path: Option<std::path::PathBuf>,
    /// Mouse movement lost to rounding, carried to the next tick.
    look_rest: std::cell::Cell<[f32; 2]>,
    /// Looking not yet in a tick, for drawing only.
    pending: std::cell::Cell<[f32; 2]>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    Closed,
    Pause,
    Settings,
}

pub fn dir(yaw: f32) -> (f32, f32) {
    (yaw.sin(), yaw.cos())
}

fn cell(p: Vec3) -> [i32; 3] {
    [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
}

/// Where the player starts and wakes: the open ground nearest the origin.
fn spawn_point(world: &World) -> [f32; 3] {
    for r in 0..16i32 {
        for dz in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dz.abs()) != r {
                    continue;
                }
                let p = [
                    dx as f32 + 0.5,
                    world.surface(dx, dz) as f32,
                    dz as f32 + 0.5,
                ];
                if !collides(world, p, PLAYER_W, PLAYER_H) {
                    return p;
                }
            }
        }
    }
    [0.5, world.surface(0, 0) as f32, 0.5]
}

fn collides(w: &World, p: [f32; 3], hw: f32, h: f32) -> bool {
    let e = 0.001;
    for y in p[1].floor() as i32..=(p[1] + h - e).floor() as i32 {
        for z in (p[2] - hw).floor() as i32..=(p[2] + hw - e).floor() as i32 {
            for x in (p[0] - hw).floor() as i32..=(p[0] + hw - e).floor() as i32 {
                if w.solid(x, y, z) {
                    return true;
                }
            }
        }
    }
    false
}

/// Moves a box by `vel` one tick, axis by axis. Returns (on ground, hit a wall).
fn move_body(w: &World, pos: &mut [f32; 3], vel: &mut [f32; 3], hw: f32, h: f32) -> (bool, bool) {
    let (mut ground, mut wall) = (false, false);
    for axis in [0, 2, 1] {
        let old = pos[axis];
        pos[axis] += vel[axis] * TICK_DT;
        if collides(w, *pos, hw, h) {
            if axis == 1 {
                if vel[1] < 0.0 {
                    ground = true;
                    pos[1] = pos[1].floor() + 1.0;
                } else {
                    pos[1] = old;
                }
            } else {
                pos[axis] = old;
                wall = true;
            }
            vel[axis] = 0.0;
        }
    }
    (ground, wall)
}

impl Game {
    pub fn new(seed: u64) -> Result<Game, String> {
        let world = World::generate(seed);
        let mut g = Game {
            seed,
            tick: 0,
            rng: Rng::from_seed(seed),
            player: Player {
                pos: spawn_point(&world),
                vel: [0.0; 3],
                yaw: 0.0,
                pitch: -0.2,
                hp: MAX_HP,
                inv: BTreeMap::new(),
                sel: Item::Log,
            },
            world,
            creatures: vec![],
            ground: BTreeMap::new(),
            mining: None,
            place_wait: 0,
            use_blocked: false,
            autosaved_at: 0,
            autosave_every: AUTOSAVE_TICKS,
            prev: 0,
            hurt_at: 0,
            invuln_until: 0,
            message: (
                "Break a tree (left click), then lay logs on the ground (Q).".into(),
                600,
            ),
            kills: 0,
            crafted: 0,
            tex: view::Textures::load()?,
            menu: Menu::Closed,
            view: view::VIEW,
            recipes: world::parse_recipes(world::DEFAULT_RECIPES)?,
            smelting: world::parse_smelting(world::DEFAULT_RECIPES)?,
            furnaces: BTreeMap::new(),
            dev: dev::Dev::default(),
            settings: settings::Settings::default(),
            settings_path: None,
            save_path: None,
            look_rest: Default::default(),
            pending: Default::default(),
        };
        for i in 0..10 {
            g.spawn(if i % 2 == 0 { Kind::Puff } else { Kind::Bub }, 6.0, 22.0);
        }
        Ok(g)
    }

    /// Ticks of game time; the game starts in the morning.
    pub fn clock(&self) -> u64 {
        self.tick + DAY / 5
    }

    /// 0 (dark) to 1 (noon).
    pub fn daylight(&self) -> f32 {
        let t = (self.clock() % DAY) as f32 / DAY as f32;
        (0.5 + 1.1 * (t * std::f32::consts::TAU).sin()).clamp(0.12, 1.0)
    }

    pub fn is_night(&self) -> bool {
        self.daylight() < 0.4
    }

    pub fn eye(&self) -> Vec3 {
        Vec3::new(
            self.player.pos[0],
            self.player.pos[1] + EYE,
            self.player.pos[2],
        )
    }

    pub fn look(&self) -> Vec3 {
        self.look_at(self.player.yaw, self.player.pitch)
    }

    /// The view direction: the simulation's, turned by the looking the
    /// next tick has not taken yet (so a hard flick shows at once).
    pub fn view_look(&self) -> Vec3 {
        let [px, py] = self.pending.get();
        self.look_at(
            self.player.yaw - px * LOOK_RAD,
            (self.player.pitch - py * LOOK_RAD).clamp(-1.4, 1.4),
        )
    }

    fn look_at(&self, yaw: f32, pitch: f32) -> Vec3 {
        let (sx, cz) = dir(yaw);
        let (sp, cp) = (pitch.sin(), pitch.cos());
        Vec3::new(sx * cp, sp, cz * cp)
    }

    fn say(&mut self, text: &str) {
        self.message = (text.into(), self.tick + 240);
    }

    fn give(&mut self, item: Item, n: u32) {
        *self.player.inv.entry(item).or_insert(0) += n;
    }

    fn take(&mut self, item: Item) -> bool {
        match self.player.inv.get_mut(&item) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        }
    }

    fn count(&self, item: Item) -> u32 {
        self.player.inv.get(&item).copied().unwrap_or(0)
    }

    fn fix_selection(&mut self) {
        if self.count(self.player.sel) == 0 {
            self.cycle(1);
        }
    }

    /// The items you hold, in hotbar order (slot 1 first).
    pub fn owned(&self) -> Vec<Item> {
        Item::ALL
            .into_iter()
            .filter(|i| self.count(*i) > 0)
            .collect()
    }

    fn hotbar(&mut self, code: u32) {
        match code {
            1..=9 => {
                if let Some(it) = self.owned().get(code as usize - 1) {
                    self.player.sel = *it;
                }
            }
            bits::WHEEL_UP => self.cycle(-1),
            bits::WHEEL_DOWN => self.cycle(1),
            _ => {}
        }
    }

    fn cycle(&mut self, d: i32) {
        let all = Item::ALL;
        let at = all.iter().position(|i| *i == self.player.sel).unwrap_or(0) as i32;
        for k in 1..=all.len() as i32 {
            let it = all[(at + d * k).rem_euclid(all.len() as i32) as usize];
            if self.count(it) > 0 {
                self.player.sel = it;
                return;
            }
        }
    }

    /// For screenshots and tests: lays a pickaxe picture on the ground two
    /// blocks ahead and gives a few items.
    pub fn demo_crafting(&mut self) {
        let (x, z) = (self.player.pos[0] as i32, self.player.pos[2] as i32 + 3);
        let y = self.world.surface(x, z);
        for (dx, dz, it) in [
            (-1, 0, Item::Planks),
            (0, 0, Item::Planks),
            (1, 0, Item::Planks),
            (0, 1, Item::Stick),
            (0, 2, Item::Stick),
        ] {
            self.ground.insert([x + dx, y, z + dz], (it, 1));
        }
        for (i, kind) in [Kind::Puff, Kind::Bub, Kind::Shard, Kind::Thorn]
            .into_iter()
            .enumerate()
        {
            let (cx, cz) = (x as f32 - 3.2 + i as f32 * 2.2, z as f32 + 2.5);
            let cy = self.world.surface(cx as i32, cz as i32) as f32;
            self.creatures.push(Creature {
                kind,
                pos: [cx, cy, cz],
                vel: [0.0; 3],
                yaw: 3.1,
                hp: kind.hp(),
                timer: 999,
                cool: 0,
                flee: 0,
                idle: true,
            });
        }
        // A furnace facing the player, with an item on top and a stack in front.
        let fy = self.world.surface(x + 3, z - 1);
        self.world.set_facing(x + 3, fy, z - 1, Block::Furnace, 1);
        self.furnaces.insert([x + 3, fy, z - 1], Furnace::default());
        self.ground
            .insert([x + 3, fy + 1, z - 1], (Item::Cobble, 5));
        self.ground.insert(
            [x + 2, self.world.surface(x + 2, z - 1), z - 1],
            (Item::Stone, 40),
        );
        self.give(Item::Log, 3);
        self.give(Item::Berry, 2);
        self.give(Item::Cobble, 5);
        self.player.pitch = -0.3;
        self.player.yaw = 1.2;
        self.player.pos[2] -= 1.0;
    }

    /// Test helpers.
    pub fn add_creature_for_test(&mut self, kind: Kind, pos: [f32; 3]) {
        self.creatures.push(Creature {
            kind,
            pos,
            vel: [0.0; 3],
            yaw: 0.0,
            hp: kind.hp(),
            timer: 999,
            cool: 0,
            flee: 0,
            idle: true,
        });
    }
    pub fn give_for_test(&mut self, item: Item, n: u32) {
        self.give(item, n);
        self.player.sel = item;
    }
    pub fn set_look_down(&mut self) {
        self.player.pitch = -1.2;
    }

    /// What the player is looking at.
    pub fn target(&self) -> Target {
        let (eye, d) = (self.eye(), self.look());
        let mut t = Target::default();
        let mut prev = cell(eye);
        let mut s = 0.0;
        while s < REACH {
            s += 0.02;
            let c = cell(eye + d * s);
            if c == prev {
                continue;
            }
            if self.world.solid(c[0], c[1], c[2]) {
                t.block = Some((c, prev, s));
                break;
            }
            if t.item.is_none() && self.ground.contains_key(&c) {
                t.item = Some((c, s));
            }
            prev = c;
        }
        let reach = t.block.map_or(REACH, |b| b.2);
        for (i, c) in self.creatures.iter().enumerate() {
            let mid = Vec3::new(c.pos[0], c.pos[1] + c.kind.size().1 / 2.0, c.pos[2]);
            let along = (mid - eye).dot(d);
            if along > 0.0
                && along < reach
                && (mid - (eye + d * along)).length() < c.kind.radius()
                && t.creature.is_none_or(|(_, a)| along < a)
            {
                t.creature = Some((i, along));
            }
        }
        t
    }

    fn spawn(&mut self, kind: Kind, min: f32, max: f32) {
        for _ in 0..8 {
            let a = self.rng.range_f32(0.0, std::f32::consts::TAU);
            let r = self.rng.range_f32(min, max);
            let x = self.player.pos[0] + a.cos() * r;
            let z = self.player.pos[2] + a.sin() * r;
            let y = self.world.surface(x.floor() as i32, z.floor() as i32) as f32;
            if collides(&self.world, [x, y, z], 0.4, 2.0) {
                continue;
            }
            self.creatures.push(Creature {
                kind,
                pos: [x, y, z],
                vel: [0.0; 3],
                yaw: a,
                hp: kind.hp(),
                timer: 0,
                cool: 0,
                flee: 0,
                idle: false,
            });
            return;
        }
    }

    /// Where an item laid at `c` rests: down to the first block under it.
    fn rest(&self, c: [i32; 3]) -> Option<[i32; 3]> {
        (0..4)
            .map(|d| [c[0], c[1] - d, c[2]])
            .find(|p| self.world.solid(p[0], p[1] - 1, p[2]))
            .filter(|p| !self.world.solid(p[0], p[1], p[2]))
    }

    /// Lays the held item on the ground in front of the target block: one
    /// of it, or with `all` as many as fit. Items of a kind stack up to
    /// `STACK_MAX` on one spot.
    pub fn lay(&mut self, all: bool) -> bool {
        let Some((_, prev, _)) = self.target().block else {
            self.say("Look at the ground to lay an item.");
            return false;
        };
        let sel = self.player.sel;
        let Some(at) = self.rest(prev) else {
            self.say("Nothing to rest it on there.");
            return false;
        };
        let room = match self.ground.get(&at) {
            None => STACK_MAX,
            Some((i, n)) if *i == sel => STACK_MAX.saturating_sub(*n),
            Some(_) => 0,
        };
        let n = if all {
            self.count(sel)
        } else {
            1.min(self.count(sel))
        }
        .min(room);
        if n == 0 {
            self.say(if room == 0 {
                "That spot is taken."
            } else {
                "Nothing to lay down."
            });
            return false;
        }
        self.player.inv.entry(sel).and_modify(|c| *c -= n);
        self.ground.entry(at).or_insert((sel, 0)).1 += n;
        self.fix_selection();
        true
    }

    /// Every laid item connected to `c` on the same level (four-way).
    pub fn cluster(&self, c: [i32; 3]) -> Vec<[i32; 3]> {
        let mut seen = vec![c];
        let mut i = 0;
        while i < seen.len() && seen.len() < 25 {
            let p = seen[i];
            i += 1;
            for n in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
                let q = [p[0] + n[0], p[1], p[2] + n[1]];
                if self.ground.contains_key(&q) && !seen.contains(&q) {
                    seen.push(q);
                }
            }
        }
        seen
    }

    /// Crafts from the items laid around `c`: the picture they make is looked
    /// up in the recipes.
    pub fn craft_at(&mut self, c: [i32; 3]) -> bool {
        let cells = self.cluster(c);
        let (x0, x1) = (
            cells.iter().map(|p| p[0]).min().unwrap(),
            cells.iter().map(|p| p[0]).max().unwrap(),
        );
        let (z0, z1) = (
            cells.iter().map(|p| p[2]).min().unwrap(),
            cells.iter().map(|p| p[2]).max().unwrap(),
        );
        let grid: Vec<Vec<Option<Item>>> = (z0..=z1)
            .map(|z| {
                (x0..=x1)
                    .map(|x| {
                        self.ground
                            .get(&[x, c[1], z])
                            .filter(|_| cells.contains(&[x, c[1], z]))
                            .map(|s| s.0)
                    })
                    .collect()
            })
            .collect();
        let Some(r) = match_recipe(&self.recipes, &grid).cloned() else {
            self.say(
                "Those items make nothing. Try another layout, or Shift + right click to pick up.",
            );
            return false;
        };
        // As many times as the stacks allow, like shift-clicking a crafting
        // table's output; the result goes straight to the inventory.
        let times = cells.iter().map(|p| self.ground[p].1).min().unwrap_or(1);
        let total = r.n * times;
        for p in &cells {
            let left = self.ground[p].1 - times;
            if left == 0 {
                self.ground.remove(p);
            } else {
                self.ground.get_mut(p).unwrap().1 = left;
            }
        }
        self.give(r.out, total);
        self.player.sel = r.out;
        self.crafted += times;
        self.say(&format!("Crafted {} x{total}", r.out.name()));
        true
    }

    fn break_block(&mut self, c: [i32; 3]) {
        let b = self.world.get(c[0], c[1], c[2]);
        self.world.set(c[0], c[1], c[2], Block::Air);
        self.furnaces.remove(&c);
        if let Some(it) = b.drop() {
            self.give(it, 1);
        } else if b == Block::Leaves && self.rng.next_f32() < 0.3 {
            self.give(Item::Stick, 1);
        }
        // Anything resting on this block falls with it.
        let up = [c[0], c[1] + 1, c[2]];
        if let Some(s) = self.ground.remove(&up) {
            let at = self.rest(up).unwrap_or(c);
            match self.ground.get_mut(&at) {
                None => {
                    self.ground.insert(at, s);
                }
                Some(g) if g.0 == s.0 && g.1 + s.1 <= STACK_MAX => g.1 += s.1,
                Some(_) => self.give(s.0, s.1),
            }
        }
        if self.player.sel == Item::Log || self.count(self.player.sel) == 0 {
            self.fix_selection();
        }
    }

    fn pick_tier(&self) -> u32 {
        if self.count(Item::StonePick) > 0 {
            2
        } else if self.count(Item::WoodPick) > 0 {
            1
        } else {
            0
        }
    }

    fn hurt_player(&mut self, n: i32) {
        self.player.hp -= n;
        self.hurt_at = self.tick;
        self.invuln_until = self.tick + IFRAMES;
        if self.player.hp <= 0 {
            self.player.pos = spawn_point(&self.world);
            self.player.vel = [0.0; 3];
            self.player.hp = MAX_HP;
            self.creatures.retain(|c| !c.kind.hostile());
            self.say("You were slain. You wake at the start.");
        }
    }

    /// Places the held block in the air cell `prev`, if it is a block, there
    /// is one, the cell is free and the player is not standing in it.
    fn try_place(&mut self, prev: [i32; 3]) -> bool {
        let Some(b) = self.player.sel.block() else {
            return false;
        };
        if self.count(self.player.sel) == 0 {
            return false;
        }
        let body = self.player.pos;
        let inside = (prev[0] as f32 + 1.0 > body[0] - PLAYER_W
            && (prev[0] as f32) < body[0] + PLAYER_W)
            && (prev[2] as f32 + 1.0 > body[2] - PLAYER_W && (prev[2] as f32) < body[2] + PLAYER_W)
            && (prev[1] as f32 + 1.0 > body[1] && (prev[1] as f32) < body[1] + PLAYER_H);
        if self.world.solid(prev[0], prev[1], prev[2]) || inside || self.ground.contains_key(&prev)
        {
            return false;
        }
        let it = self.player.sel;
        self.take(it);
        // A furnace faces you, so its front is the side that comes out toward you.
        let (fx, fz) = dir(self.player.yaw);
        let facing = match (-fx.abs() < -fz.abs(), fx > 0.0, fz > 0.0) {
            (true, _, true) => 3,
            (true, _, false) => 2,
            (false, true, _) => 1,
            (false, false, _) => 0,
        };
        self.world.set_facing(prev[0], prev[1], prev[2], b, facing);
        if b == Block::Furnace {
            self.furnaces.insert(prev, Furnace::default());
        }
        self.fix_selection();
        true
    }

    fn act(&mut self, input: TickInput, pressed: u32) {
        let t = self.target();
        // Attack or mine.
        let near_creature = t.creature.filter(|c| t.block.is_none_or(|b| c.1 < b.2));
        if pressed & BREAK != 0
            && let Some((i, _)) = near_creature
        {
            let dmg = if self.count(Item::StoneSword) > 0 {
                4
            } else if self.count(Item::WoodSword) > 0 {
                3
            } else {
                1
            };
            let c = &mut self.creatures[i];
            c.hp -= dmg;
            c.flee = 120;
            let (dx, dz) = (c.pos[0] - self.player.pos[0], c.pos[2] - self.player.pos[2]);
            let l = (dx * dx + dz * dz).sqrt().max(0.01);
            c.vel = [dx / l * 5.0, 4.0, dz / l * 5.0];
            if c.hp <= 0 {
                let kind = c.kind;
                self.creatures.remove(i);
                self.kills += 1;
                if !kind.hostile() {
                    let n = 1 + (self.rng.next_u64() % 2) as u32;
                    self.give(Item::Berry, n);
                }
                self.say(&format!("Defeated a {kind:?}."));
            }
        } else if input.held(BREAK)
            && near_creature.is_none()
            && let Some((c, _, _)) = t.block
        {
            let b = self.world.get(c[0], c[1], c[2]);
            let tier = self.pick_tier();
            if b.needs_pick() && tier == 0 {
                self.say("That is too hard to break by hand. Craft a pickaxe.");
                self.mining = None;
            } else {
                let need = if b.needs_pick() {
                    b.hardness() / (1 + tier)
                } else {
                    b.hardness()
                };
                let p = match self.mining {
                    Some((m, p)) if m == c => p + 1,
                    _ => 1,
                };
                self.mining = Some((c, p));
                if p >= need {
                    self.mining = None;
                    self.break_block(c);
                }
            }
        } else if !input.held(BREAK) {
            self.mining = None;
        }
        // A click acts at once; holding right click keeps placing blocks, one
        // every `PLACE_DELAY` ticks. The delay only exists while it is held,
        // so clicking quickly places as quickly as you click.
        let mut placed = false;
        if pressed & USE != 0 {
            if let Some((c, _)) = t.item {
                if input.held(SHIFT) {
                    if let Some((it, n)) = self.ground.remove(&c) {
                        self.give(it, n);
                        self.player.sel = it;
                    }
                } else {
                    self.craft_at(c);
                }
                self.use_blocked = true;
            } else if self.player.sel.food().is_some() {
                self.eat();
                self.use_blocked = true;
            } else if let Some((_, prev, _)) = t.block {
                placed = self.try_place(prev);
            }
        } else if input.held(USE)
            && !self.use_blocked
            && self.place_wait == 0
            && t.item.is_none()
            && let Some((_, prev, _)) = t.block
        {
            placed = self.try_place(prev);
        }
        if placed {
            self.place_wait = PLACE_DELAY;
        } else if input.held(USE) {
            self.place_wait = self.place_wait.saturating_sub(1);
        } else {
            (self.place_wait, self.use_blocked) = (0, false);
        }
        if pressed & DROP != 0 {
            self.lay(input.held(SHIFT));
        }
        if pressed & NEXT != 0 {
            self.cycle(1);
        }
        if pressed & PREV != 0 {
            self.cycle(-1);
        }
        if pressed & EAT != 0 {
            self.eat();
        }
    }

    /// Eats the held item if it is food. Instant for now.
    fn eat(&mut self) {
        let sel = self.player.sel;
        let Some(heal) = sel.food() else { return };
        if self.player.hp >= MAX_HP {
            self.say("You are not hurt.");
        } else if self.take(sel) {
            self.player.hp = (self.player.hp + heal).min(MAX_HP);
            self.fix_selection();
        }
    }

    pub fn smelts_to(&self, item: Item) -> Option<Item> {
        self.smelting.iter().find(|s| s.0 == item).map(|s| s.1)
    }

    /// Where a furnace's result goes: the cell in front of it (settling down
    /// onto what is there). `None` when that is blocked: solid, holding
    /// something else, or a full stack.
    fn furnace_output(&self, furnace: [i32; 3], out: Item) -> Option<[i32; 3]> {
        let n = NORMALS[self.world.facing(furnace[0], furnace[1], furnace[2]) as usize];
        let at = self.rest([furnace[0] + n[0], furnace[1] + n[1], furnace[2] + n[2]])?;
        match self.ground.get(&at) {
            None => Some(at),
            Some((i, n)) if *i == out && *n < STACK_MAX => Some(at),
            Some(_) => None,
        }
    }

    /// Furnaces smelt the item on top. With no burn time left a coal or
    /// charcoal from the cell below is lit; it burns for `FUEL_TICKS`, which
    /// is `FUEL_SMELTS` items, and the furnace remembers how much is left even
    /// if the fuel is taken away. At the end of a smelt the result must fit in
    /// front; if it does not the furnace flashes red, waits, and uses up
    /// neither the item nor burn time.
    fn step_furnaces(&mut self) {
        let cells: Vec<[i32; 3]> = self.furnaces.keys().copied().collect();
        for c in cells {
            if self.world.get(c[0], c[1], c[2]) != Block::Furnace {
                self.furnaces.remove(&c);
                continue;
            }
            let (top, below) = ([c[0], c[1] + 1, c[2]], [c[0], c[1] - 1, c[2]]);
            let mut f = self.furnaces[&c];
            f.flash = f.flash.saturating_sub(1);
            let has_fuel = self.ground.get(&below).is_some_and(|s| s.0.is_fuel());
            let job = self
                .ground
                .get(&top)
                .and_then(|s| self.smelts_to(s.0))
                .filter(|_| f.burn > 0 || has_fuel);
            let Some(out) = job else {
                (f.progress, f.retry) = (0, 0);
                self.furnaces.insert(c, f);
                continue;
            };
            if f.progress >= SMELT_TICKS && f.retry > 0 {
                f.retry -= 1;
                self.furnaces.insert(c, f);
                continue;
            }
            if f.progress < SMELT_TICKS {
                if f.burn == 0 {
                    self.take_laid(below);
                    f.burn = FUEL_TICKS;
                }
                f.progress += 1;
                f.burn -= 1;
            }
            if f.progress >= SMELT_TICKS {
                match self.furnace_output(c, out) {
                    Some(at) => {
                        self.take_laid(top);
                        self.ground.entry(at).or_insert((out, 0)).1 += 1;
                        f.progress = 0;
                    }
                    None => (f.flash, f.retry) = (FLASH_TICKS, RETRY_TICKS),
                }
            }
            self.furnaces.insert(c, f);
        }
    }

    /// Uses up one of the laid items at `cell`.
    fn take_laid(&mut self, cell: [i32; 3]) {
        if let Some(s) = self.ground.get_mut(&cell) {
            s.1 -= 1;
            if s.1 == 0 {
                self.ground.remove(&cell);
            }
        }
    }

    fn step_player(&mut self, input: TickInput, (mx, my): (f32, f32)) {
        let p = &mut self.player;
        let turn = |neg: u32, pos: u32| (input.held(pos) as i32 - input.held(neg) as i32) as f32;
        p.yaw -= mx * LOOK_RAD; // yaw grows toward the left (camera right is -x at yaw 0)
        p.pitch -= my * LOOK_RAD;
        p.pitch = p.pitch.clamp(-1.4, 1.4);
        let (f, s) = (turn(BACK, FWD), turn(LEFT, RIGHT));
        let (fx, fz) = dir(p.yaw);
        let (rx, rz) = (-fz, fx);
        let len = (f * f + s * s).sqrt().max(1.0);
        p.vel[0] = (fx * f + rx * s) / len * 4.3;
        p.vel[2] = (fz * f + rz * s) / len * 4.3;
        p.vel[1] = (p.vel[1] - 24.0 * TICK_DT).max(-30.0);
        let (ground, _) = move_body(&self.world, &mut p.pos, &mut p.vel, PLAYER_W, PLAYER_H);
        if ground && input.held(JUMP) {
            p.vel[1] = 8.0;
        }
    }

    fn step_creatures(&mut self) {
        let pp = self.player.pos;
        // While you are in your invincibility frames nobody can hit you, and
        // at most one creature lands a hit per tick, so a crowd takes turns.
        let blocked = self.tick < self.invuln_until;
        let mut hit = 0;
        let tick = self.tick;
        for c in &mut self.creatures {
            let (dx, dz) = (pp[0] - c.pos[0], pp[2] - c.pos[2]);
            let dist = (dx * dx + dz * dz).sqrt();
            c.cool = c.cool.saturating_sub(1);
            c.flee = c.flee.saturating_sub(1);
            c.timer = c.timer.saturating_sub(1);
            let chasing = c.kind.hostile() && dist < 16.0;
            let mut speed = c.kind.speed();
            if chasing {
                c.yaw = dx.atan2(dz);
            } else if c.flee > 0 && !c.kind.hostile() {
                c.yaw = (-dx).atan2(-dz);
                speed *= 2.0;
            } else if c.timer == 0 {
                c.timer = 60 + (self.rng.next_u64() % 120) as u32;
                c.yaw = self.rng.range_f32(0.0, std::f32::consts::TAU);
                c.idle = self.rng.next_f32() < 0.4;
            }
            let idle = c.idle && !chasing && c.flee == 0;
            let (sx, cz) = dir(c.yaw);
            let walk = if idle || (chasing && dist < 0.9) {
                0.0
            } else {
                speed
            };
            c.vel[0] = c.vel[0] * 0.8 + sx * walk * 0.2;
            c.vel[2] = c.vel[2] * 0.8 + cz * walk * 0.2;
            c.vel[1] = (c.vel[1] - 24.0 * TICK_DT).max(-30.0);
            let (hw, h) = c.kind.size();
            let (ground, wall) = move_body(&self.world, &mut c.pos, &mut c.vel, hw, h);
            if ground && (wall || (c.kind == Kind::Bub && tick.is_multiple_of(70))) {
                c.vel[1] = 7.5;
            }
            if c.kind.hostile()
                && dist < 1.3
                && (c.pos[1] - pp[1]).abs() < 1.5
                && c.cool == 0
                && !blocked
                && hit == 0
            {
                c.cool = 50;
                hit = c.kind.damage();
            }
        }
        if hit > 0 {
            self.hurt_player(hit);
        }
    }

    fn population(&mut self) {
        let hostile = self.creatures.iter().filter(|c| c.kind.hostile()).count();
        let calm = self.creatures.len() - hostile;
        if self.tick.is_multiple_of(90) {
            if self.is_night() && hostile < 6 {
                let k = if self.rng.next_bool() {
                    Kind::Shard
                } else {
                    Kind::Thorn
                };
                self.spawn(k, 12.0, 22.0);
            }
            if calm < 8 {
                let k = if self.rng.next_bool() {
                    Kind::Puff
                } else {
                    Kind::Bub
                };
                self.spawn(k, 14.0, 24.0);
            }
        }
        if self.tick.is_multiple_of(120) {
            // Creatures left far behind are forgotten, and so is far terrain
            // nobody changed.
            let p = self.player.pos;
            self.creatures
                .retain(|c| (c.pos[0] - p[0]).hypot(c.pos[2] - p[2]) < 64.0);
            let key = [
                p[0].floor() as i32 >> 4,
                p[1].floor() as i32 >> 4,
                p[2].floor() as i32 >> 4,
            ];
            self.world.forget_far(key, 8);
        }
        if self.tick.is_multiple_of(30) && self.daylight() > 0.7 {
            // Sunlight burns hostile creatures away.
            for c in self.creatures.iter_mut().filter(|c| c.kind.hostile()) {
                c.hp -= 1;
            }
            self.creatures.retain(|c| c.hp > 0);
        }
    }
}

impl Game {
    /// Writes the save file. It goes to a temporary file first and is renamed
    /// over the old save, so a crash while saving cannot leave half a file.
    pub fn save_to_disk(&mut self) -> Result<(), String> {
        let Some(p) = self.save_path.clone() else {
            return Ok(());
        };
        let mut tmp = p.clone().into_os_string();
        tmp.push(".tmp");
        let written = std::fs::write(&tmp, self.save_bytes())
            .and_then(|()| std::fs::rename(&tmp, &p))
            .map_err(|e| format!("Could not save {}: {e}", p.display()));
        match &written {
            Ok(()) => self.say("Game saved."),
            Err(e) => self.say(e),
        }
        self.autosaved_at = self.tick;
        written
    }

    /// Saves now and then while you play, for the crashes nothing can catch
    /// (the process killed, the power cut).
    fn autosave(&mut self) {
        if self.save_path.is_some()
            && self.menu == Menu::Closed
            && self.tick >= self.autosaved_at + self.autosave_every
        {
            let _ = self.save_to_disk();
        }
    }

    pub fn load_from_disk(&mut self) -> Result<(), String> {
        let Some(p) = self.save_path.clone() else {
            return Ok(());
        };
        let bytes = std::fs::read(&p).map_err(|e| e.to_string());
        let old = bytes
            .as_ref()
            .ok()
            .and_then(|b| save::version(b))
            .filter(|v| *v < save::CURRENT);
        let loaded = bytes.and_then(|b| self.load_bytes(&b).map(|()| b));
        self.autosaved_at = self.tick;
        match loaded {
            Ok(b) => {
                // An older save loads as it is; keep the original beside the
                // new one so saving cannot lose it.
                if let Some(v) = old {
                    let mut backup = p.clone().into_os_string();
                    backup.push(format!(".v{v}.bak"));
                    let _ = std::fs::write(backup, b);
                    self.say("Loaded an older save (original kept as a .bak). Saving upgrades it.");
                } else {
                    self.say("Game loaded.");
                }
                Ok(())
            }
            Err(e) => {
                self.say(&format!("Could not load: {e}"));
                Err(e)
            }
        }
    }
}

/// Runs `play` on the game and then saves, however it ended: a normal exit,
/// an error, or a crash (a panic). A crash is passed on after the save, so the
/// exit code still shows it. Only a process that is killed outright (or loses
/// power) skips this; `autosave` covers that.
pub fn run_and_save<T>(game: &mut Game, play: impl FnOnce(&mut Game) -> T) -> T {
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
    let outcome = catch_unwind(AssertUnwindSafe(|| play(game)));
    // A crash can leave the game half way through a tick, so the save itself
    // is guarded too.
    let saved = catch_unwind(AssertUnwindSafe(|| game.save_to_disk()));
    match &saved {
        Ok(Err(e)) => eprintln!("{e}"),
        Err(_) => eprintln!("the game could not be saved after the crash"),
        Ok(Ok(())) if outcome.is_err() => eprintln!("the game crashed; your world was saved"),
        Ok(Ok(())) => {}
    }
    match outcome {
        Ok(v) => v,
        Err(crash) => resume_unwind(crash),
    }
}

impl Simulation for Game {
    fn step(&mut self, input: TickInput) {
        // Mouse movement rides in the high bits; it is not a button.
        let look = bits::look_of(input.buttons);
        self.hotbar(bits::code_of(input.buttons));
        let input = TickInput {
            buttons: input.buttons & 0xFFFF,
        };
        let pressed = input.buttons & !self.prev;
        self.prev = input.buttons;
        self.step_player(input, look);
        self.act(input, pressed);
        self.step_furnaces();
        self.step_creatures();
        self.population();
        if self.tick - self.hurt_at > 400
            && self.tick.is_multiple_of(240)
            && self.player.hp < MAX_HP
        {
            self.player.hp += 1;
        }
        self.tick += 1;
    }
    fn tick(&self) -> u64 {
        self.tick
    }
    fn state_hash(&self) -> u64 {
        let mut h = StateHasher::new();
        h.u64(self.tick).u64(self.rng.clone().next_u64());
        for (k, c) in self.world.changed() {
            k.iter().for_each(|v| {
                h.u32(*v as u32);
            });
            h.bytes(&c.bytes());
        }
        h.u64(self.invuln_until);
        for (c, f) in &self.furnaces {
            for v in [
                c[0] as u32,
                c[1] as u32,
                c[2] as u32,
                f.progress,
                f.burn,
                f.retry,
                f.flash,
            ] {
                h.u32(v);
            }
        }
        let p = &self.player;
        for v in p.pos.iter().chain(&p.vel).chain([&p.yaw, &p.pitch]) {
            h.f32(*v);
        }
        h.u32(p.hp as u32);
        for (i, n) in &p.inv {
            h.u8(*i as u8).u32(*n);
        }
        for c in &self.creatures {
            h.u8(c.kind as u8).u32(c.hp as u32);
            for v in c.pos.iter().chain(&c.vel) {
                h.f32(*v);
            }
        }
        for (c, (i, n)) in &self.ground {
            h.u32(c[0] as u32)
                .u32(c[1] as u32)
                .u32(c[2] as u32)
                .u8(*i as u8)
                .u32(*n);
        }
        h.finish()
    }
}

impl sage_platform::game_window::GameApp for Game {
    fn frame(&self) -> sage_core::host::UiFrame {
        self.draw_list()
    }
    fn images(&self) -> Vec<(u64, sage_assets::Image)> {
        self.tex.assets().map(|(id, i)| (id, i.clone())).collect()
    }
    fn set_viewport(&mut self, pixels: [u32; 2]) {
        self.view = view::view_for(pixels);
    }
    fn on_frame(&mut self) -> bool {
        self.autosave();
        self.dev_frame()
    }
    fn take_images(&mut self) -> Vec<(u64, sage_assets::Image)> {
        self.dev_images()
    }
    fn on_escape(&mut self) -> bool {
        self.menu = if self.menu == Menu::Pause {
            Menu::Closed
        } else {
            Menu::Pause
        };
        true
    }
    fn paused(&self) -> bool {
        self.menu != Menu::Closed
    }
    fn on_pause_key(&mut self, key: sage_platform::Key) -> bool {
        use sage_platform::Key as K;
        match (self.menu, key) {
            (Menu::Pause, K::Q) => return true,
            (Menu::Pause, K::O) => self.menu = Menu::Settings,
            (Menu::Pause, K::S) => drop(self.save_to_disk()),
            (Menu::Pause, K::L) => drop(self.load_from_disk()),
            (Menu::Settings, K::Left | K::A | K::Right | K::D) => {
                self.settings.nudge(matches!(key, K::Right | K::D));
                if let Some(p) = &self.settings_path
                    && let Err(e) = self.settings.save(p)
                {
                    self.say(&e);
                }
            }
            _ => {}
        }
        false
    }
    fn pending_look(&self, dx: f32, dy: f32) {
        // Looking done since the last tick, drawn at once so the view turns
        // with the mouse rather than a tick later.
        let rest = self.look_rest.get();
        let k = self.settings.sensitivity;
        self.pending.set([dx * k + rest[0], dy * k + rest[1]]);
    }
    fn mouse_look(&self) -> bool {
        true
    }
    fn with_pointer(
        &self,
        input: TickInput,
        dx: f32,
        dy: f32,
        wheel: f32,
        keys: &dyn sage_platform::InputSource,
    ) -> TickInput {
        use sage_platform::Key as K;
        let slot = [
            K::_1,
            K::_2,
            K::_3,
            K::_4,
            K::_5,
            K::_6,
            K::_7,
            K::_8,
            K::_9,
        ]
        .iter()
        .position(|k| keys.key(*k))
        .map_or(0, |i| i as u32 + 1);
        let code = match slot {
            0 if wheel > 0.0 => bits::WHEEL_UP,
            0 if wheel < 0.0 => bits::WHEEL_DOWN,
            n => n,
        };
        // Sensitivity is applied here, before the input is recorded. Arrow
        // keys turn at a fixed speed. Whatever does not fit in the tick, or
        // is lost to rounding, is carried to the next one, so a hard flick
        // is never cut short or delayed.
        let arrow = |neg: K, pos: K, rad_per_s: f32| {
            f32::from(i8::from(keys.key(pos)) - i8::from(keys.key(neg))) * rad_per_s * TICK_DT
                / LOOK_RAD
        };
        let rest = self.look_rest.get();
        let (vx, vy) = (
            dx * self.settings.sensitivity + arrow(K::Left, K::Right, 2.2) + rest[0],
            dy * self.settings.sensitivity + arrow(K::Up, K::Down, 1.6) + rest[1],
        );
        let (qx, qy) = (
            vx.round().clamp(-bits::LOOK_MAX, bits::LOOK_MAX),
            vy.round().clamp(-bits::LOOK_MAX, bits::LOOK_MAX),
        );
        self.look_rest.set([vx - qx, vy - qy]);
        TickInput {
            buttons: bits::pack(input.buttons, qx, qy, code),
        }
    }
}
