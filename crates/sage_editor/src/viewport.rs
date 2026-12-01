//! The scene viewport's model: what it draws and what the pointer does in it.
//!
//! The scene is always a 3D world (design doc 10.1: one 3D world with 2D
//! built on it). The 2D view is that world through an orthographic camera
//! looking down -z at the xy plane, the way Unity's 2D toggle works; the 3D
//! view orbits a perspective camera around the same world. Entities are
//! boxes: a 2D entity is a box seen face on.
//!
//! Nothing here knows about a window or the UI. The host gives it the pointer
//! in view units each tick ([`ScenePointer`]) and shows the [`UiFrame`] it
//! returns, so picking and dragging are tested without either. Drawing is
//! the painter's algorithm on the CPU, like `sage_rigid::view`: right for
//! separate boxes, wrong for ones that pass through each other.

use crate::project::{Mode, Project};
use sage_core::host::{UiDraw, UiFrame};
use sage_scene::{Scene, SceneComponent, SceneEntity, Value};

type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { mul(a, 1.0 / l) } else { a }
}

/// A float field of a component, by name.
fn float(c: &SceneComponent, name: &str) -> Option<f32> {
    c.fields
        .iter()
        .find(|(f, _)| f == name)
        .and_then(|(_, v)| match v {
            Value::F32(x) => Some(*x),
            Value::F64(x) => Some(*x as f32),
            _ => None,
        })
}

/// The position component of an entity: the one named Position, else the
/// first with float `x` and `y` fields. A `z` field, if it has one, is its
/// depth; without one it is on the xy plane.
pub fn position_of(e: &SceneEntity) -> Option<(&SceneComponent, V3)> {
    let mut first = None;
    for c in &e.components {
        if let (Some(x), Some(y)) = (float(c, "x"), float(c, "y")) {
            let p = [x, y, float(c, "z").unwrap_or(0.0)];
            if c.path.ends_with("Position") {
                return Some((c, p));
            }
            first.get_or_insert((c, p));
        }
    }
    first
}

/// Half extents from a component with `hx` and `hy` (or `half_x` and
/// `half_y`), else a small default so everything can be seen and picked.
/// The depth is `hz` (or `half_z`) when there is one, else the smaller of
/// the other two, so a 2D entity is a block in the 3D view.
pub fn half_of(e: &SceneEntity) -> V3 {
    let get = |a: &str, b: &str| {
        e.components
            .iter()
            .find_map(|c| float(c, a).or(float(c, b)))
    };
    let [x, y] = match (get("hx", "half_x"), get("hy", "half_y")) {
        (Some(x), Some(y)) => [x.abs().max(0.5), y.abs().max(0.5)],
        _ => [3.0, 3.0],
    };
    [
        x,
        y,
        get("hz", "half_z").map_or(x.min(y), |z| z.abs().max(0.5)),
    ]
}

/// The component and field names an entity's half extents are in (`hx`
/// and `hy`, or `half_x` and `half_y`), for the scale tool.
pub fn size_fields(e: &SceneEntity) -> Option<(String, [&'static str; 2])> {
    e.components.iter().find_map(|c| {
        [["hx", "hy"], ["half_x", "half_y"]]
            .into_iter()
            .find(|[a, b]| float(c, a).is_some() && float(c, b).is_some())
            .map(|names| (c.path.clone(), names))
    })
}

/// The component an entity's `angle` field (radians about z) is in, and
/// its value: what the rotate tool turns. Entities without one cannot turn.
pub fn angle_of(e: &SceneEntity) -> Option<(String, f32)> {
    e.components
        .iter()
        .find_map(|c| Some((c.path.clone(), float(c, "angle")?)))
}

/// `p` turned by `angle` about z (around the origin).
fn turn(p: V3, angle: f32) -> V3 {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]
}

/// One entity as the viewport sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityBox {
    pub sid: u64,
    /// The component its position is in.
    pub component: String,
    pub center: V3,
    pub half: V3,
    /// Its turn about z, in radians (0 without an `angle` field).
    pub angle: f32,
}

impl EntityBox {
    /// A point given from the box's center in its own frame, in the world.
    fn at(&self, local: V3) -> V3 {
        add(self.center, turn(local, self.angle))
    }
}

