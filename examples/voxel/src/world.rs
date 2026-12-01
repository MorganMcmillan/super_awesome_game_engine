//! Blocks, items, recipes and terrain (an unbounded world of cubic chunks).
//! Terrain is a pure function of the seed, so chunks are made on first touch
//! and never need saving unless the player changed them.

// TODO: rewrite all logic so Python scripts can be used to mod this game.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// Chunks are cubes of this many blocks per side, so the world is unbounded
/// in every direction, up and down included.
pub const CHUNK: i32 = 16;
const VOL: usize = (CHUNK * CHUNK * CHUNK) as usize;

// TODO: replace with a registry of "block-descriptor entities" whose StableId is refered to by the world block.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Block {
    Air,
    Grass,
    Dirt,
    Stone,
    Sand,
    Log,
    Leaves,
    Planks,
    CoalOre,
    Cobble,
    /// Has a facing: the side its output comes out of.
    Furnace,
}

impl Block {
    pub fn from_u8(b: u8) -> Block {
        use Block::*;
        [
            Air, Grass, Dirt, Stone, Sand, Log, Leaves, Planks, CoalOre, Cobble, Furnace,
        ][(b & 0x0F) as usize]
    }
    /// Texture names: top, side, bottom.
    pub fn tex(self) -> [&'static str; 3] {
        use Block::*;
        match self {
            Air => ["", "", ""],
            Grass => ["grass_top", "grass_side", "dirt"],
            Dirt => ["dirt"; 3],
            Stone => ["stone"; 3],
            Sand => ["sand"; 3],
            Log => ["log_top", "log_side", "log_top"],
            Leaves => ["leaves"; 3],
            Planks => ["planks"; 3],
            CoalOre => ["coal_ore"; 3],
            Cobble => ["cobble"; 3],
            Furnace => ["furnace_top", "furnace_side", "furnace_side"],
        }
    }
    /// The texture of one face (0 +x, 1 -x, 2 +z, 3 -z, 4 +y, 5 -y) of a
    /// block that faces `facing` (a side face index).
    pub fn face_tex(self, f: usize, facing: u8) -> &'static str {
        if self == Block::Furnace && f == facing as usize {
            return "furnace_front";
        }
        self.tex()[[1, 1, 1, 1, 0, 2][f]]
    }
    /// Ticks to break by hand (or with the right tool).
    pub fn hardness(self) -> u32 {
        use Block::*;
        match self {
            Leaves => 12,
            Sand => 24,
            Grass | Dirt => 30,
            Log | Planks => 70,
            Stone | CoalOre | Cobble | Furnace => 120,
            Air => 0,
        }
    }
    // TODO: replace with an extensible tagging system where tools have a tag like `pickaxe` and `(tool_tier, iron)`, and blocks have `(requires_tool, pickaxe)` and `(requires_tool_tier, iron)`
    pub fn needs_pick(self) -> bool {
        matches!(
            self,
            Block::Stone | Block::CoalOre | Block::Cobble | Block::Furnace
        )
    }
    pub fn drop(self) -> Option<Item> {
        use Block::*;
        match self {
            Air | Leaves => None,
            Grass | Dirt => Some(Item::Dirt),
            Stone | Cobble => Some(Item::Cobble),
            Sand => Some(Item::Sand),
            Log => Some(Item::Log),
            Planks => Some(Item::Planks),
            CoalOre => Some(Item::Coal),
            Furnace => Some(Item::Furnace),
        }
    }
}

// TODO: same regristry idea that blocks will use.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Item {
    Dirt,
    Sand,
    Cobble,
    Log,
    Planks,
    Coal,
    Stick,
    Berry,
    WoodPick,
    StonePick,
    WoodSword,
    StoneSword,
    Stone,
    Charcoal,
    RoastedBerry,
    Furnace,
}

