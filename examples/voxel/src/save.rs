//! The save file: one binary file holding the whole world.
//!
//! Little endian. `VOXSAVE4`, then seed u64, tick u64, rng state 4 x u64,
//! kills u32, crafted u32; the player (pos 3 x f32, vel 3 x f32, yaw f32,
//! pitch f32, hp i32, selected item u8, item count u8, then item u8 and count
//! u32 each); invincibility end tick u64; the changed chunks (count u32; x, y,
//! z i32, then one byte 0 and a block byte for a chunk of one block, or 1 and
//! 4096 block bytes; chunks nobody changed are made again from the seed);
//! creatures (count u32; kind u8, pos 3 x f32, vel 3 x f32, yaw f32, hp i32,
//! timer u32, cooldown u32, flee u32, idle u8); laid items (count u32; x, y, z
//! i32, item u8, count u32); furnaces (count u32; x, y, z i32, progress u32,
//! burn u32, retry u32, flash u32). Loading checks every length and id and refuses a file with
//! bytes left over.
//!
//! Older files are still read, so a game saved by an earlier build loads, and
//! `migrate` (the `voxel migrate` command) rewrites them as version 4:
//! - `VOXSAVE1`: a fixed 48 x 48 x 32 world. After the inventory come W u16, H
//!   u16 and W*W*H block bytes (index (y*W + z)*W + x) in place of the
//!   invincibility tick and chunks; there are no furnaces. Only cells that
//!   differ from what the seed makes become changed chunks.
//! - `VOXSAVE2`: the furnace list is missing.
//! - `VOXSAVE3`: a furnace is progress and flash only (no burn time or retry).

use sage_core::Rng;

use crate::world::{Block, Chunk, Item, World, valid_byte};
use crate::{Creature, Game, Kind};

const MAGICS: [&[u8; 8]; 4] = [b"VOXSAVE1", b"VOXSAVE2", b"VOXSAVE3", b"VOXSAVE4"];
/// The version this build writes.
pub const CURRENT: u32 = 4;
/// The size of the world in version 1 files.
const V1_W: i32 = 48;
const V1_H: i32 = 32;

/// The version of a save file (1 to `CURRENT`), or `None` if it is not one.
pub fn version(bytes: &[u8]) -> Option<u32> {
    MAGICS
        .iter()
        .position(|m| bytes.starts_with(*m))
        .map(|i| i as u32 + 1)
}

