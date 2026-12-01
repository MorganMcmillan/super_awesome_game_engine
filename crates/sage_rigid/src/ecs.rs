//! The solver as Flecs components and a native `rigid` flecs module.
//!
//! Everything the solver needs is in one component, [`RigidBody`], so a
//! world's hash, snapshot and saves already cover it (the binding hashes
//! native components registered with `register_native`). The module has one
//! system, `StepRigid`, that collects every `RigidBody` in StableId order,
//! steps the solver and writes the rows back. Hits are announced as
//! [`RigidHit`] events in canonical order.
//!
//! Usage (the same order as `sage_collision::ecs`):
//!
//! ```ignore
//! let vocab = Vocabulary::define(&world);
//! let ecs = Ecs::new(&world, seed, "game")?;
//! vocab.install(&world, &ecs)?;
//! // a script: play.import_native("rigid", phase=...)
//! ```

use std::ffi::CString;

use flecs_ecs::prelude::*;
use flecs_ecs::sys;
use parry3d::math::{Rot3, Vec3};
use sage_core::TICK_DT;
use sage_ecs_py::{Ecs, StableIdC};

use crate::{Body, Params, Shape, step};

/// A rigid body: where it is, how it moves, and what it is made of. Leave
/// `qw` and the other rotation fields at zero for "not rotated". `mass` 0 is
/// a body that never moves (inertia is worked out from the shape).
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
#[repr(C)]
#[flecs(meta)]
pub struct RigidBody {
    pub px: f32,
    pub py: f32,
    pub pz: f32,
    pub qx: f32,
    pub qy: f32,
    pub qz: f32,
    pub qw: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub wx: f32,
    pub wy: f32,
    pub wz: f32,
    pub mass: f32,
    /// 0 sphere (radius in `sx`), 1 box (half extents `sx`, `sy`, `sz`).
    pub shape: u32,
    pub sx: f32,
    pub sy: f32,
    pub sz: f32,
    pub restitution: f32,
    pub friction: f32,
    /// 1 keeps the body in the z = const plane (2D on the 3D solver).
    pub planar: u32,
    pub rest: u32,
    pub asleep: u32,
}

impl RigidBody {
    pub fn sphere(pos: [f32; 3], radius: f32, mass: f32) -> RigidBody {
        RigidBody {
            px: pos[0],
            py: pos[1],
            pz: pos[2],
            mass,
            shape: 0,
            sx: radius,
            friction: 0.5,
            ..RigidBody::default()
        }
    }

    pub fn cuboid(pos: [f32; 3], half: [f32; 3], mass: f32) -> RigidBody {
        RigidBody {
            shape: 1,
            sx: half[0],
            sy: half[1],
            sz: half[2],
            ..RigidBody::sphere(pos, 0.0, mass)
        }
    }

    fn solver_body(&self) -> Body {
        let shape = if self.shape == 0 {
            Shape::Sphere { radius: self.sx }
        } else {
            Shape::Cuboid {
                half: [self.sx, self.sy, self.sz],
            }
        };
        let pos = Vec3::new(self.px, self.py, self.pz);
        let mut b = if self.mass > 0.0 {
            Body::dynamic(pos, shape, self.mass)
        } else {
            Body::fixed(pos, shape)
        };
        let q = Rot3::from_xyzw(self.qx, self.qy, self.qz, self.qw);
        b.rot = if q.length_squared() > 1e-12 {
            q.normalize()
        } else {
            Rot3::IDENTITY
        };
        b.lin = Vec3::new(self.vx, self.vy, self.vz);
        b.ang = Vec3::new(self.wx, self.wy, self.wz);
        b.restitution = self.restitution;
        b.friction = self.friction;
        b.planar = self.planar != 0;
        b.rest = self.rest;
        b.asleep = self.asleep != 0;
        b
    }

    fn write(&mut self, b: &Body) {
        self.px = b.pos.x;
        self.py = b.pos.y;
        self.pz = b.pos.z;
        self.qx = b.rot.x;
        self.qy = b.rot.y;
        self.qz = b.rot.z;
        self.qw = b.rot.w;
        self.vx = b.lin.x;
        self.vy = b.lin.y;
        self.vz = b.lin.z;
        self.wx = b.ang.x;
        self.wy = b.ang.y;
        self.wz = b.ang.z;
        self.rest = b.rest;
        self.asleep = b.asleep as u32;
    }
}