/// Every entity with a position, in scene order.
pub fn boxes(scene: &Scene) -> Vec<EntityBox> {
    scene
        .entities
        .iter()
        .filter_map(|e| {
            let (c, center) = position_of(e)?;
            Some(EntityBox {
                sid: e.sid,
                component: c.path.clone(),
                center,
                half: half_of(e),
                angle: angle_of(e).map_or(0.0, |a| a.1),
            })
        })
        .collect()
}

/// The area a 2D game shows: at least 160x90 units from the origin, grown
/// to hold every entity with room around it.
pub fn game_area(scene: &Scene) -> [f32; 2] {
    boxes(scene).iter().fold([160.0f32, 90.0], |s, b| {
        [
            s[0].max(b.center[0] + b.half[0] + 10.0),
            s[1].max(b.center[1] + b.half[1] + 10.0),
        ]
    })
}

const NEAR: f32 = 0.5;
const FOV_Y: f32 = 0.9;

/// The scene view's camera. The same world is seen two ways: `three_d`
/// false is an orthographic camera looking down -z (2D), true a perspective
/// camera orbiting `target` (3D). Presentation only: never saved and never
/// part of the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneCamera {
    pub three_d: bool,
    /// The point the view is centered on.
    pub target: V3,
    /// 3D: the orbit's angles (radians) and the eye's distance from `target`.
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    /// 2D: world units from the view's center to its top edge.
    pub zoom: f32,
}

impl Default for SceneCamera {
    fn default() -> SceneCamera {
        SceneCamera {
            three_d: false,
            target: [80.0, 45.0, 0.0],
            yaw: -0.55,
            pitch: 0.4,
            distance: 170.0,
            zoom: 50.0,
        }
    }
}

impl SceneCamera {
    /// The eye, and its right, up and forward directions.
    fn basis(&self) -> (V3, V3, V3, V3) {
        if !self.three_d {
            let eye = add(self.target, [0.0, 0.0, 1000.0]);
            return (eye, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]);
        }
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        let back = [cp * self.yaw.sin(), sp, cp * self.yaw.cos()];
        let eye = add(self.target, mul(back, self.distance));
        let fwd = mul(back, -1.0);
        let right = norm(cross(fwd, [0.0, 1.0, 0.0]));
        (eye, right, cross(right, fwd), fwd)
    }

    /// View units per world unit at `depth` in front of the eye.
    fn scale(&self, size: [f32; 2], depth: f32) -> f32 {
        if self.three_d {
            size[1] / 2.0 / (FOV_Y / 2.0).tan() / depth
        } else {
            size[1] / 2.0 / self.zoom
        }
    }

    /// Where a world point is in a view of `size` units (y down), and its
    /// depth; `None` behind the eye.
    pub fn project(&self, size: [f32; 2], p: V3) -> Option<([f32; 2], f32)> {
        let (eye, right, up, fwd) = self.basis();
        let d = sub(p, eye);
        let depth = dot(d, fwd);
        if self.three_d && depth < NEAR {
            return None;
        }
        let k = self.scale(size, depth);
        Some((
            [
                size[0] / 2.0 + dot(d, right) * k,
                size[1] / 2.0 - dot(d, up) * k,
            ],
            depth,
        ))
    }

    /// The ray under a point of the view: an origin and a unit direction.
    pub fn ray(&self, size: [f32; 2], at: [f32; 2]) -> (V3, V3) {
        let (eye, right, up, fwd) = self.basis();
        let (nx, ny) = (at[0] - size[0] / 2.0, size[1] / 2.0 - at[1]);
        if self.three_d {
            let f = self.scale(size, 1.0);
            (
                eye,
                norm(add(mul(fwd, f), add(mul(right, nx), mul(up, ny)))),
            )
        } else {
            let k = self.scale(size, 1.0);
            (add(eye, add(mul(right, nx / k), mul(up, ny / k))), fwd)
        }
    }

    /// Turns the 3D orbit (pointer movement in view units).
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.01;
        self.pitch = (self.pitch + dy * 0.01).clamp(-1.5, 1.5);
    }

    /// Slides the view so the world follows the pointer.
    pub fn pan(&mut self, size: [f32; 2], dx: f32, dy: f32) {
        let (_, right, up, _) = self.basis();
        let k = self.scale(size, self.distance);
        self.target = add(self.target, add(mul(right, -dx / k), mul(up, dy / k)));
    }

    /// Zooms in (`notches` > 0) or out.
    pub fn zoom_by(&mut self, notches: f32) {
        let f = 0.85f32.powf(notches);
        self.zoom = (self.zoom * f).clamp(2.0, 5000.0);
        self.distance = (self.distance * f).clamp(5.0, 10000.0);
    }

    /// Centers a view of `size` on `boxes` with everything in sight.
    pub fn frame(&mut self, size: [f32; 2], boxes: &[EntityBox], area: [f32; 2]) {
        let (mut lo, mut hi) = ([0.0f32, 0.0, 0.0], [area[0], area[1], 0.0]);
        for b in boxes {
            for i in 0..3 {
                lo[i] = lo[i].min(b.center[i] - b.half[i]);
                hi[i] = hi[i].max(b.center[i] + b.half[i]);
            }
        }
        self.target = mul(add(lo, hi), 0.5);
        let aspect = size[0] / size[1].max(1.0);
        let half = ((hi[0] - lo[0]) / 2.0 / aspect).max((hi[1] - lo[1]) / 2.0) * 1.1;
        self.zoom = half.max(4.0);
        self.distance = (half / (FOV_Y / 2.0).tan() * 1.4).max(20.0);
    }
}