impl Item {
    pub const ALL: [Item; 16] = [
        Item::Dirt,
        Item::Sand,
        Item::Cobble,
        Item::Log,
        Item::Planks,
        Item::Coal,
        Item::Stick,
        Item::Berry,
        Item::WoodPick,
        Item::StonePick,
        Item::WoodSword,
        Item::StoneSword,
        Item::Stone,
        Item::Charcoal,
        Item::RoastedBerry,
        Item::Furnace,
    ];
    /// An item by name, ignoring case; `_` stands for a space.
    pub fn from_name(name: &str) -> Option<Item> {
        let name = name.replace('_', " ");
        Item::ALL
            .into_iter()
            .find(|i| i.name().eq_ignore_ascii_case(&name))
    }
    pub fn name(self) -> &'static str {
        use Item::*;
        match self {
            Dirt => "Dirt",
            Sand => "Sand",
            Cobble => "Cobblestone",
            Log => "Log",
            Planks => "Planks",
            Coal => "Coal",
            Stick => "Stick",
            Berry => "Berry",
            WoodPick => "Wooden Pickaxe",
            StonePick => "Stone Pickaxe",
            WoodSword => "Wooden Sword",
            StoneSword => "Stone Sword",
            Stone => "Stone",
            Charcoal => "Charcoal",
            RoastedBerry => "Roasted Berry",
            Furnace => "Furnace",
        }
    }
    pub fn tex(self) -> &'static str {
        use Item::*;
        match self {
            Dirt => "dirt",
            Sand => "sand",
            Cobble => "cobble",
            Log => "log_side",
            Planks => "planks",
            Coal => "coal",
            Stick => "stick",
            Berry => "berry",
            WoodPick => "wood_pick",
            StonePick => "stone_pick",
            WoodSword => "wood_sword",
            StoneSword => "stone_sword",
            Stone => "stone",
            Charcoal => "charcoal",
            RoastedBerry => "roasted_berry",
            Furnace => "furnace_front",
        }
    }
    /// Health restored by eating it, for food.
    pub fn food(self) -> Option<i32> {
        match self {
            Item::Berry => Some(2),
            Item::RoastedBerry => Some(4),
            _ => None,
        }
    }
    /// Whether a furnace burns it.
    pub fn is_fuel(self) -> bool {
        matches!(self, Item::Coal | Item::Charcoal)
    }
    pub fn block(self) -> Option<Block> {
        use Item::*;
        match self {
            Dirt => Some(Block::Dirt),
            Sand => Some(Block::Sand),
            Cobble => Some(Block::Cobble),
            Log => Some(Block::Log),
            Planks => Some(Block::Planks),
            Stone => Some(Block::Stone),
            Furnace => Some(Block::Furnace),
            _ => None,
        }
    }
}

/// A recipe is a picture of items laid on the ground. `.` is an empty cell;
/// the picture must match the laid items exactly, laid any way round.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub rows: Vec<String>,
    pub key: Vec<(char, Item)>,
    pub out: Item,
    pub n: u32,
}

/// The recipes the game starts with (and the file that is watched for changes).
pub const DEFAULT_RECIPES: &str = include_str!("../assets/recipes.txt");

/// Reads recipes: one per line, `Item count | rows | key`, for example
/// `Wooden_Pickaxe 1 | PPP/.S./.S. | P=Planks S=Stick`. `#` starts a comment.
pub fn parse_recipes(text: &str) -> Result<Vec<Recipe>, String> {
    let mut out = vec![];
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() || line.starts_with("smelt ") {
            continue;
        }
        let err = |m: &str| format!("recipes.txt line {}: {m}", i + 1);
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        let [head, rows, key] = parts[..] else {
            return Err(err("expected `Item count | rows | key`"));
        };
        let (name, n) = head
            .split_once(' ')
            .ok_or_else(|| err("expected `Item count`"))?;
        let out_item = Item::from_name(name).ok_or_else(|| err(&format!("unknown item {name}")))?;
        let n: u32 = n
            .trim()
            .parse()
            .map_err(|_| err("the count is not a number"))?;
        let rows: Vec<String> = rows.split('/').map(str::to_string).collect();
        if n == 0
            || rows
                .iter()
                .any(|r| r.is_empty() || r.len() != rows[0].len())
        {
            return Err(err("rows must be the same width, and the count at least 1"));
        }
        let mut keys = vec![];
        for tok in key.split_whitespace() {
            let (ch, item) = tok
                .split_once('=')
                .ok_or_else(|| err("a key looks like P=Planks"))?;
            let item = Item::from_name(item).ok_or_else(|| err(&format!("unknown item {item}")))?;
            keys.push((ch.chars().next().unwrap_or('.'), item));
        }
        if let Some(c) = rows
            .iter()
            .flat_map(|r| r.chars())
            .find(|c| *c != '.' && !keys.iter().any(|k| k.0 == *c))
        {
            return Err(err(&format!("{c} is not in the key")));
        }
        out.push(Recipe {
            rows,
            key: keys,
            out: out_item,
            n,
        });
    }
    Ok(out)
}

