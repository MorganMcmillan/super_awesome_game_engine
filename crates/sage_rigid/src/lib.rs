//! A small deterministic 3D rigid-body solver (design doc 8.1, M6).
//!
//! Design doc 8.1 says a solver that owns its own world cannot be rewound
//! exactly, and no mainstream engine runs on the user's own component arrays.
//! So this one does: all of its state is the [`Body`] rows the caller gives
//! it. Between steps it keeps nothing (no warm-start cache, no hidden
//! contact list), and sleeping is a field of the body. Snapshot the rows and
//! the solver is snapshotted. 2D is this solver with the z axis and the
//! rotations about x and y locked ([`Body::planar`]).
//!
//! Contacts come from parry3d (`contact_manifolds`, the same crate as the
//! collision module). The solver is sequential impulses: velocities
//! integrate, contacts are found, constraints are solved in a fixed order
//! (pair order, then point order) for a fixed number of iterations, and then
//! positions integrate. Contact pairs are found by a sweep over the x axis,
//! so the work is near-linear for spread-out bodies.
//!
//! **Determinism:** no threads, no hash maps, no clocks. The caller must pass
//! the bodies sorted by `StableId` (their index is the tie-break everywhere).
//! Plain `f32` arithmetic (and `glam`'s `sin`/`cos`) gives identical results
//! on one machine and build; **cross-platform bit equality is not verified.**
//!
//! Limits: spheres and boxes only; no joints; no continuous collision (a body
//! faster than its own size per tick can tunnel; the speculative contact
//! margin catches most thin-floor cases); a stack of ten boxes is stable, a
//! tall one is not promised.

pub mod ecs;
pub mod view;

use parry3d::math::{Pose3, Rot3, Vec3};
use parry3d::query::{ContactManifold, DefaultQueryDispatcher, PersistentQueryDispatcher};
use parry3d::shape::{Ball, Cuboid, Shape as ParryShape};

/// What a body is shaped like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Sphere {
        radius: f32,
    },
    /// Half extents along the body's own axes.
    Cuboid {
        half: [f32; 3],
    },
}

impl Shape {
    /// The radius of a sphere around the shape, for the sweep.
    fn bound(&self) -> f32 {
        match *self {
            Shape::Sphere { radius } => radius,
            Shape::Cuboid { half } => Vec3::from(half).length(),
        }
    }
}

/// One row of the solver's table. All fields are plain data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub pos: Vec3,
    pub rot: Rot3,
    pub lin: Vec3,
    pub ang: Vec3,
    /// 0 for a body that never moves (the floor).
    pub inv_mass: f32,
    /// The inverse inertia about the body's own axes (diagonal).
    pub inv_inertia: Vec3,
    pub shape: Shape,
    pub restitution: f32,
    pub friction: f32,
    /// A planar body keeps z, and spins only about z (2D on the 3D solver).
    pub planar: bool,
    /// Ticks spent nearly still.
    pub rest: u32,
    pub asleep: bool,
}

impl Body {
    /// A body that never moves.
    pub fn fixed(pos: Vec3, shape: Shape) -> Body {
        Body {
            pos,
            rot: Rot3::IDENTITY,
            lin: Vec3::ZERO,
            ang: Vec3::ZERO,
            inv_mass: 0.0,
            inv_inertia: Vec3::ZERO,
            shape,
            restitution: 0.0,
            friction: 0.5,
            planar: false,
            rest: 0,
            asleep: false,
        }
    }

    /// A body of the given mass; inertia is that of a solid sphere or box.
    pub fn dynamic(pos: Vec3, shape: Shape, mass: f32) -> Body {
        let inertia = match shape {
            Shape::Sphere { radius } => Vec3::splat(0.4 * mass * radius * radius),
            Shape::Cuboid { half: [x, y, z] } => Vec3::new(
                mass / 3.0 * (y * y + z * z),
                mass / 3.0 * (x * x + z * z),
                mass / 3.0 * (x * x + y * y),
            ),
        };
        Body {
            inv_mass: 1.0 / mass,
            inv_inertia: Vec3::ONE / inertia,
            ..Body::fixed(pos, shape)
        }
    }

