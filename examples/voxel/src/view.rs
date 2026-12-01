//! Drawing the game as a [`UiFrame`] of flat quads and triangles.
//!
//! Textured faces are cut into as many cells as the distance deserves (16x16
//! up close, one average color far away) and runs of equal color are merged
//! into one quad. Everything is sorted back to front (a painter's algorithm
//! on center distance), which is right for a grid of unit cubes and a little
//! wrong at corners. Creatures are meshes of spheres (passive) or cones and
//! spikes (hostile).

use std::collections::BTreeMap;

use parry3d::math::Vec3;
use sage_assets::{AssetId, Image};
use sage_core::host::{UiDraw, UiFrame};
use sage_rigid::view::Camera;

use crate::world::{CHUNK, Item, NORMALS};
use crate::{Creature, Game, Kind, MAX_HP, art, bits, dir};

/// The view's size in UI units at 1280 x 720 pixels; it follows the window.
pub const VIEW: [f32; 2] = [640.0, 360.0];

/// The UI size that fills a window of `pixels` at a whole-number scale: about
/// 360 units high, as wide as the window's shape needs. A bigger window or
/// fullscreen gets a bigger scale (crisp pixels) and more of the world to the sides.
pub fn view_for(pixels: [u32; 2]) -> [f32; 2] {
    let scale = (pixels[1] as f32 / VIEW[1]).round().max(1.0);
    [
        (pixels[0] as f32 / scale).floor().max(1.0),
        (pixels[1] as f32 / scale).floor().max(1.0),
    ]
}
const RANGE: i32 = 22;

pub struct Textures {
    img: BTreeMap<&'static str, Image>,
    avg: BTreeMap<&'static str, [u8; 4]>,
    /// How many times each texture was reloaded; the GPU needs a new id for
    /// a changed picture.
    versions: BTreeMap<&'static str, u32>,
    stamps: BTreeMap<&'static str, std::time::SystemTime>,
}

impl Textures {
    pub fn load() -> Result<Textures, String> {
        let img = art::all()?;
        let avg = img.iter().map(|(n, i)| (*n, art::average(i))).collect();
        Ok(Textures {
            img,
            avg,
            versions: BTreeMap::new(),
            stamps: BTreeMap::new(),
        })
    }
    pub fn image(&self, name: &str) -> &Image {
        &self.img[name]
    }
    /// The id the GPU knows a texture by; it changes when the texture does.
    pub fn asset_id(&self, name: &str) -> u64 {
        match self.versions.get(name) {
            None | Some(0) => AssetId::of_path(&format!("tex/{name}.png")).0,
            Some(v) => AssetId::of_path(&format!("tex/{name}@{v}.png")).0,
        }
    }
    pub fn assets(&self) -> impl Iterator<Item = (u64, &Image)> {
        art::SOURCES
            .iter()
            .map(|(n, _)| (self.asset_id(n), &self.img[n]))
    }
    /// Redraws every `<dir>/<name>.svg` that changed since the last call (the
    /// first call only notes what is there). Returns the names that changed
    /// and a message for each file that could not be read; a broken SVG
    /// leaves the old texture in place.
    pub fn reload(&mut self, dir: &std::path::Path) -> (Vec<&'static str>, Vec<String>) {
        let (mut changed, mut errors) = (vec![], vec![]);
        for (name, _) in art::SOURCES {
            let path = dir.join(format!("{name}.svg"));
            let Ok(stamp) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
                continue;
            };
            match self.stamps.insert(name, stamp) {
                None => continue,
                Some(old) if old == stamp => continue,
                _ => {}
            }
            let drawn = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| art::rasterize(&text));
            match drawn {
                Ok(img) => {
                    self.avg.insert(name, art::average(&img));
                    self.img.insert(name, img);
                    *self.versions.entry(name).or_insert(0) += 1;
                    changed.push(*name);
                }
                Err(e) => errors.push(format!("{name}.svg: {e}")),
            }
        }
        (changed, errors)
    }
}

type Tri = [Vec3; 3];
type Poly = (f32, UiDraw);

