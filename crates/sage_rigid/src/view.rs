//! A first 3D view: bodies as flat-shaded triangles in a [`UiFrame`].
//!
//! The engine has one renderer (the 2D sprite batch). Rather than add a 3D
//! pipeline and shaders, this projects meshes on the CPU into the
//! `UiDraw::Triangle` commands that both the GPU path and the CPU reference
//! already draw. It is a **painter's algorithm**: triangles are sorted back
//! to front by their farthest vertex, which is right for separate convex bodies
//! and wrong for intersecting or concave ones. There is no depth buffer, no
//! textures, no shadows and no clipping against the near plane (a triangle
//! is cut at the near plane). It is a debug and prototyping
//! view; a real 3D renderer (materials, lights, depth) is still to build.

use parry3d::math::Vec3;
use sage_core::host::{UiDraw, UiFrame};

use crate::{Body, Shape};

/// A perspective camera looking at `target`, y up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    /// Vertical field of view in radians.
    pub fov_y: f32,
    /// The frame's size in UI units.
    pub size: [f32; 2],
}

impl Camera {
    fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let fwd = (self.target - self.eye).normalize();
        let right = fwd.cross(Vec3::Y).normalize();
        (right, right.cross(fwd), fwd)
    }

    /// The polygon with the part behind the near plane cut off (the
    /// Sutherland-Hodgman step for one plane), so a floor that passes under
    /// the camera still draws.
    fn clip_near(&self, tri: &Tri) -> Vec<Vec3> {
        let (_, _, fwd) = self.basis();
        let dist = |p: Vec3| (p - self.eye).dot(fwd) - NEAR;
        let mut out = vec![];
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            let (da, db) = (dist(a), dist(b));
            if da >= 0.0 {
                out.push(a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                out.push(a + (b - a) * (da / (da - db)));
            }
        }
        out
    }

    /// The UI position of a world point and its depth, or `None` behind the
    /// camera.
    pub fn project(&self, p: Vec3) -> Option<([f32; 2], f32)> {
        let (right, up, fwd) = self.basis();
        let d = p - self.eye;
        let depth = d.dot(fwd);
        if depth <= NEAR * 0.5 {
            return None;
        }
        let f = 1.0 / (self.fov_y / 2.0).tan();
        let aspect = self.size[0] / self.size[1];
        let x = d.dot(right) / depth * f / aspect;
        let y = d.dot(up) / depth * f;
        Some((
            [
                (x * 0.5 + 0.5) * self.size[0],
                (0.5 - y * 0.5) * self.size[1],
            ],
            depth,
        ))
    }
}

type Tri = [Vec3; 3];

const NEAR: f32 = 0.1;

fn cuboid(h: Vec3) -> Vec<Tri> {
    let c = |x: f32, y: f32, z: f32| Vec3::new(x * h.x, y * h.y, z * h.z);
    // (normal axis, sign) faces, wound counter-clockwise seen from outside.
    let faces: [[Vec3; 4]; 6] = [
        [
            c(1., -1., -1.),
            c(1., 1., -1.),
            c(1., 1., 1.),
            c(1., -1., 1.),
        ],
        [
            c(-1., -1., 1.),
            c(-1., 1., 1.),
            c(-1., 1., -1.),
            c(-1., -1., -1.),
        ],
        [
            c(-1., 1., -1.),
            c(-1., 1., 1.),
            c(1., 1., 1.),
            c(1., 1., -1.),
        ],
        [
            c(-1., -1., 1.),
            c(-1., -1., -1.),
            c(1., -1., -1.),
            c(1., -1., 1.),
        ],
        [
            c(-1., -1., 1.),
            c(1., -1., 1.),
            c(1., 1., 1.),
            c(-1., 1., 1.),
        ],
        [
            c(1., -1., -1.),
            c(-1., -1., -1.),
            c(-1., 1., -1.),
            c(1., 1., -1.),
        ],
    ];
    faces
        .iter()
        .flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]])
        .collect()
}

fn sphere(r: f32) -> Vec<Tri> {
    const RINGS: usize = 8;
    const SEGS: usize = 12;
    let point = |ring: usize, seg: usize| {
        let a = std::f32::consts::PI * ring as f32 / RINGS as f32;
        let b = std::f32::consts::TAU * (seg % SEGS) as f32 / SEGS as f32;
        Vec3::new(a.sin() * b.cos(), a.cos(), a.sin() * b.sin()) * r
    };
    let mut out = vec![];
    for ring in 0..RINGS {
        for seg in 0..SEGS {
            let (p00, p01) = (point(ring, seg), point(ring, seg + 1));
            let (p10, p11) = (point(ring + 1, seg), point(ring + 1, seg + 1));
            if ring > 0 {
                out.push([p00, p10, p01]);
            }
            if ring + 1 < RINGS {
                out.push([p01, p10, p11]);
            }
        }
    }
    out
}

fn shade(color: [u8; 4], lit: f32) -> [u8; 4] {
    let k = 0.35 + 0.65 * lit.clamp(0.0, 1.0);
    [
        (color[0] as f32 * k) as u8,
        (color[1] as f32 * k) as u8,
        (color[2] as f32 * k) as u8,
        color[3],
    ]
}

/// Draws `bodies` (colored by `colors[i]`, `0xRRGGBBAA`; a missing color is
/// gray) as one frame with a sky gradient behind.
pub fn frame(bodies: &[Body], colors: &[u32], cam: &Camera) -> UiFrame {
    let light = Vec3::new(0.4, 1.0, 0.3).normalize();
    let mut tris: Vec<(f32, [[f32; 2]; 3], [u8; 4])> = vec![];
    for (i, b) in bodies.iter().enumerate() {
        let c = colors.get(i).copied().unwrap_or(0x808080ff);
        let base = [(c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, c as u8];
        let mesh = match b.shape {
            Shape::Sphere { radius } => sphere(radius),
            Shape::Cuboid { half } => cuboid(Vec3::from(half)),
        };
        for t in mesh {
            let w = t.map(|p| b.pos + b.rot * p);
            let n = (w[1] - w[0]).cross(w[2] - w[0]).normalize_or_zero();
            let centroid = (w[0] + w[1] + w[2]) / 3.0;
            // Back faces point away from the eye.
            if n.dot(cam.eye - centroid) <= 0.0 {
                continue;
            }
            // The farthest vertex, so a huge floor triangle sorts behind what
            // stands on it (its centroid can be nearer than the objects).
            let depth = w
                .iter()
                .map(|p| (cam.eye - *p).length())
                .fold(0.0, f32::max);
            let poly = cam.clip_near(&w);
            for k in 1..poly.len().saturating_sub(1) {
                let pts = [poly[0], poly[k], poly[k + 1]].map(|p| cam.project(p).unwrap().0);
                tris.push((depth, pts, shade(base, n.dot(light))));
            }
        }
    }
    tris.sort_by(|a, b| b.0.total_cmp(&a.0));
    let sky = |r, g, bl| [r, g, bl, 255];
    let mut draws = vec![UiDraw::Gradient {
        pos: [0.0, 0.0],
        size: cam.size,
        colors: [
            sky(70, 130, 230),
            sky(70, 130, 230),
            sky(190, 224, 250),
            sky(190, 224, 250),
        ],
        clip: None,
    }];
    for (_, pts, color) in tris {
        draws.push(UiDraw::Triangle {
            pts,
            colors: [color; 3],
        });
    }
    UiFrame {
        size: cam.size,
        draws,
    }
}