/// A save file of any known version, rewritten as the current version.
pub fn migrate(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut g = Game::new(0)?;
    g.load_bytes(bytes)?;
    Ok(g.save_bytes())
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        if self.0.len() < n {
            return Err("the save file is cut short".into());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn f3(&mut self) -> Result<[f32; 3], String> {
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }
    fn item(&mut self) -> Result<Item, String> {
        let i = self.u8()?;
        Item::ALL
            .get(i as usize)
            .copied()
            .ok_or(format!("unknown item {i}"))
    }
}

fn put_f3(out: &mut Vec<u8>, v: [f32; 3]) {
    v.iter().for_each(|f| out.extend(f.to_bits().to_le_bytes()));
}

/// The changed chunks of a version 2 or 3 file.
fn read_chunks(r: &mut Reader, seed: u64) -> Result<World, String> {
    let mut changed = vec![];
    for _ in 0..r.u32()? {
        let key = [r.i32()?, r.i32()?, r.i32()?];
        let chunk = match r.u8()? {
            0 => {
                let b = r.u8()?;
                if !valid_byte(b) {
                    return Err("a saved chunk has an unknown block".into());
                }
                Chunk::from_byte(b)
            }
            1 => Chunk::checked(r.take(4096)?.to_vec())?,
            t => return Err(format!("unknown chunk kind {t}")),
        };
        changed.push((key, chunk));
    }
    Ok(World::from_changed(seed, changed))
}

/// The fixed world of a version 1 file as an infinite one: the seed makes
/// the terrain again, and every cell the file says otherwise becomes a change.
fn read_v1_world(r: &mut Reader, seed: u64) -> Result<World, String> {
    if (i32::from(r.u16()?), i32::from(r.u16()?)) != (V1_W, V1_H) {
        return Err("the saved world is a different size".into());
    }
    let blocks = r.take((V1_W * V1_W * V1_H) as usize)?;
    if blocks.iter().any(|b| !valid_byte(*b)) {
        return Err("the saved world has an unknown block".into());
    }
    let mut world = World::generate(seed);
    for y in 0..V1_H {
        for z in 0..V1_W {
            for x in 0..V1_W {
                let saved = Block::from_u8(blocks[((y * V1_W + z) * V1_W + x) as usize]);
                if world.get(x, y, z) != saved {
                    world.set(x, y, z, saved);
                }
            }
        }
    }
    Ok(world)
}

impl Game {
    pub fn save_bytes(&self) -> Vec<u8> {
        let mut o = MAGICS[CURRENT as usize - 1].to_vec();
        o.extend(self.seed.to_le_bytes());
        o.extend(self.tick.to_le_bytes());
        self.rng
            .state()
            .iter()
            .for_each(|w| o.extend(w.to_le_bytes()));
        o.extend(self.kills.to_le_bytes());
        o.extend(self.crafted.to_le_bytes());
        let p = &self.player;
        put_f3(&mut o, p.pos);
        put_f3(&mut o, p.vel);
        o.extend(p.yaw.to_bits().to_le_bytes());
        o.extend(p.pitch.to_bits().to_le_bytes());
        o.extend(p.hp.to_le_bytes());
        o.push(p.sel as u8);
        o.push(p.inv.len() as u8);
        for (i, n) in &p.inv {
            o.push(*i as u8);
            o.extend(n.to_le_bytes());
        }
        o.extend(self.invuln_until.to_le_bytes());
        let changed = self.world.changed();
        o.extend((changed.len() as u32).to_le_bytes());
        for (k, c) in changed {
            k.iter().for_each(|v| o.extend(v.to_le_bytes()));
            match c {
                Chunk::Uniform(b) => o.extend([0, b as u8]),
                Chunk::Data(d) => {
                    o.push(1);
                    o.extend(d.iter());
                }
            }
        }
        o.extend((self.creatures.len() as u32).to_le_bytes());
        for c in &self.creatures {
            o.push(c.kind as u8);
            put_f3(&mut o, c.pos);
            put_f3(&mut o, c.vel);
            o.extend(c.yaw.to_bits().to_le_bytes());
            o.extend(c.hp.to_le_bytes());
            for v in [c.timer, c.cool, c.flee] {
                o.extend(v.to_le_bytes());
            }
            o.push(c.idle as u8);
        }
        o.extend((self.ground.len() as u32).to_le_bytes());
        for (c, (item, n)) in &self.ground {
            c.iter().for_each(|v| o.extend(v.to_le_bytes()));
            o.push(*item as u8);
            o.extend(n.to_le_bytes());
        }
        o.extend((self.furnaces.len() as u32).to_le_bytes());
        for (c, f) in &self.furnaces {
            c.iter().for_each(|v| o.extend(v.to_le_bytes()));
            for v in [f.progress, f.burn, f.retry, f.flash] {
                o.extend(v.to_le_bytes());
            }
        }
        o
    }

    /// Replaces the game's world and state with a saved one. On an error
    /// nothing has changed.
    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let version = version(bytes).ok_or("this is not a voxel save file")?;
        let mut r = Reader(&bytes[8..]);
        let seed = r.u64()?;
        let tick = r.u64()?;
        let rng = Rng::from_state([r.u64()?, r.u64()?, r.u64()?, r.u64()?])
            .ok_or("the saved random state is invalid")?;
        let (kills, crafted) = (r.u32()?, r.u32()?);
        let mut player = self.player.clone();
        player.pos = r.f3()?;
        player.vel = r.f3()?;
        player.yaw = r.f32()?;
        player.pitch = r.f32()?;
        player.hp = r.i32()?;
        player.sel = r.item()?;
        player.inv.clear();
        for _ in 0..r.u8()? {
            let i = r.item()?;
            player.inv.insert(i, r.u32()?);
        }
        let (invuln_until, world) = if version == 1 {
            (0, read_v1_world(&mut r, seed)?)
        } else {
            (r.u64()?, read_chunks(&mut r, seed)?)
        };
        let mut creatures = vec![];
        for _ in 0..r.u32()? {
            let k = r.u8()?;
            let kind = *Kind::ALL
                .get(k as usize)
                .ok_or(format!("unknown creature {k}"))?;
            creatures.push(Creature {
                kind,
                pos: r.f3()?,
                vel: r.f3()?,
                yaw: r.f32()?,
                hp: r.i32()?,
                timer: r.u32()?,
                cool: r.u32()?,
                flee: r.u32()?,
                idle: r.u8()? != 0,
            });
        }
        let mut ground = std::collections::BTreeMap::new();
        for _ in 0..r.u32()? {
            let c = [r.i32()?, r.i32()?, r.i32()?];
            ground.insert(c, (r.item()?, r.u32()?));
        }
        let mut furnaces = std::collections::BTreeMap::new();
        for _ in 0..if version >= 3 { r.u32()? } else { 0 } {
            let c = [r.i32()?, r.i32()?, r.i32()?];
            furnaces.insert(c, {
                let progress = r.u32()?;
                let (burn, retry) = if version >= 4 {
                    (r.u32()?, r.u32()?)
                } else {
                    (0, 0)
                };
                crate::Furnace {
                    progress,
                    burn,
                    retry,
                    flash: r.u32()?,
                }
            });
        }
        if !r.0.is_empty() {
            return Err("the save file has extra bytes".into());
        }
        (self.seed, self.tick, self.rng, self.kills, self.crafted) =
            (seed, tick, rng, kills, crafted);
        (self.player, self.world, self.creatures, self.ground) = (player, world, creatures, ground);
        self.furnaces = furnaces;
        (self.mining, self.prev, self.hurt_at, self.invuln_until) = (None, 0, tick, invuln_until);
        (self.place_wait, self.use_blocked) = (0, false);
        self.autosaved_at = tick;
        Ok(())
    }
}