/// The world's gravity, a singleton.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[repr(C)]
#[flecs(meta)]
pub struct Gravity {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Default for Gravity {
    fn default() -> Gravity {
        Gravity {
            x: 0.0,
            y: -9.81,
            z: 0.0,
        }
    }
}

/// Two bodies pressed together this tick. `a < b` are StableIds.
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
#[repr(C)]
#[flecs(meta)]
pub struct RigidHit {
    pub a: u64,
    pub b: u64,
    pub impulse: f32,
}

/// Hits weaker than this are resting contact, not worth announcing.
pub const HIT_IMPULSE: f32 = 0.2;

pub struct Vocabulary {
    ids: [u64; 3],
}

impl Vocabulary {
    pub fn define(world: &World) -> Vocabulary {
        Vocabulary {
            ids: [
                *world
                    .component_named::<RigidBody>("sage::rigid::RigidBody")
                    .id(),
                *world
                    .component_named::<Gravity>("sage::rigid::Gravity")
                    .id(),
                *world
                    .component_named::<RigidHit>("sage::rigid::RigidHit")
                    .id(),
            ],
        }
    }

    /// Registers the components, sets the gravity singleton and makes the
    /// `rigid` flecs module available to scripts.
    pub fn install(&self, world: &World, ecs: &Ecs) -> Result<(), String> {
        for id in self.ids {
            ecs.register_native(id)?;
        }
        world.set(Gravity::default());
        ecs.add_native_module("rigid", install_rigid);
        Ok(())
    }
}

/// One tick for every `RigidBody` in the world; returns nothing, announces
/// hits through `announcer`.
fn step_world(world: &WorldRef<'_>, announcer: u64) {
    let mut rows: Vec<(u64, u64, RigidBody)> = vec![];
    world
        .new_query::<(&StableIdC, &RigidBody)>()
        .each_entity(|e, (sid, body)| rows.push((sid.value, *e.id(), *body)));
    rows.sort_by_key(|r| r.0);
    let mut bodies: Vec<Body> = rows.iter().map(|r| r.2.solver_body()).collect();
    let g = world.get::<&Gravity>(|g| *g);
    let params = Params {
        dt: TICK_DT,
        gravity: Vec3::new(g.x, g.y, g.z),
        ..Params::default()
    };
    let touches = step(&mut bodies, &params);
    for (row, body) in rows.iter_mut().zip(&bodies) {
        row.2.write(body);
        world.entity_from_id(row.1).set(row.2);
    }
    let announcer = world.entity_from_id(announcer);
    for t in touches.iter().filter(|t| t.impulse >= HIT_IMPULSE) {
        announcer.emit(&RigidHit {
            a: rows[t.a].0,
            b: rows[t.b].0,
            impulse: t.impulse,
        });
    }
}

fn install_rigid(w: *mut sys::ecs_world_t, phase: u64, parent: u64) -> Result<u64, String> {
    let world = unsafe { WorldRef::from_ptr(w) };
    let named = |parent: u64, name: &str| {
        let name = CString::new(name).unwrap();
        let desc = sys::ecs_entity_desc_t {
            name: name.as_ptr(),
            parent,
            sep: c"".as_ptr(),
            ..Default::default()
        };
        unsafe { sys::ecs_entity_init(w, &desc) }
    };
    let module = named(parent, "rigid");
    unsafe { sys::ecs_add_id(w, module, sys::EcsModule) };
    let announcer = named(module, "Announcer");
    let prev = unsafe { sys::ecs_set_scope(w, module) };
    world
        .system_named::<(&StableIdC, &RigidBody)>("StepRigid")
        .kind(phase)
        .immediate(true)
        .run(move |mut it| {
            while it.next() {}
            step_world(&it.world(), announcer);
        });
    unsafe { sys::ecs_set_scope(w, prev) };
    Ok(module)
}