    /// Whether the solver may move it this tick.
    fn live(&self) -> bool {
        self.inv_mass > 0.0 && !self.asleep
    }

    fn world_inv_inertia(&self, v: Vec3) -> Vec3 {
        let local = self.rot.inverse() * v;
        self.rot * (local * self.inv_inertia)
    }

    fn velocity_at(&self, r: Vec3) -> Vec3 {
        self.lin + self.ang.cross(r)
    }

    fn pose(&self) -> Pose3 {
        Pose3::from_parts(self.pos, self.rot)
    }
}

/// The numbers of a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub dt: f32,
    pub gravity: Vec3,
    pub iterations: u32,
    /// Overlap that is tolerated (and not pushed out), for resting contacts.
    pub slop: f32,
    /// How much of the remaining overlap one tick pushes out (0 to 1).
    pub push_out: f32,
    /// Contacts this close, not yet touching, still constrain the approach.
    pub margin: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    /// A bounce needs at least this approach speed.
    pub bounce_threshold: f32,
    /// A body slower than this (linear, and angular times its size) rests.
    pub sleep_speed: f32,
    /// Ticks of rest before a body falls asleep.
    pub sleep_ticks: u32,
}

impl Default for Params {
    fn default() -> Params {
        Params {
            dt: 1.0 / 60.0,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            iterations: 24,
            slop: 0.005,
            push_out: 0.2,
            margin: 0.02,
            linear_damping: 0.05,
            angular_damping: 0.1,
            bounce_threshold: 1.0,
            sleep_speed: 0.05,
            sleep_ticks: 30,
        }
    }
}

/// One touching pair seen in a step, for rules (a sound, damage). `a < b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub a: usize,
    pub b: usize,
    /// The strongest normal impulse of the pair's points this tick.
    pub impulse: f32,
}

struct Point {
    a: usize,
    b: usize,
    normal: Vec3,
    tangents: [Vec3; 2],
    ra: Vec3,
    rb: Vec3,
    /// The speed along the normal the solver must reach (>= this).
    target: f32,
    normal_mass: f32,
    tangent_mass: [f32; 2],
    friction: f32,
    pre_vn: f32,
    sum_n: f32,
    sum_t: [f32; 2],
}

fn tangents(n: Vec3) -> [Vec3; 2] {
    let t1 = if n.x.abs() < 0.57 {
        Vec3::X.cross(n)
    } else {
        Vec3::Y.cross(n)
    }
    .normalize();
    [t1, n.cross(t1)]
}

fn apply(bodies: &mut [Body], p: &Point, impulse: Vec3) {
    let (a, b) = (p.a, p.b);
    if bodies[a].live() {
        let body = &mut bodies[a];
        body.lin -= impulse * body.inv_mass;
        body.ang -= body.world_inv_inertia(p.ra.cross(impulse));
    }
    if bodies[b].live() {
        let body = &mut bodies[b];
        body.lin += impulse * body.inv_mass;
        body.ang += body.world_inv_inertia(p.rb.cross(impulse));
    }
}

fn effective_mass(bodies: &[Body], p: &Point, dir: Vec3) -> f32 {
    let mut k = 0.0;
    for (i, r) in [(p.a, p.ra), (p.b, p.rb)] {
        let body = &bodies[i];
        if body.live() {
            let rn = r.cross(dir);
            k += body.inv_mass + rn.dot(body.world_inv_inertia(rn));
        }
    }
    if k > 0.0 { 1.0 / k } else { 0.0 }
}