fn shade(c: [u8; 4], k: f32) -> [u8; 4] {
    let f = |v: u8| (f32::from(v) * k).min(255.0) as u8;
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}

fn ellipsoid(c: Vec3, r: Vec3) -> Vec<Tri> {
    const RINGS: usize = 5;
    const SEGS: usize = 8;
    let p = |ring: usize, seg: usize| {
        let a = std::f32::consts::PI * ring as f32 / RINGS as f32;
        let b = std::f32::consts::TAU * (seg % SEGS) as f32 / SEGS as f32;
        c + Vec3::new(
            a.sin() * b.cos() * r.x,
            a.cos() * r.y,
            a.sin() * b.sin() * r.z,
        )
    };
    let mut out = vec![];
    for ring in 0..RINGS {
        for seg in 0..SEGS {
            let (a, b, c2, d) = (
                p(ring, seg),
                p(ring, seg + 1),
                p(ring + 1, seg),
                p(ring + 1, seg + 1),
            );
            if ring > 0 {
                out.push([a, c2, b]);
            }
            if ring + 1 < RINGS {
                out.push([b, c2, d]);
            }
        }
    }
    out
}

/// A square pyramid: base centered at `base`, apex `len` along `axis`.
fn cone(base: Vec3, axis: Vec3, half: f32, len: f32) -> Vec<Tri> {
    let a = axis.normalize();
    let u = a
        .cross(if a.y.abs() < 0.9 { Vec3::Y } else { Vec3::X })
        .normalize()
        * half;
    let v = a.cross(u).normalize() * half;
    let apex = base + a * len;
    let q = [base + u + v, base - u + v, base - u - v, base + u - v];
    let mut out = vec![[q[0], q[2], q[1]], [q[0], q[3], q[2]]];
    out.extend((0..4).map(|i| [q[i], q[(i + 1) % 4], apex]));
    out
}

/// The mesh of a creature in world space: triangles with their colors.
/// Round and pastel is friendly; pointed, dark and red is not.
fn creature_mesh(c: &Creature, tick: u64) -> Vec<(Tri, [u8; 4])> {
    let t = tick as f32;
    let bob = (t * 0.1 + c.pos[0]).sin();
    let spin = match c.kind {
        Kind::Shard => t * 0.04,
        Kind::Thorn => t * 0.09,
        _ => c.yaw,
    };
    let v = Vec3::new;
    let mut parts: Vec<(Vec<Tri>, [u8; 4])> = vec![];
    match c.kind {
        Kind::Puff => {
            parts.push((
                ellipsoid(v(0., 0.45 + bob * 0.03, 0.), v(0.48, 0.42, 0.48)),
                [150, 232, 196, 255],
            ));
            parts.push((
                ellipsoid(v(0., 1.0 + bob * 0.04, 0.05), v(0.3, 0.28, 0.3)),
                [200, 246, 224, 255],
            ));
            for s in [-1.0, 1.0] {
                parts.push((
                    ellipsoid(v(0.11 * s, 1.03 + bob * 0.04, 0.3), v(0.05, 0.06, 0.04)),
                    [40, 60, 70, 255],
                ));
                parts.push((
                    ellipsoid(v(0.19 * s, 0.93 + bob * 0.04, 0.26), v(0.06, 0.04, 0.03)),
                    [255, 170, 190, 255],
                ));
            }
        }
        Kind::Bub => {
            let sq = 1.0 + 0.12 * (t * 0.2).sin();
            parts.push((
                ellipsoid(v(0., 0.42, 0.), v(0.5 / sq, 0.42 * sq, 0.5 / sq)),
                [255, 207, 112, 255],
            ));
            for s in [-1.0, 1.0] {
                parts.push((
                    ellipsoid(v(0.14 * s, 0.5, 0.42 / sq), v(0.05, 0.07, 0.04)),
                    [70, 40, 30, 255],
                ));
            }
        }
        Kind::Shard => {
            let h = 0.35 + bob * 0.1;
            parts.push((
                cone(v(0., 0.9 + h, 0.), Vec3::Y, 0.38, 1.1),
                [196, 20, 43, 255],
            ));
            parts.push((
                cone(v(0., 0.9 + h, 0.), -Vec3::Y, 0.38, 0.85),
                [106, 12, 24, 255],
            ));
        }
        Kind::Thorn => {
            parts.push((cone(v(0., 0.5, 0.), Vec3::Y, 0.4, 0.4), [58, 30, 86, 255]));
            parts.push((cone(v(0., 0.5, 0.), -Vec3::Y, 0.4, 0.4), [42, 22, 64, 255]));
            for a in [
                v(1., 0., 0.),
                v(-1., 0., 0.),
                v(0., 0., 1.),
                v(0., 0., -1.),
                v(0., 1., 0.),
            ] {
                parts.push((
                    cone(v(0., 0.5, 0.) + a * 0.38, a, 0.17, 0.62),
                    [255, 74, 28, 255],
                ));
            }
        }
    }
    let (s, co) = spin.sin_cos();
    let (px, py, pz) = (c.pos[0], c.pos[1], c.pos[2]);
    let place = |p: Vec3| v(px + p.x * co + p.z * s, py + p.y, pz - p.x * s + p.z * co);
    parts
        .into_iter()
        .flat_map(|(tris, col)| tris.into_iter().map(move |t| (t, col)))
        .map(|(t, col)| (t.map(place), col))
        .collect()
}