/// What a furnace turns one item into: `smelt Cobblestone -> Stone` lines of
/// the same file.
pub fn parse_smelting(text: &str) -> Result<Vec<(Item, Item)>, String> {
    let mut out = vec![];
    for (i, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let Some(rest) = line.strip_prefix("smelt ") else {
            continue;
        };
        let err = |m: &str| format!("recipes.txt line {}: {m}", i + 1);
        let (from, to) = rest
            .split_once("->")
            .ok_or_else(|| err("expected `smelt Item -> Item`"))?;
        let find = |n: &str| {
            Item::from_name(n.trim()).ok_or_else(|| err(&format!("unknown item {}", n.trim())))
        };
        out.push((find(from)?, find(to)?));
    }
    Ok(out)
}

type Grid = Vec<Vec<Option<Item>>>;

fn turned(g: &Grid) -> Grid {
    let (h, w) = (g.len(), g[0].len());
    (0..w)
        .map(|c| (0..h).rev().map(|r| g[r][c]).collect())
        .collect()
}

fn matches(r: &Recipe, grid: &Grid) -> bool {
    r.rows.len() == grid.len()
        && r.rows.iter().zip(grid).all(|(row, cells)| {
            row.len() == cells.len()
                && row
                    .chars()
                    .zip(cells)
                    .all(|(ch, cell)| *cell == r.key.iter().find(|k| k.0 == ch).map(|k| k.1))
        })
}

/// The recipe a bounding-box picture of items matches, if any. The picture
/// may be laid any way round: turned a quarter, half or three quarters, or
/// mirrored, because the player can stand on any side of it.
pub fn match_recipe<'a>(recipes: &'a [Recipe], grid: &[Vec<Option<Item>>]) -> Option<&'a Recipe> {
    let mut g: Grid = grid.to_vec();
    for _ in 0..4 {
        for flipped in [false, true] {
            let mut view = g.clone();
            if flipped {
                view.iter_mut().for_each(|row| row.reverse());
            }
            if let Some(r) = recipes.iter().find(|r| matches(r, &view)) {
                return Some(r);
            }
        }
        g = turned(&g);
    }
    None
}

/// One cube of blocks. A chunk that is all one block (sky, deep rock) is
/// stored as that one block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chunk {
    Uniform(Block),
    Data(Box<[u8; VOL]>),
}

impl Chunk {
    fn get(&self, i: usize) -> Block {
        match self {
            Chunk::Uniform(b) => *b,
            Chunk::Data(d) => Block::from_u8(d[i]),
        }
    }
    /// A chunk of one block byte (a facing of 0 stays a plain uniform chunk).
    pub fn from_byte(b: u8) -> Chunk {
        Chunk::from_data(Box::new([b; VOL]))
    }
    /// The block's byte: the block in the low four bits, its facing above.
    fn raw(&self, i: usize) -> u8 {
        match self {
            Chunk::Uniform(b) => *b as u8,
            Chunk::Data(d) => d[i],
        }
    }
    fn from_data(d: Box<[u8; VOL]>) -> Chunk {
        if d[0] < 16 && d.iter().all(|b| *b == d[0]) {
            Chunk::Uniform(Block::from_u8(d[0]))
        } else {
            Chunk::Data(d)
        }
    }
}