/// The nearest entity under a point of the view: where along the ray it
/// was hit, and the box.
pub fn pick(scene: &Scene, cam: &SceneCamera, size: [f32; 2], at: [f32; 2]) -> Option<EntityBox> {
    let (wo, wd) = cam.ray(size, at);
    let mut best: Option<(f32, EntityBox)> = None;
    for b in boxes(scene) {
        // The ray in the box's own frame (it may be turned about z).
        let o = turn(sub(wo, b.center), -b.angle);
        let d = turn(wd, -b.angle);
        // The slab test: where the ray is inside the box on every axis.
        let (mut t0, mut t1) = (f32::MIN, f32::MAX);
        for i in 0..3 {
            let (lo, hi) = (-b.half[i], b.half[i]);
            if d[i].abs() < 1e-6 {
                if o[i] < lo || o[i] > hi {
                    t1 = f32::MIN;
                }
                continue;
            }
            let (a, c) = ((lo - o[i]) / d[i], (hi - o[i]) / d[i]);
            t0 = t0.max(a.min(c));
            t1 = t1.min(a.max(c));
        }
        // Later entities are drawn over earlier ones at the same depth.
        if t0 <= t1 && t1 >= 0.0 && best.as_ref().is_none_or(|(t, _)| t0 <= *t) {
            best = Some((t0, b));
        }
    }
    best.map(|(_, b)| b)
}

/// Where the ray under `at` meets the plane z = `z`, if it does.
fn on_plane(cam: &SceneCamera, size: [f32; 2], at: [f32; 2], z: f32) -> Option<V3> {
    let (o, d) = cam.ray(size, at);
    if d[2].abs() < 1e-4 {
        return None;
    }
    let t = (z - o[2]) / d[2];
    (t >= 0.0).then(|| add(o, mul(d, t)))
}

// ---- drawing -------------------------------------------------------------------------------

/// Colors (`0xRRGGBBAA`) of the scene view.
pub mod colors {
    pub const BACK_2D: u32 = 0x303033ff;
    pub const SKY_TOP: u32 = 0x2b3140ff;
    pub const SKY_LOW: u32 = 0x5a6274ff;
    pub const GRID: u32 = 0xffffff16;
    pub const GRID_MAJOR: u32 = 0xffffff30;
    pub const AXIS_X: u32 = 0xe8505aff;
    pub const AXIS_Y: u32 = 0x8ad24aff;
    pub const AXIS_Z: u32 = 0x4f8ff0ff;
    pub const AREA: u32 = 0xb59cffc0;
    pub const SELECTED: u32 = 0xf28c28ff;
    /// Entities, picked by StableId so each keeps its color.
    pub const BODIES: [u32; 6] = [
        0x8a9bb5ff, 0xb59a7aff, 0x7fb09aff, 0xa98fbcff, 0xc0a75fff, 0x7aa7c0ff,
    ];
}

fn rgba(c: u32) -> [u8; 4] {
    c.to_be_bytes()
}

fn shade(c: u32, lit: f32) -> [u8; 4] {
    let [r, g, b, a] = rgba(c);
    let k = 0.45 + 0.55 * lit.clamp(0.0, 1.0);
    [
        (r as f32 * k) as u8,
        (g as f32 * k) as u8,
        (b as f32 * k) as u8,
        a,
    ]
}