/// The four corners of a block face seen from outside, top row first.
/// `f`: 0 +x, 1 -x, 2 +z, 3 -z, 4 +y, 5 -y.
pub fn face_corners(c: [i32; 3], f: usize) -> [Vec3; 4] {
    let (x, y, z) = (c[0] as f32, c[1] as f32, c[2] as f32);
    let p = |a: f32, b: f32, d: f32| Vec3::new(x + a, y + b, z + d);
    match f {
        0 => [p(1., 1., 0.), p(1., 1., 1.), p(1., 0., 1.), p(1., 0., 0.)],
        1 => [p(0., 1., 1.), p(0., 1., 0.), p(0., 0., 0.), p(0., 0., 1.)],
        2 => [p(1., 1., 1.), p(0., 1., 1.), p(0., 0., 1.), p(1., 0., 1.)],
        3 => [p(0., 1., 0.), p(1., 1., 0.), p(1., 0., 0.), p(0., 0., 0.)],
        4 => [p(0., 1., 0.), p(1., 1., 0.), p(1., 1., 1.), p(0., 1., 1.)],
        _ => [p(0., 0., 1.), p(1., 0., 1.), p(1., 0., 0.), p(0., 0., 0.)],
    }
}

const FACE_LIGHT: [f32; 6] = [0.7, 0.7, 0.82, 0.82, 1.0, 0.5];

/// The draw commands for a convex polygon in the world: cut at the near
/// plane first (a wall you hug reaches behind the camera), then projected.
/// Empty when it is behind the camera or off screen.
fn shapes(cam: &Camera, pts: &[Vec3], color: [u8; 4]) -> Vec<UiDraw> {
    const NEAR: f32 = 0.1;
    let fwd = (cam.target - cam.eye).normalize();
    let dist = |p: Vec3| (p - cam.eye).dot(fwd) - NEAR;
    let mut cut = vec![];
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let (da, db) = (dist(a), dist(b));
        if da >= 0.0 {
            cut.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            cut.push(a + (b - a) * (da / (da - db)));
        }
    }
    let p: Vec<[f32; 2]> = cut
        .iter()
        .filter_map(|v| cam.project(*v).map(|r| r.0))
        .collect();
    let off = |axis: usize| {
        let size = cam.size[axis];
        p.iter().all(|q| q[axis] < 0.0) || p.iter().all(|q| q[axis] > size)
    };
    if p.len() < 3 || off(0) || off(1) {
        return vec![];
    }
    if p.len() == 4 {
        return vec![UiDraw::Quad {
            pts: [p[0], p[1], p[2], p[3]],
            color,
        }];
    }
    (1..p.len() - 1)
        .map(|k| UiDraw::Triangle {
            pts: [p[0], p[k], p[k + 1]],
            colors: [color; 3],
        })
        .collect()
}

