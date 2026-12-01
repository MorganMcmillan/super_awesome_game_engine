//! The `rigid` flecs module in a world: scripts make bodies, the native
//! system steps them, the generic state hash covers them, and a snapshot
//! restores them.

use flecs_ecs::prelude::*;
use sage_core::{StateHasher, TICK_DT};
use sage_ecs_py::Ecs;
use sage_rigid::ecs::RigidBody;
use sage_script::Script;

const SCRIPT: &str = r#"
import sage
from sage import component, world
from sage.rigid import RigidBody, RigidHit

Sim = world.phase("Sim", after=sage.OnUpdate)
play = world.module("play")
play.import_native("rigid", phase=Sim)

@component
class Hits:
    count: sage.u32 = 0

world.entity("counter", sid=5).set(Hits())

floor = RigidBody()
floor.py = -1.0
floor.shape = 1
floor.sx, floor.sy, floor.sz = 50.0, 1.0, 50.0
floor.friction = 0.5
world.entity("floor", sid=10).set(floor)

for i in range(4):
    b = RigidBody()
    b.px, b.py = i * 0.2, 2.0 + i * 1.5
    b.mass = 1.0
    b.shape = 0
    b.sx = 0.5
    b.friction = 0.5
    world.entity(f"ball{i}", sid=20 + i).set(b)

@play.observer(RigidHit)
def count(h: RigidHit):
    c = world.lookup(5)
    hits = c.get(Hits)
    hits.count += 1
"#;

struct Rig {
    world: World,
    ecs: Ecs,
    _script: Script,
}

fn rig() -> Rig {
    let world = World::new();
    let vocab = sage_rigid::ecs::Vocabulary::define(&world);
    let ecs = Ecs::new(&world, 1, "game").unwrap();
    vocab.install(&world, &ecs).unwrap();
    let script = ecs.load("rigid", SCRIPT).unwrap();
    Rig {
        world,
        ecs,
        _script: script,
    }
}

impl Rig {
    fn run(&self, ticks: usize) {
        for _ in 0..ticks {
            self.world.progress_time(TICK_DT);
        }
        assert_eq!(self.ecs.fault(), None);
    }
    fn hash(&self) -> u64 {
        let mut h = StateHasher::new();
        self.ecs.hash_into(&mut h);
        h.finish()
    }
    fn body(&self, sid: u64) -> RigidBody {
        let e = self.ecs.entity_of_sid(sid).unwrap();
        self.world.entity_from_id(e).get::<&RigidBody>(|b| *b)
    }
}

#[test]
fn the_module_drops_bodies_onto_a_floor_and_announces_hits() {
    let r = rig();
    r.run(300);
    for i in 0..4 {
        let b = r.body(20 + i);
        assert!(b.py > 0.0 && b.py < 3.5 + 1.0, "ball {i} at y {}", b.py);
    }
    assert!(
        (r.body(20).py - 0.5).abs() < 0.05,
        "ball 0 rests on the floor"
    );
    assert_eq!(r.body(10).py, -1.0, "the floor never moves");
    let counter = r.ecs.entity_of_sid(5).unwrap();
    let hits = r
        .ecs
        .field(counter, r.ecs.lookup_path("game.Hits"), "count")
        .unwrap();
    assert!(hits >= 4.0, "every ball hit something: {hits}");
}

#[test]
fn two_worlds_agree_and_a_snapshot_reproduces_the_future() {
    let (a, b) = (rig(), rig());
    a.run(200);
    b.run(200);
    assert_eq!(a.hash(), b.hash());

    let c = rig();
    c.run(80);
    let snap = c.ecs.snapshot();
    c.run(120);
    let end = c.hash();
    c.ecs.restore(&snap).unwrap();
    c.run(120);
    assert_eq!(
        c.hash(),
        end,
        "restoring a snapshot replays the same future"
    );
    assert_eq!(end, a.hash());
}

#[test]
fn a_different_start_gives_a_different_hash() {
    let (a, b) = (rig(), rig());
    a.run(50);
    let e = b.ecs.entity_of_sid(21).unwrap();
    b.world
        .entity_from_id(e)
        .get::<&mut RigidBody>(|r| r.px += 0.01);
    b.run(50);
    assert_ne!(a.hash(), b.hash());
}