/// A line between two view points, `width` units thick.
fn line(out: &mut Vec<UiDraw>, a: [f32; 2], b: [f32; 2], width: f32, color: [u8; 4]) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1e-3 {
        return;
    }
    let (nx, ny) = (-dy / l * width / 2.0, dx / l * width / 2.0);
    out.push(UiDraw::Quad {
        pts: [
            [a[0] + nx, a[1] + ny],
            [b[0] + nx, b[1] + ny],
            [b[0] - nx, b[1] - ny],
            [a[0] - nx, a[1] - ny],
        ],
        color,
    });
}

/// The view picture's parts that need the camera.
struct Painter<'a> {
    cam: &'a SceneCamera,
    size: [f32; 2],
    out: Vec<UiDraw>,
}

impl Painter<'_> {
    /// A world-space line, cut where it passes behind the eye.
    fn line3(&mut self, mut a: V3, mut b: V3, width: f32, color: u32) {
        if self.cam.three_d {
            let (eye, _, _, fwd) = self.cam.basis();
            let (da, db) = (dot(sub(a, eye), fwd) - NEAR, dot(sub(b, eye), fwd) - NEAR);
            if da < 0.0 && db < 0.0 {
                return;
            }
            let cut = |p: V3, q: V3, dp: f32, dq: f32| add(p, mul(sub(q, p), dp / (dp - dq)));
            if da < 0.0 {
                a = cut(a, b, da, db);
            } else if db < 0.0 {
                b = cut(b, a, db, da);
            }
        }
        if let (Some((pa, _)), Some((pb, _))) = (
            self.cam.project(self.size, a),
            self.cam.project(self.size, b),
        ) {
            line(&mut self.out, pa, pb, width, rgba(color));
        }
    }

    fn text(&mut self, at: [f32; 2], text: &str, color: u32) {
        self.out.push(UiDraw::Text {
            pos: at,
            text: text.into(),
            scale: 1.0,
            color: rgba(color),
            clip: None,
            style: 0,
        });
    }

    fn background(&mut self) {
        let [w, h] = self.size;
        if self.cam.three_d {
            let (top, low) = (rgba(colors::SKY_TOP), rgba(colors::SKY_LOW));
            self.out.push(UiDraw::Gradient {
                pos: [0.0, 0.0],
                size: [w, h],
                colors: [top, top, low, low],
                clip: None,
            });
        } else {
            self.out.push(UiDraw::Rect {
                pos: [0.0, 0.0],
                size: [w, h],
                color: rgba(colors::BACK_2D),
            });
        }
    }

    /// Grid lines `step` apart, every tenth one stronger: on the xy plane
    /// in 2D (what the game shows) and on the floor (xz) in 3D.
    fn grid(&mut self) {
        let (step, reach, center) = if self.cam.three_d {
            let step = if self.cam.distance > 120.0 { 10.0 } else { 1.0 };
            (
                step,
                (self.cam.distance * 1.5 / step).ceil() * step,
                [self.cam.target[0], self.cam.target[2]],
            )
        } else {
            let step = if self.cam.zoom > 25.0 { 10.0 } else { 1.0 };
            let reach = self.cam.zoom * self.size[0] / self.size[1].max(1.0) + step;
            (
                step,
                (reach / step).ceil() * step,
                [self.cam.target[0], self.cam.target[1]],
            )
        };
        let snap = |v: f32| (v / step).round() * step;
        let (cx, cy) = (snap(center[0]), snap(center[1]));
        let n = (reach / step) as i32;
        let point = |u: f32, v: f32| {
            if self.cam.three_d {
                [u, 0.0, v]
            } else {
                [u, v, 0.0]
            }
        };
        for i in -n..=n {
            let (u, v) = (cx + i as f32 * step, cy + i as f32 * step);
            let major = |x: f32| (x / (step * 10.0)).fract().abs() < 1e-3;
            for (a, b, m) in [
                (point(u, cy - reach), point(u, cy + reach), major(u)),
                (point(cx - reach, v), point(cx + reach, v), major(v)),
            ] {
                let color = if m { colors::GRID_MAJOR } else { colors::GRID };
                self.line3(a, b, 1.0, color);
            }
        }
        // The axes through the origin, as in every editor: x red, y green, z blue.
        let r = reach * 2.0;
        self.line3([-r, 0.0, 0.0], [r, 0.0, 0.0], 1.0, colors::AXIS_X);
        if self.cam.three_d {
            self.line3([0.0, 0.0, -r], [0.0, 0.0, r], 1.0, colors::AXIS_Z);
            self.line3([0.0, 0.0, 0.0], [0.0, r, 0.0], 1.0, colors::AXIS_Y);
        } else {
            self.line3([0.0, -r, 0.0], [0.0, r, 0.0], 1.0, colors::AXIS_Y);
        }
    }

    /// The outline of what the game shows, like Godot's 2D viewport frame.
    fn area(&mut self, area: [f32; 2]) {
        let c = [
            [0.0, 0.0, 0.0],
            [area[0], 0.0, 0.0],
            [area[0], area[1], 0.0],
            [0.0, area[1], 0.0],
        ];
        for i in 0..4 {
            self.line3(c[i], c[(i + 1) % 4], 1.0, colors::AREA);
        }
    }

    /// The boxes, back to front, lit from above.
    fn bodies(&mut self, boxes: &[EntityBox]) {
        let (eye, _, _, fwd) = self.cam.basis();
        let light = norm([0.35, 0.8, 0.5]);
        let mut faces: Vec<(f32, [V3; 4], [u8; 4])> = vec![];
        for b in boxes {
            let color = colors::BODIES[(b.sid % colors::BODIES.len() as u64) as usize];
            for axis in 0..3 {
                for sign in [-1.0f32, 1.0] {
                    let mut local_n = [0.0; 3];
                    local_n[axis] = sign;
                    let n = turn(local_n, b.angle);
                    let local_face = [
                        local_n[0] * b.half[0],
                        local_n[1] * b.half[1],
                        local_n[2] * b.half[2],
                    ];
                    let face_center = b.at(local_face);
                    // Back faces point away from the eye (in 2D, from the view).
                    let toward = if self.cam.three_d {
                        sub(eye, face_center)
                    } else {
                        mul(fwd, -1.0)
                    };
                    if dot(n, toward) <= 0.0 {
                        continue;
                    }
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let corner = |su: f32, sv: f32| {
                        let mut p = local_face;
                        p[u] += su * b.half[u];
                        p[v] += sv * b.half[v];
                        b.at(p)
                    };
                    let quad = [
                        corner(-1., -1.),
                        corner(1., -1.),
                        corner(1., 1.),
                        corner(-1., 1.),
                    ];
                    let depth = quad
                        .iter()
                        .map(|p| dot(sub(*p, eye), fwd))
                        .fold(f32::MIN, f32::max);
                    // In 2D the face toward the view is lit fully.
                    let lit = if self.cam.three_d { dot(n, light) } else { 1.0 };
                    faces.push((depth, quad, shade(color, lit)));
                }
            }
        }
        faces.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, quad, color) in faces {
            let pts: Option<Vec<[f32; 2]>> = quad
                .iter()
                .map(|p| self.cam.project(self.size, *p).map(|q| q.0))
                .collect();
            if let Some(p) = pts {
                self.out.push(UiDraw::Quad {
                    pts: [p[0], p[1], p[2], p[3]],
                    color,
                });
            }
        }
    }

    /// The selected entity: its outline and a move gizmo of three arrows
    /// (two in 2D) that keep their size on screen.
    fn selected(&mut self, b: &EntityBox, tool: Tool) {
        let c = b.center;
        let h = b.half;
        for i in 0..3 {
            let (u, v) = ((i + 1) % 3, (i + 2) % 3);
            for (su, sv) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let mut a = [0.0; 3];
                a[u] = su * h[u];
                a[v] = sv * h[v];
                let (mut p, mut q) = (a, a);
                p[i] -= h[i];
                q[i] += h[i];
                self.line3(b.at(p), b.at(q), 1.5, colors::SELECTED);
            }
        }
        let Some((_, depth)) = self.cam.project(self.size, c) else {
            return;
        };
        let len = 26.0 / self.cam.scale(self.size, depth.max(NEAR));
        if tool == Tool::Rotate {
            // A ring about z, as Unity and Godot draw their rotate handle.
            let ring = |k: usize| {
                let a = k as f32 / 32.0 * std::f32::consts::TAU;
                add(c, [a.cos() * len, a.sin() * len, 0.0])
            };
            for k in 0..32 {
                self.line3(ring(k), ring(k + 1), 2.0, colors::AXIS_Z);
            }
            self.line3(c, b.at([len, 0.0, 0.0]), 1.5, colors::AXIS_Z);
            return;
        }
        let mut arrows = vec![
            ([1.0, 0.0, 0.0], colors::AXIS_X),
            ([0.0, 1.0, 0.0], colors::AXIS_Y),
        ];
        if self.cam.three_d {
            arrows.push(([0.0, 0.0, 1.0], colors::AXIS_Z));
        }
        for (dir, color) in arrows {
            let tip = add(c, mul(dir, len));
            self.line3(c, tip, 2.0, color);
            if let (Some((a, _)), Some((t, _))) = (
                self.cam.project(self.size, c),
                self.cam.project(self.size, tip),
            ) {
                let (dx, dy) = (t[0] - a[0], t[1] - a[1]);
                let l = (dx * dx + dy * dy).sqrt().max(1e-3);
                let (ux, uy) = (dx / l, dy / l);
                if tool == Tool::Scale {
                    // The scale tool's handles are squares, as in Unity.
                    self.out.push(UiDraw::Rect {
                        pos: [t[0] - 3.0, t[1] - 3.0],
                        size: [6.0, 6.0],
                        color: rgba(color),
                    });
                    continue;
                }
                self.out.push(UiDraw::Triangle {
                    pts: [
                        [t[0] + ux * 6.0, t[1] + uy * 6.0],
                        [t[0] - uy * 3.5, t[1] + ux * 3.5],
                        [t[0] + uy * 3.5, t[1] - ux * 3.5],
                    ],
                    colors: [rgba(color); 3],
                });
            }
        }
        let center = self.cam.project(self.size, c).unwrap().0;
        self.out.push(UiDraw::Round {
            pos: [center[0] - 2.5, center[1] - 2.5],
            size: [5.0, 5.0],
            radius: 2.5,
            color: rgba(0xffffffff),
            clip: None,
        });
    }

    /// The view's name in the top-left corner and, in 3D, which way the
    /// axes point in the top-right one.
    fn overlay(&mut self, playing: bool) {
        let name = match (self.cam.three_d, playing) {
            (true, false) => "Perspective",
            (false, false) => "2D",
            (true, true) => "Perspective (game running)",
            (false, true) => "2D (game running)",
        };
        self.text([6.0, 4.0], name, 0xdcdcdcff);
        if !self.cam.three_d {
            return;
        }
        let (_, right, up, _) = self.cam.basis();
        let o = [self.size[0] - 22.0, 22.0];
        self.out.push(UiDraw::Round {
            pos: [o[0] - 18.0, o[1] - 18.0],
            size: [36.0, 36.0],
            radius: 18.0,
            color: [0, 0, 0, 60],
            clip: None,
        });
        for (axis, color, label) in [
            ([1.0, 0.0, 0.0], colors::AXIS_X, "X"),
            ([0.0, 1.0, 0.0], colors::AXIS_Y, "Y"),
            ([0.0, 0.0, 1.0], colors::AXIS_Z, "Z"),
        ] {
            let t = [o[0] + dot(axis, right) * 13.0, o[1] - dot(axis, up) * 13.0];
            line(&mut self.out, o, t, 1.5, rgba(color));
            self.text([t[0] - 2.5, t[1] - 4.5], label, color);
        }
    }
}