/// An exposed block face of a chunk, for drawing: the block's cell, the face
/// (0 +x, 1 -x, 2 +z, 3 -z, 4 +y, 5 -y) and the block.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub cell: [i32; 3],
    pub f: u8,
    pub block: Block,
    /// Which side a facing block faces (a side face index; 0 otherwise).
    pub facing: u8,
}

pub const NORMALS: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 0, 1],
    [0, 0, -1],
    [0, 1, 0],
    [0, -1, 0],
];

#[derive(Default)]
struct Inner {
    chunks: BTreeMap<[i32; 3], Rc<Chunk>>,
    /// Chunks the player changed. Only these are saved and hashed: every
    /// other chunk is a pure function of the seed and is made again on demand.
    dirty: BTreeSet<[i32; 3]>,
    faces: BTreeMap<[i32; 3], Rc<Vec<Face>>>,
}

/// The world: chunks made on first touch from the seed.
pub struct World {
    seed: u64,
    inner: RefCell<Inner>,
    last: RefCell<Option<([i32; 3], Rc<Chunk>)>>,
}

fn hash(seed: u64, x: i32, z: i32) -> f32 {
    let mut h = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h & 0xFF_FFFF) as f32 / 16_777_216.0
}

fn noise(seed: u64, x: f32, z: f32) -> f32 {
    let (xi, zi) = (x.floor(), z.floor());
    let (fx, fz) = (x - xi, z - zi);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (xi, zi) = (xi as i32, zi as i32);
    let a = hash(seed, xi, zi);
    let b = hash(seed, xi + 1, zi);
    let c = hash(seed, xi, zi + 1);
    let d = hash(seed, xi + 1, zi + 1);
    let top = a + (b - a) * s(fx);
    let bot = c + (d - c) * s(fx);
    top + (bot - top) * s(fz)
}

/// The height of the ground in a column: the y of its top block.
fn height(seed: u64, x: i32, z: i32) -> i32 {
    let (fx, fz) = (x as f32, z as f32);
    (9.0 + 7.0 * noise(seed, fx / 15.0, fz / 15.0) + 2.5 * noise(seed ^ 5, fx / 6.0, fz / 6.0))
        as i32
}

fn has_tree(seed: u64, x: i32, z: i32) -> bool {
    height(seed, x, z) > 11 && hash(seed ^ 0x7ee, x, z) < 0.02
}

/// The highest y anything is generated at: ground plus a tree.
const TOP: i32 = 30;

fn chunk_of(x: i32, y: i32, z: i32) -> ([i32; 3], usize) {
    let (m, s) = (CHUNK - 1, 4);
    (
        [x >> s, y >> s, z >> s],
        (((y & m) << 8) | ((z & m) << 4) | (x & m)) as usize,
    )
}

fn generate_chunk(seed: u64, c: [i32; 3]) -> Chunk {
    if c[1] * CHUNK > TOP {
        return Chunk::Uniform(Block::Air);
    }
    let mut d = Box::new([0u8; VOL]);
    let (x0, y0, z0) = (c[0] * CHUNK, c[1] * CHUNK, c[2] * CHUNK);
    for lz in 0..CHUNK {
        for lx in 0..CHUNK {
            let (x, z) = (x0 + lx, z0 + lz);
            let h = height(seed, x, z);
            for ly in 0..CHUNK {
                let y = y0 + ly;
                let b = if y > h {
                    Block::Air
                } else if y == h {
                    if h <= 11 { Block::Sand } else { Block::Grass }
                } else if y >= h - 3 {
                    if h <= 11 { Block::Sand } else { Block::Dirt }
                } else if hash(seed ^ (y as u64).wrapping_add(77), x, z) < 0.04 {
                    Block::CoalOre
                } else {
                    Block::Stone
                };
                d[((ly << 8) | (lz << 4) | lx) as usize] = b as u8;
            }
        }
    }
    // Trees reach two blocks sideways. They are placed in one fixed order
    // (rows, then columns) so a tree split by a chunk edge comes out the same
    // from both sides.
    for tz in z0 - 2..z0 + CHUNK + 2 {
        for tx in x0 - 2..x0 + CHUNK + 2 {
            if !has_tree(seed, tx, tz) {
                continue;
            }
            let h = height(seed, tx, tz);
            let mut put = |x: i32, y: i32, z: i32, b: Block, only_air: bool| {
                let (lx, ly, lz) = (x - x0, y - y0, z - z0);
                if (0..CHUNK).contains(&lx) && (0..CHUNK).contains(&ly) && (0..CHUNK).contains(&lz)
                {
                    let i = ((ly << 8) | (lz << 4) | lx) as usize;
                    if !only_air || d[i] == Block::Air as u8 {
                        d[i] = b as u8;
                    }
                }
            };
            for dy in 1..=4 {
                put(tx, h + dy, tz, Block::Log, false);
            }
            for dy in 3..=5 {
                let r = if dy == 5 { 1 } else { 2 };
                for dz in -r..=r {
                    for dx in -r..=r {
                        put(tx + dx, h + dy, tz + dz, Block::Leaves, true);
                    }
                }
            }
        }
    }
    Chunk::from_data(d)
}