impl Game {
    /// A textured quad cut into `n` x `n` cells; transparent texels are left out.
    #[allow(clippy::too_many_arguments)]
    fn textured(
        &self,
        out: &mut Vec<Poly>,
        cam: &Camera,
        q: [Vec3; 4],
        tex: &str,
        k: f32,
        depth: f32,
        n: usize,
    ) {
        let img = self.tex.image(tex);
        let pt = |i: usize, j: usize| {
            let (fi, fj) = (i as f32 / n as f32, j as f32 / n as f32);
            q[0] + (q[1] - q[0]) * fi + (q[3] - q[0]) * fj
        };
        let sample = |i: usize, j: usize| {
            let size = art::SIZE as usize;
            let (tx, ty) = ((2 * i + 1) * size / (2 * n), (2 * j + 1) * size / (2 * n));
            let p = img.pixel(tx as u32, ty as u32);
            (p[3] > 0).then(|| shade(p, k))
        };
        for j in 0..n {
            let mut i = 0;
            while i < n {
                let c = if n == 1 {
                    Some(shade(self.tex.avg[tex], k))
                } else {
                    sample(i, j)
                };
                let mut e = i + 1;
                while e < n && (if n == 1 { c } else { sample(e, j) }) == c {
                    e += 1;
                }
                if let Some(color) = c {
                    let corners = [pt(i, j), pt(e, j), pt(e, j + 1), pt(i, j + 1)];
                    out.extend(shapes(cam, &corners, color).into_iter().map(|d| (depth, d)));
                }
                i = e;
            }
        }
    }

    /// A translucent quad lying on a surface. It joins the depth-sorted list
    /// just in front of the surface, so anything nearer still covers it.
    fn overlay(&self, out: &mut Vec<Poly>, cam: &Camera, q: [Vec3; 4], color: [u8; 4], bias: f32) {
        let depth = ((q[0] + q[2]) * 0.5 - cam.eye).length_squared() - bias;
        out.extend(shapes(cam, &q, color).into_iter().map(|d| (depth, d)));
    }