/// What the scene viewport shows: `scene` through `cam` in a view of `size`
/// units, the `selected` entity marked.
pub fn picture(
    scene: &Scene,
    selected: Option<u64>,
    cam: &SceneCamera,
    size: [f32; 2],
    playing: bool,
    tool: Tool,
) -> UiFrame {
    let mut p = Painter {
        cam,
        size,
        out: vec![],
    };
    let boxes = boxes(scene);
    p.background();
    p.grid();
    p.area(game_area(scene));
    p.bodies(&boxes);
    if let Some(b) = boxes.iter().find(|b| Some(b.sid) == selected) {
        p.selected(b, tool);
    }
    p.overlay(playing);
    UiFrame { size, draws: p.out }
}

/// What the game's own camera shows, for the Game tab: the game's area
/// face on and fitted into `size`, with no grid, gizmos or selection.
pub fn game_picture(scene: &Scene, size: [f32; 2]) -> UiFrame {
    let area = game_area(scene);
    let aspect = size[0] / size[1].max(1.0);
    let cam = SceneCamera {
        three_d: false,
        target: [area[0] / 2.0, area[1] / 2.0, 0.0],
        zoom: (area[1] / 2.0).max(area[0] / 2.0 / aspect),
        ..SceneCamera::default()
    };
    let mut p = Painter {
        cam: &cam,
        size,
        out: vec![UiDraw::Rect {
            pos: [0.0, 0.0],
            size,
            color: [12, 12, 14, 255],
        }],
    };
    // The game's area itself is the screen: lit, everything else dark.
    let (a, _) = cam.project(size, [0.0, area[1], 0.0]).unwrap();
    let (b, _) = cam.project(size, [area[0], 0.0, 0.0]).unwrap();
    p.out.push(UiDraw::Rect {
        pos: a,
        size: [b[0] - a[0], b[1] - a[1]],
        color: rgba(colors::BACK_2D),
    });
    p.bodies(&boxes(scene));
    UiFrame { size, draws: p.out }
}