/// Pairs whose bounding spheres overlap (grown by `margin`), by a sweep on
/// x. Pairs of two bodies that cannot move are skipped. Sorted `(a, b)`.
fn candidate_pairs(bodies: &[Body], margin: f32) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..bodies.len()).collect();
    let low = |i: usize| bodies[i].pos.x - bodies[i].shape.bound() - margin;
    order.sort_by(|&i, &j| low(i).total_cmp(&low(j)).then(i.cmp(&j)));
    let mut pairs = vec![];
    for (k, &i) in order.iter().enumerate() {
        let high = bodies[i].pos.x + bodies[i].shape.bound() + margin;
        for &j in &order[k + 1..] {
            if low(j) > high {
                break;
            }
            if !bodies[i].live() && !bodies[j].live() {
                continue;
            }
            let reach = bodies[i].shape.bound() + bodies[j].shape.bound() + margin;
            if bodies[i].pos.distance_squared(bodies[j].pos) <= reach * reach {
                pairs.push((i.min(j), i.max(j)));
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

fn manifold_points(a: &Body, b: &Body, margin: f32) -> Vec<(Vec3, Vec3, f32)> {
    fn shape(s: &Shape) -> Box<dyn ParryShape> {
        match *s {
            Shape::Sphere { radius } => Box::new(Ball::new(radius)),
            Shape::Cuboid { half } => Box::new(Cuboid::new(Vec3::from(half))),
        }
    }
    let (pa, pb) = (a.pose(), b.pose());
    let pos12 = pa.inverse() * pb;
    let mut manifolds: Vec<ContactManifold<(), ()>> = vec![];
    let _ = DefaultQueryDispatcher.contact_manifolds(
        &pos12,
        shape(&a.shape).as_ref(),
        shape(&b.shape).as_ref(),
        margin,
        &mut manifolds,
        &mut None,
    );
    let mut out = vec![];
    for m in &manifolds {
        let normal = (pa.rotation * m.local_n1).normalize_or_zero();
        if normal == Vec3::ZERO {
            continue;
        }
        for c in &m.points {
            let on_a = pa.transform_point(c.local_p1);
            let on_b = pb.transform_point(c.local_p2);
            out.push(((on_a + on_b) * 0.5, normal, c.dist));
        }
    }
    out
}

#[allow(clippy::needless_range_loop)] // the loops borrow `bodies` and `points[k]` together
/// Advances every body by one tick. Returns the touching pairs, sorted.
pub fn step(bodies: &mut [Body], params: &Params) -> Vec<Touch> {
    let dt = params.dt;
    // 1. forces
    for b in bodies.iter_mut().filter(|b| b.live()) {
        b.lin += params.gravity * dt;
        b.lin /= 1.0 + params.linear_damping * dt;
        b.ang /= 1.0 + params.angular_damping * dt;
        lock_planar(b);
    }
    // 2. contacts
    let mut points: Vec<Point> = vec![];
    let pairs = candidate_pairs(bodies, params.margin);
    // A moving body that reaches a sleeper wakes it before anything is solved,
    // so the hit is not taken by an immovable body.
    for &(i, j) in &pairs {
        for (me, other) in [(i, j), (j, i)] {
            if bodies[me].asleep && bodies[other].live() && bodies[other].rest == 0 {
                bodies[me].asleep = false;
                bodies[me].rest = 0;
            }
        }
    }
    for (i, j) in pairs {
        let (a, b) = (&bodies[i], &bodies[j]);
        for (at, normal, dist) in manifold_points(a, b, params.margin) {
            let (ra, rb) = (at - a.pos, at - b.pos);
            let vn = (b.velocity_at(rb) - a.velocity_at(ra)).dot(normal);
            let mut target = if dist > 0.0 {
                -dist / dt
            } else {
                params.push_out * (-dist - params.slop).max(0.0) / dt
            };
            let e = a.restitution.max(b.restitution);
            if vn < -params.bounce_threshold {
                target = target.max(-e * vn);
            }
            points.push(Point {
                a: i,
                b: j,
                normal,
                tangents: tangents(normal),
                ra,
                rb,
                target,
                normal_mass: 0.0,
                tangent_mass: [0.0; 2],
                friction: (a.friction * b.friction).sqrt(),
                pre_vn: vn,
                sum_n: 0.0,
                sum_t: [0.0; 2],
            });
        }
    }
    for k in 0..points.len() {
        let p = &points[k];
        let nm = effective_mass(bodies, p, p.normal);
        let tm = [
            effective_mass(bodies, p, p.tangents[0]),
            effective_mass(bodies, p, p.tangents[1]),
        ];
        points[k].normal_mass = nm;
        points[k].tangent_mass = tm;
    }
    // 3. solve
    for _ in 0..params.iterations {
        for k in 0..points.len() {
            // friction first, bounded by what the normal has pushed so far
            for t in 0..2 {
                let p = &points[k];
                let (a, b) = (&bodies[p.a], &bodies[p.b]);
                let vt = (b.velocity_at(p.rb) - a.velocity_at(p.ra)).dot(p.tangents[t]);
                let limit = p.friction * p.sum_n;
                let new = (p.sum_t[t] - p.tangent_mass[t] * vt).clamp(-limit, limit);
                let delta = new - p.sum_t[t];
                let dir = p.tangents[t] * delta;
                points[k].sum_t[t] = new;
                apply(bodies, &points[k], dir);
            }
            let p = &points[k];
            let (a, b) = (&bodies[p.a], &bodies[p.b]);
            let vn = (b.velocity_at(p.rb) - a.velocity_at(p.ra)).dot(p.normal);
            let new = (p.sum_n + p.normal_mass * (p.target - vn)).max(0.0);
            let delta = new - p.sum_n;
            let dir = p.normal * delta;
            points[k].sum_n = new;
            apply(bodies, &points[k], dir);
        }
    }
    // 4. positions
    for b in bodies.iter_mut().filter(|b| b.live()) {
        lock_planar(b);
        b.pos += b.lin * dt;
        let spin = b.ang * dt;
        if spin != Vec3::ZERO {
            b.rot = (Rot3::from_scaled_axis(spin) * b.rot).normalize();
        }
    }
    // 5. rest, sleep and wake
    let mut touches: Vec<Touch> = vec![];
    for p in &points {
        if p.sum_n > 0.0 || p.pre_vn < 0.0 {
            match touches.last_mut() {
                Some(t) if t.a == p.a && t.b == p.b => t.impulse = t.impulse.max(p.sum_n),
                _ => touches.push(Touch {
                    a: p.a,
                    b: p.b,
                    impulse: p.sum_n,
                }),
            }
        }
    }
    for b in bodies.iter_mut().filter(|b| b.live()) {
        let size = b.shape.bound();
        let still = b.lin.length_squared() < params.sleep_speed * params.sleep_speed
            && (b.ang.length() * size).powi(2) < params.sleep_speed * params.sleep_speed;
        b.rest = if still { b.rest + 1 } else { 0 };
        if b.rest >= params.sleep_ticks {
            b.asleep = true;
            b.lin = Vec3::ZERO;
            b.ang = Vec3::ZERO;
        }
    }
    touches
}

fn lock_planar(b: &mut Body) {
    if b.planar {
        b.lin.z = 0.0;
        b.ang.x = 0.0;
        b.ang.y = 0.0;
    }
}

/// The body's rows as 32-bit words, for a state hash (every field that the
/// next step reads).
pub fn state_words(bodies: &[Body]) -> Vec<u32> {
    let mut out = Vec::with_capacity(bodies.len() * 16);
    for b in bodies {
        for f in [
            b.pos.x, b.pos.y, b.pos.z, b.rot.x, b.rot.y, b.rot.z, b.rot.w, b.lin.x, b.lin.y,
            b.lin.z, b.ang.x, b.ang.y, b.ang.z,
        ] {
            out.push(f.to_bits());
        }
        out.push(b.rest);
        out.push(b.asleep as u32);
    }
    out
}