    pub fn draw_list(&self) -> UiFrame {
        let eye = self.eye();
        let cam = Camera {
            eye,
            target: eye + self.view_look(),
            fov_y: 1.15,
            size: self.view,
        };
        let day = self.daylight();
        let lamp = 0.3 + 0.7 * day;
        let mix = |a: [f32; 3], b: [f32; 3]| {
            let f = |i: usize| (b[i] + (a[i] - b[i]) * day) as u8;
            [f(0), f(1), f(2), 255]
        };
        let (top, horizon) = (
            mix([90., 150., 235.], [8., 10., 28.]),
            mix([190., 225., 250.], [34., 38., 76.]),
        );
        let mut draws = vec![UiDraw::Gradient {
            pos: [0., 0.],
            size: self.view,
            colors: [top, top, horizon, horizon],
            clip: None,
        }];
        let mut polys: Vec<Poly> = vec![];
        let d2 = |p: Vec3| (p - eye).length_squared();

        // Every chunk within range contributes its exposed faces, which the
        // world keeps ready until something changes.
        let reach = (RANGE / CHUNK) + 1;
        let center = [
            eye.x.floor() as i32 >> 4,
            eye.y.floor() as i32 >> 4,
            eye.z.floor() as i32 >> 4,
        ];
        for cz in center[2] - reach..=center[2] + reach {
            for cy in center[1] - reach..=center[1] + reach {
                for cx in center[0] - reach..=center[0] + reach {
                    for face in self.world.faces([cx, cy, cz]).iter() {
                        let f = face.f as usize;
                        let nrm = NORMALS[f];
                        let q = face_corners(face.cell, f);
                        let center = (q[0] + q[2]) * 0.5;
                        let to_eye = eye - center;
                        let dist = to_eye.length();
                        if dist > RANGE as f32
                            || to_eye.dot(Vec3::new(nrm[0] as f32, nrm[1] as f32, nrm[2] as f32))
                                <= 0.0
                        {
                            continue;
                        }
                        let n = match dist {
                            d if d < 3.0 => 16,
                            d if d < 6.0 => 8,
                            d if d < 11.0 => 4,
                            d if d < 18.0 => 2,
                            _ => 1,
                        };
                        let t = face.block.face_tex(f, face.facing);
                        self.textured(&mut polys, &cam, q, t, FACE_LIGHT[f] * lamp, dist * dist, n);
                    }
                }
            }
        }

        for (cell, (item, count)) in &self.ground {
            // A stack is drawn as a pile of layers: the more items, the higher.
            let layers =
                1 + usize::from(*count > 1) + usize::from(*count > 8) + usize::from(*count > 32);
            for layer in 0..layers {
                let (x, y, z) = (
                    cell[0] as f32,
                    cell[1] as f32 + 0.03 + layer as f32 * 0.05,
                    cell[2] as f32,
                );
                let q = [
                    Vec3::new(x + 0.15, y, z + 0.15),
                    Vec3::new(x + 0.85, y, z + 0.15),
                    Vec3::new(x + 0.85, y, z + 0.85),
                    Vec3::new(x + 0.15, y, z + 0.85),
                ];
                let center = Vec3::new(x + 0.5, y, z + 0.5);
                self.textured(
                    &mut polys,
                    &cam,
                    q,
                    item.tex(),
                    lamp,
                    d2(center) - 1.0 - layer as f32 * 0.01,
                    if d2(center) < 64.0 { 16 } else { 8 },
                );
            }
        }

        let light = Vec3::new(0.4, 1.0, 0.3).normalize();
        for c in &self.creatures {
            for (t, col) in creature_mesh(c, self.tick) {
                let nrm = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                let mid = (t[0] + t[1] + t[2]) / 3.0;
                let nrm = if nrm.dot(eye - mid) < 0.0 { -nrm } else { nrm };
                let color = shade(
                    col,
                    (0.45 + 0.55 * nrm.dot(light).max(0.0)) * (0.5 + 0.5 * day),
                );
                polys.extend(
                    shapes(&cam, &t, color)
                        .into_iter()
                        .map(|d| (d2(mid) - 0.3, d)),
                );
            }
        }

        // Furnaces: a warm glow on the front while smelting, and a red flash
        // over the whole block when the output is blocked.
        for (cell, f) in &self.furnaces {
            let facing = self.world.facing(cell[0], cell[1], cell[2]) as usize;
            let flashing = f.flash > 0 && (f.flash / 4) % 2 == 0;
            for (face, n) in NORMALS.iter().enumerate() {
                let q = face_corners(*cell, face);
                let to_eye = eye - (q[0] + q[2]) * 0.5;
                if to_eye.dot(Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32)) <= 0.0 {
                    continue;
                }
                if flashing {
                    self.overlay(&mut polys, &cam, q, [255, 30, 30, 150], 0.3);
                } else if f.burn > 0 && face == facing {
                    self.overlay(
                        &mut polys,
                        &cam,
                        q,
                        [255, 150, 40, 60 + (f.burn % 20) as u8],
                        0.3,
                    );
                }
            }
        }