/// The pointer over the scene viewport for one tick, in view units (y
/// down, the view `size` big).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScenePointer {
    pub at: [f32; 2],
    pub size: [f32; 2],
    /// The pointer is inside the viewport.
    pub over: bool,
    /// The primary button is held.
    pub down: bool,
    /// The secondary (orbit in 3D, pan in 2D) and middle (pan) buttons.
    pub secondary: bool,
    pub middle: bool,
    /// Wheel notches this tick (zoom).
    pub wheel: f32,
}

#[derive(Clone, Debug)]
struct Grab {
    sid: u64,
    component: String,
    /// Where on the entity it was picked up, from its center.
    offset: [f32; 2],
    z: f32,
    center: [f32; 2],
    /// With the scale tool: what is being resized.
    scale: Option<ScaleGrab>,
    /// With the rotate tool: the angle's component, the angle when the
    /// drag began, and the pointer's bearing from the center then.
    turn: Option<(String, f32, f32)>,
}

/// What a drag in the scene view does to the entity under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Move,
    /// Changes its half extents (`hx`, `hy`).
    Scale,
    /// Turns it about z (its `angle` field).
    Rotate,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Move => "move",
            Tool::Scale => "scale",
            Tool::Rotate => "rotate",
        }
    }

    pub fn parse(name: &str) -> Option<Tool> {
        [Tool::Move, Tool::Scale, Tool::Rotate]
            .into_iter()
            .find(|t| t.name() == name)
    }
}