impl World {
    pub fn generate(seed: u64) -> World {
        World {
            seed,
            inner: RefCell::default(),
            last: RefCell::default(),
        }
    }

    fn chunk(&self, key: [i32; 3]) -> Rc<Chunk> {
        if let Some((k, c)) = &*self.last.borrow()
            && *k == key
        {
            return c.clone();
        }
        let mut inner = self.inner.borrow_mut();
        let c = inner
            .chunks
            .entry(key)
            .or_insert_with(|| Rc::new(generate_chunk(self.seed, key)))
            .clone();
        *self.last.borrow_mut() = Some((key, c.clone()));
        c
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> Block {
        let (key, i) = chunk_of(x, y, z);
        self.chunk(key).get(i)
    }

    /// Which way the block at a cell faces (0 to 3: +x, -x, +z, -z).
    pub fn facing(&self, x: i32, y: i32, z: i32) -> u8 {
        let (key, i) = chunk_of(x, y, z);
        self.chunk(key).raw(i) >> 4
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, b: Block) {
        self.set_facing(x, y, z, b, 0);
    }

    pub fn set_facing(&mut self, x: i32, y: i32, z: i32, b: Block, facing: u8) {
        let (key, i) = chunk_of(x, y, z);
        let mut chunk = (*self.chunk(key)).clone();
        if let Chunk::Uniform(u) = chunk {
            chunk = Chunk::Data(Box::new([u as u8; VOL]));
        }
        if let Chunk::Data(d) = &mut chunk {
            d[i] = b as u8 | (facing & 3) << 4;
        }
        self.store(key, chunk);
    }

    fn store(&mut self, key: [i32; 3], chunk: Chunk) {
        let inner = self.inner.get_mut();
        inner.chunks.insert(key, Rc::new(chunk));
        inner.dirty.insert(key);
        // This chunk's faces changed, and so may a neighbor's.
        for n in std::iter::once([0, 0, 0]).chain(NORMALS) {
            inner
                .faces
                .remove(&[key[0] + n[0], key[1] + n[1], key[2] + n[2]]);
        }
        *self.last.get_mut() = None;
    }

    pub fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.get(x, y, z) != Block::Air
    }

    /// The y of the first air block above the highest ground at (x, z),
    /// ignoring trees. Looks from far above down to far below.
    pub fn surface(&self, x: i32, z: i32) -> i32 {
        (-64..=TOP + 2)
            .rev()
            .find(|&y| !matches!(self.get(x, y, z), Block::Air | Block::Leaves | Block::Log))
            .map_or(-64, |y| y + 1)
    }