        // Highlights: the face being mined, the item being looked at, and
        // with Shift held the whole picture that would be crafted.
        let t = self.target();
        if let Some((c, prev, _)) = t.block {
            let nrm = [prev[0] - c[0], prev[1] - c[1], prev[2] - c[2]];
            if let Some(f) = NORMALS.iter().position(|n| *n == nrm) {
                let a = 50 + self.mining.map_or(0, |(_, p)| (p * 3).min(120)) as u8;
                self.overlay(
                    &mut polys,
                    &cam,
                    face_corners(c, f),
                    [255, 255, 255, a],
                    0.3,
                );
            }
        }
        if let Some((c, _)) = t.item {
            // Shift picks up one item; otherwise the click crafts the whole picture.
            let shift = self.prev & bits::SHIFT != 0;
            let cells = if shift { vec![c] } else { self.cluster(c) };
            for p in cells {
                let (x, y, z) = (p[0] as f32, p[1] as f32 + 0.04, p[2] as f32);
                let q = [
                    Vec3::new(x, y, z),
                    Vec3::new(x + 1., y, z),
                    Vec3::new(x + 1., y, z + 1.),
                    Vec3::new(x, y, z + 1.),
                ];
                let color = if !shift {
                    [255, 200, 40, 110]
                } else {
                    [255, 255, 255, 60]
                };
                // Over the laid item, which is drawn 1.0 in front of the ground.
                self.overlay(&mut polys, &cam, q, color, 1.1);
            }
        }
        polys.sort_by(|a, b| b.0.total_cmp(&a.0));
        draws.extend(polys.into_iter().map(|p| p.1));
        self.hud(&mut draws, &t);
        if self.tick < self.invuln_until && self.tick - self.hurt_at < 12 {
            let a = 110 - (self.tick - self.hurt_at) as u8 * 8;
            draws.push(UiDraw::Rect {
                pos: [0., 0.],
                size: self.view,
                color: [200, 20, 30, a],
            });
        }
        if self.menu != crate::Menu::Closed {
            self.menu_draws(&mut draws);
        }
        UiFrame {
            size: self.view,
            draws,
        }
    }

    fn menu_draws(&self, d: &mut Vec<UiDraw>) {
        let white = [255, 255, 255, 255];
        let gold = [255, 232, 140, 255];
        d.push(UiDraw::Rect {
            pos: [0., 0.],
            size: self.view,
            color: [0, 0, 0, 150],
        });
        let lines: Vec<(String, f32, [u8; 4])> = match self.menu {
            crate::Menu::Settings => {
                let v = self.settings.sensitivity;
                vec![
                    ("Settings".into(), 3.0, gold),
                    (format!("Mouse Sensitivity: {v:.2}x"), 2.0, white),
                    ("Left and Right change it".into(), 1.0, white),
                    ("Esc goes back".into(), 1.0, white),
                ]
            }
            _ => vec![
                ("Paused".into(), 3.0, gold),
                ("Resume (Esc)".into(), 2.0, white),
                ("Save (S)".into(), 2.0, white),
                ("Load (L)".into(), 2.0, white),
                ("Settings (O)".into(), 2.0, white),
                ("Save and Quit (Q)".into(), 2.0, white),
            ],
        };
        let mut y = 70.0;
        for (s, scale, color) in lines {
            let x = (self.view[0] - s.len() as f32 * 6.0 * scale) / 2.0;
            d.push(UiDraw::Text {
                pos: [x, y],
                text: s,
                scale,
                color,
                clip: None,
                style: 0,
            });
            y += 14.0 + 9.0 * scale;
        }
        if self.message.1 > self.tick {
            let x = (self.view[0] - self.message.0.len() as f32 * 6.0) / 2.0;
            d.push(UiDraw::Text {
                pos: [x, y + 10.0],
                text: self.message.0.clone(),
                scale: 1.0,
                color: gold,
                clip: None,
                style: 0,
            });
        }
    }

    fn hud(&self, d: &mut Vec<UiDraw>, t: &crate::Target) {
        let text = |d: &mut Vec<UiDraw>, x: f32, y: f32, s: &str, color: [u8; 4]| {
            d.push(UiDraw::Rect {
                pos: [x - 2., y - 1.],
                size: [s.len() as f32 * 6.0 + 3.0, 10.],
                color: [0, 0, 0, 120],
            });
            d.push(UiDraw::Text {
                pos: [x, y],
                text: s.into(),
                scale: 1.0,
                color,
                clip: None,
                style: 0,
            });
        };
        let white = [255, 255, 255, 255];
        let (cx, cy) = (self.view[0] / 2.0, self.view[1] / 2.0);
        d.push(UiDraw::Rect {
            pos: [cx - 5., cy - 1.],
            size: [10., 2.],
            color: [255, 255, 255, 200],
        });
        d.push(UiDraw::Rect {
            pos: [cx - 1., cy - 5.],
            size: [2., 10.],
            color: [255, 255, 255, 200],
        });
        for i in 0..MAX_HP {
            let on = i < self.player.hp;
            let color = if on {
                [226, 52, 74, 255]
            } else {
                [60, 20, 28, 255]
            };
            d.push(UiDraw::Round {
                pos: [8. + i as f32 * 11., 8.],
                size: [9., 9.],
                radius: 4.0,
                color,
                clip: None,
            });
        }
        let phase = (self.clock() % crate::DAY) as f32 / crate::DAY as f32;
        let clock = format!(
            "Day {}  {}",
            self.clock() / crate::DAY + 1,
            if self.is_night() {
                "Night"
            } else if phase < 0.5 {
                "Day"
            } else {
                "Dusk"
            }
        );
        text(
            d,
            self.view[0] - 8.0 - clock.len() as f32 * 6.0,
            8.,
            &clock,
            white,
        );
        if self.message.1 > self.tick {
            text(d, 8., 24., &self.message.0, [255, 232, 140, 255]);
        }
        if self.tick < 900 {
            for (i, l) in [
                "WASD move, arrows look, Space jump",
                "Left click break or attack, right click place or pick up",
                "Q lays the held item (Shift + Q lays the stack), E and R change item, right click or F eats",
                "Right click a laid item to craft its layout as many times as it goes; Shift + right click picks up",
                "Furnace: item on top, coal or charcoal in the cell under it, the result comes out the front",
            ]
            .iter()
            .enumerate()
            {
                text(d, 8., 44. + i as f32 * 11., l, white);
            }
        }
        let looking = if let Some((c, _)) = t.item {
            let (it, n) = self.ground[&c];
            Some(format!(
                "{} x{n}  (right click: craft, Shift + right click: pick up)",
                it.name()
            ))
        } else {
            t.creature
                .map(|(i, _)| format!("{:?}  hp {}", self.creatures[i].kind, self.creatures[i].hp))
        };
        if let Some(s) = looking {
            text(d, cx - s.len() as f32 * 3.0, cy + 14., &s, white);
        }
        // The recipe book.
        let key = |it: Item| it.name().chars().next().unwrap();
        let mut y = 44.0;
        if self.tick >= 900 {
            text(d, self.view[0] - 190., y, "Recipes (any way round)", white);
            for r in &self.recipes {
                y += 11.0;
                let pic = &r.rows;
                text(
                    d,
                    self.view[0] - 190.,
                    y,
                    &format!("{} = {}", pic.join("/"), r.out.name()),
                    [200, 220, 255, 255],
                );
            }
            for (from, to) in &self.smelting {
                y += 11.0;
                text(
                    d,
                    self.view[0] - 190.,
                    y,
                    &format!("Furnace: {} > {}", from.name(), to.name()),
                    [255, 200, 150, 255],
                );
            }
            let _ = key;
        }
        // The inventory.
        let mut x = 8.0;
        let yb = self.view[1] - 32.0;
        for (slot, it) in self.owned().iter().enumerate() {
            let sel = *it == self.player.sel;
            d.push(UiDraw::Rect {
                pos: [x, yb],
                size: [26., 26.],
                color: if sel {
                    [255, 255, 255, 200]
                } else {
                    [0, 0, 0, 140]
                },
            });
            d.push(UiDraw::Rect {
                pos: [x + 1., yb + 1.],
                size: [24., 24.],
                color: [30, 30, 36, 220],
            });
            let id = self.tex.asset_id(it.tex());
            d.push(UiDraw::Image {
                asset: id,
                pos: [x + 3., yb + 3.],
                size: [20., 20.],
                uv: [0., 0., 1., 1.],
                tint: [255; 4],
                clip: None,
            });
            d.push(UiDraw::Text {
                pos: [x + 14., yb + 17.],
                text: self.count(*it).to_string(),
                scale: 1.0,
                color: white,
                clip: None,
                style: 0,
            });
            if slot < 9 {
                d.push(UiDraw::Text {
                    pos: [x + 3., yb + 3.],
                    text: (slot + 1).to_string(),
                    scale: 1.0,
                    color: [255, 232, 140, 255],
                    clip: None,
                    style: 0,
                });
            }
            x += 28.0;
        }
        if let Some(n) = self.player.inv.get(&self.player.sel).filter(|n| **n > 0) {
            text(
                d,
                x + 4.,
                yb + 8.,
                &format!("{} x{n}", self.player.sel.name()),
                white,
            );
        }
        let _ = dir;
    }
}