/// A scale drag: the size component, its two field names, the half extents
/// and the point where the drag began.
#[derive(Clone, Debug)]
struct ScaleGrab {
    path: String,
    names: [&'static str; 2],
    half: [f32; 2],
    start: [f32; 2],
}

/// Click to select, drag to move on the entity's own plane (z stays). A
/// drag is one undo step. The other buttons and the wheel move the camera.
#[derive(Clone, Debug)]
pub struct SceneView {
    /// Dragged entities land on multiples of this many units: whole units by
    /// default, which is what a pixel-perfect 2D game wants (design doc
    /// 10.1). 0 leaves them where the pointer put them, to a tenth of a unit.
    pub snap: f32,
    pub camera: SceneCamera,
    /// The view's size in view units, from the last pointer.
    pub size: [f32; 2],
    grab: Option<Grab>,
    was_down: bool,
    /// Where the pointer was last tick while moving the camera.
    look: Option<[f32; 2]>,
    /// The pointer's last place over the view (for drops onto it).
    pub hover: Option<[f32; 2]>,
    /// The view was framed at its real size (the first pointer brings it).
    pub framed: bool,
    /// What a drag does: move, scale or rotate.
    pub tool: Tool,
}

impl Default for SceneView {
    fn default() -> SceneView {
        SceneView {
            snap: 1.0,
            camera: SceneCamera::default(),
            size: [320.0, 180.0],
            grab: None,
            was_down: false,
            look: None,
            hover: None,
            framed: false,
            tool: Tool::Move,
        }
    }
}

impl SceneView {
    fn snapped(&self, v: f32) -> String {
        if self.snap > 0.0 {
            format!("{:.1}", (v / self.snap).round() * self.snap)
        } else {
            format!("{v:.1}")
        }
    }

    /// The entity under a point of the view, and the point on the xy plane
    /// (z = 0) under it: where a dropped prefab lands.
    pub fn under(&self, scene: &Scene, at: [f32; 2]) -> (Option<u64>, Option<[f32; 2]>) {
        let hit = pick(scene, &self.camera, self.size, at).map(|b| b.sid);
        let ground = on_plane(&self.camera, self.size, at, 0.0).map(|p| [p[0], p[1]]);
        (hit, ground)
    }