    /// The exposed faces of a chunk, made on first use and kept until the
    /// chunk or a neighbor changes.
    pub fn faces(&self, key: [i32; 3]) -> Rc<Vec<Face>> {
        if let Some(f) = self.inner.borrow().faces.get(&key) {
            return f.clone();
        }
        let mut out = vec![];
        let chunk = self.chunk(key);
        if *chunk != Chunk::Uniform(Block::Air) {
            let (x0, y0, z0) = (key[0] * CHUNK, key[1] * CHUNK, key[2] * CHUNK);
            for ly in 0..CHUNK {
                for lz in 0..CHUNK {
                    for lx in 0..CHUNK {
                        let block = chunk.get(((ly << 8) | (lz << 4) | lx) as usize);
                        if block == Block::Air {
                            continue;
                        }
                        let cell = [x0 + lx, y0 + ly, z0 + lz];
                        for (f, n) in NORMALS.iter().enumerate() {
                            if !self.solid(cell[0] + n[0], cell[1] + n[1], cell[2] + n[2]) {
                                let i = ((ly << 8) | (lz << 4) | lx) as usize;
                                out.push(Face {
                                    cell,
                                    f: f as u8,
                                    block,
                                    facing: chunk.raw(i) >> 4,
                                });
                            }
                        }
                    }
                }
            }
        }
        let out = Rc::new(out);
        self.inner.borrow_mut().faces.insert(key, out.clone());
        out
    }

    /// Forgets chunks far from `center` (a chunk key) that nobody changed;
    /// they are made again from the seed if needed.
    pub fn forget_far(&mut self, center: [i32; 3], radius: i32) {
        let inner = self.inner.get_mut();
        let far = |k: &[i32; 3]| (0..3).any(|i| (k[i] - center[i]).abs() > radius);
        let dirty = &inner.dirty;
        inner.chunks.retain(|k, _| !far(k) || dirty.contains(k));
        inner.faces.retain(|k, _| !far(k));
        *self.last.get_mut() = None;
    }

    pub fn loaded_chunks(&self) -> usize {
        self.inner.borrow().chunks.len()
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The changed chunks, in order, for saving and hashing.
    pub fn changed(&self) -> Vec<([i32; 3], Chunk)> {
        let inner = self.inner.borrow();
        inner
            .dirty
            .iter()
            .map(|k| (*k, (*inner.chunks[k]).clone()))
            .collect()
    }

    /// A world from a seed and its changed chunks.
    pub fn from_changed(seed: u64, changed: Vec<([i32; 3], Chunk)>) -> World {
        let mut w = World::generate(seed);
        for (k, c) in changed {
            w.store(k, c);
        }
        w
    }
}

/// A block byte: a known block, and a facing of 0 to 3.
pub fn valid_byte(b: u8) -> bool {
    b & 0x0F <= Block::Furnace as u8 && b >> 4 <= 3
}

impl Chunk {
    /// A saved chunk's blocks, refused when a byte is not a block.
    pub fn checked(data: Vec<u8>) -> Result<Chunk, String> {
        let d: Box<[u8; VOL]> = data
            .into_boxed_slice()
            .try_into()
            .map_err(|_| "a saved chunk has the wrong size".to_string())?;
        if d.iter().any(|b| !valid_byte(*b)) {
            return Err("a saved chunk has an unknown block".into());
        }
        Ok(Chunk::from_data(d))
    }