    /// One tick of the pointer. Returns whether the selection changed (the
    /// views need rebuilding even if the document did not; the picture is
    /// redrawn every tick anyway). The
    /// viewport only edits in edit mode: while playing, the pointer looks.
    pub fn pointer(&mut self, project: &mut Project, p: ScenePointer) -> bool {
        if p.size[0] > 0.0 && p.size[1] > 0.0 {
            self.size = p.size;
        }
        self.hover = p.over.then_some(p.at);
        let mut changed = false;
        if p.over && p.wheel != 0.0 {
            self.camera.zoom_by(p.wheel);
        }
        if (p.secondary || p.middle) && (p.over || self.look.is_some()) {
            if let Some(last) = self.look {
                let (dx, dy) = (p.at[0] - last[0], p.at[1] - last[1]);
                if p.secondary && self.camera.three_d {
                    self.camera.orbit(dx, dy);
                } else {
                    self.camera.pan(self.size, dx, dy);
                }
            }
            self.look = Some(p.at);
        } else {
            self.look = None;
        }
        if p.over && p.down && !self.was_down && project.mode == Mode::Edit {
            let hit = pick(&project.doc.scene, &self.camera, self.size, p.at);
            project.doc.select(hit.as_ref().map(|h| h.sid));
            let scene = &project.doc.scene;
            self.grab = hit.and_then(|b| {
                let at = on_plane(&self.camera, self.size, p.at, b.center[2])?;
                let e = scene.entities.iter().find(|e| e.sid == b.sid)?;
                let turn = (self.tool == Tool::Rotate)
                    .then(|| angle_of(e))
                    .flatten()
                    .map(|(path, angle)| {
                        (
                            path,
                            angle,
                            (at[1] - b.center[1]).atan2(at[0] - b.center[0]),
                        )
                    });
                let scale = if self.tool == Tool::Scale {
                    let (path, names) = size_fields(e)?;
                    Some(ScaleGrab {
                        path,
                        names,
                        half: [b.half[0], b.half[1]],
                        start: [at[0], at[1]],
                    })
                } else {
                    None
                };
                Some(Grab {
                    sid: b.sid,
                    component: b.component,
                    offset: [at[0] - b.center[0], at[1] - b.center[1]],
                    z: b.center[2],
                    center: [b.center[0], b.center[1]],
                    scale,
                    turn,
                })
            });
            changed = true;
        }
        if p.down {
            if let Some(g) = &self.grab
                && let Some(at) = on_plane(&self.camera, self.size, p.at, g.z)
            {
                // A refused edit (the entity was deleted under the pointer)
                // simply does not happen.
                if let Some((path, angle, bearing)) = &g.turn {
                    // Turned by how far the pointer went around the center;
                    // with snapping on, in steps of 15 degrees.
                    let now = (at[1] - g.center[1]).atan2(at[0] - g.center[0]);
                    let mut a = angle + (now - bearing);
                    if self.snap > 0.0 {
                        let step = 15f32.to_radians();
                        a = (a / step).round() * step;
                    }
                    let _ = project
                        .doc
                        .set_fields(g.sid, path, &[("angle", &format!("{a:.4}"))]);
                } else if self.tool == Tool::Rotate {
                    // Nothing to turn: an entity without an angle stays put.
                } else if let Some(ScaleGrab {
                    path,
                    names: [fx, fy],
                    half,
                    start,
                }) = &g.scale
                {
                    // Each half extent grows by how much farther from the
                    // center the pointer is than where the drag began.
                    let grow = |i: usize| {
                        let d = (at[i] - g.center[i]).abs() - (start[i] - g.center[i]).abs();
                        (half[i] + d).max(0.5)
                    };
                    let (hx, hy) = (self.snapped(grow(0)), self.snapped(grow(1)));
                    let _ = project.doc.set_fields(g.sid, path, &[(fx, &hx), (fy, &hy)]);
                } else {
                    let x = self.snapped(at[0] - g.offset[0]);
                    let y = self.snapped(at[1] - g.offset[1]);
                    let _ = project
                        .doc
                        .set_fields(g.sid, &g.component, &[("x", &x), ("y", &y)]);
                }
            }
        } else if self.was_down {
            project.doc.end_gesture();
            self.grab = None;
        }
        self.was_down = p.down;
        changed
    }
}