    pub fn bytes(&self) -> Vec<u8> {
        match self {
            Chunk::Uniform(b) => vec![*b as u8; VOL],
            Chunk::Data(d) => d.to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_is_the_same_for_a_seed() {
        let sample = |seed| {
            let w = World::generate(seed);
            (-40..40)
                .flat_map(|x| (0..40).map(move |y| (x, y)))
                .map(|(x, y)| w.get(x, y, 7 - x) as u8)
                .collect::<Vec<_>>()
        };
        assert_eq!(sample(3), sample(3));
        assert_ne!(sample(3), sample(4));
    }

    #[test]
    fn the_world_goes_on_forever_in_every_direction() {
        let w = World::generate(1);
        for far in [1_000_000, -1_000_000] {
            assert!(w.solid(far, -500, far), "rock far below");
            assert!(!w.solid(far, 500, far), "sky far above");
            assert!(w.surface(far, far) > -64);
        }
        assert_eq!(w.get(0, -100_000, 0), Block::Stone);
    }

    #[test]
    fn edits_across_chunk_edges_and_negative_coordinates_stick() {
        let mut w = World::generate(1);
        let spots = [
            (-1, -1, -1),
            (0, 0, 0),
            (15, 15, 15),
            (16, 16, 16),
            (-17, 40, 33),
        ];
        for (x, y, z) in spots {
            w.set(x, y, z, Block::Planks);
        }
        for (x, y, z) in spots {
            assert_eq!(w.get(x, y, z), Block::Planks);
        }
        assert_eq!(w.changed().len(), 4, "(0,0,0) and (15,15,15) share a chunk");
        // A new world with the same changes is the same world.
        let v = World::from_changed(1, w.changed());
        assert_eq!(v.get(-17, 40, 33), Block::Planks);
        assert_eq!(v.get(5, 5, 5), w.get(5, 5, 5));
    }

    #[test]
    fn forgotten_chunks_come_back_the_same() {
        let mut w = World::generate(2);
        let before: Vec<_> = (0..20).map(|y| w.get(3, y, 3)).collect();
        w.forget_far([100, 0, 100], 1);
        assert_eq!(w.loaded_chunks(), 0);
        assert_eq!((0..20).map(|y| w.get(3, y, 3)).collect::<Vec<_>>(), before);
    }

    #[test]
    fn a_tree_split_by_a_chunk_edge_is_whole() {
        let w = World::generate(1);
        // Every log has the log below it, up to the ground, across any chunk edge.
        let mut logs = 0;
        for x in -64..64 {
            for z in -64..64 {
                for y in 10..30 {
                    if w.get(x, y, z) == Block::Log {
                        logs += 1;
                        assert!(w.solid(x, y - 1, z));
                    }
                }
            }
        }
        assert!(logs > 0);
    }

    fn recipes() -> Vec<Recipe> {
        parse_recipes(DEFAULT_RECIPES).unwrap()
    }

    #[test]
    fn recipe_files_are_checked() {
        assert_eq!(recipes().len(), 7);
        assert_eq!(parse_smelting(DEFAULT_RECIPES).unwrap().len(), 3);
        assert!(parse_smelting("smelt Log > Coal").is_err());
        assert!(parse_smelting("smelt Log -> Nope").is_err());
        for bad in [
            "Planks 4 | L",
            "Nope 1 | L | L=Log",
            "Planks x | L | L=Log",
            "Planks 1 | LL/L | L=Log",
            "Planks 1 | X | L=Log",
        ] {
            assert!(parse_recipes(bad).is_err(), "{bad}");
        }
        assert!(parse_recipes("# only a comment\n").unwrap().is_empty());
    }

    #[test]
    fn recipes_match_by_picture() {
        let g = |s: &[&[Option<Item>]]| s.iter().map(|r| r.to_vec()).collect::<Vec<_>>();
        let (p, s) = (Some(Item::Planks), Some(Item::Stick));
        assert_eq!(
            match_recipe(&recipes(), &g(&[&[p], &[p], &[s]])).map(|r| r.out),
            Some(Item::WoodSword)
        );
        assert!(match_recipe(&recipes(), &g(&[&[p], &[s], &[p]])).is_none());
        // Laid sideways or upside down, the same picture still crafts.
        assert_eq!(
            match_recipe(&recipes(), &g(&[&[s, p, p]])).map(|r| r.out),
            Some(Item::WoodSword)
        );
        assert_eq!(
            match_recipe(&recipes(), &g(&[&[s], &[p], &[p]])).map(|r| r.out),
            Some(Item::WoodSword)
        );
        let c = Some(Item::Cobble);
        let pick = g(&[&[None, s, None], &[None, s, None], &[c, c, c]]);
        assert_eq!(
            match_recipe(&recipes(), &pick).map(|r| r.out),
            Some(Item::StonePick)
        );
        let side = g(&[&[c, None, None], &[c, s, s], &[c, None, None]]);
        assert_eq!(
            match_recipe(&recipes(), &side).map(|r| r.out),
            Some(Item::StonePick)
        );
    }
}
