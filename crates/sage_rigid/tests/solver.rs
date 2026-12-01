use parry3d::math::{Rot3, Vec3};
use sage_rigid::{Body, Params, Shape, state_words, step};

const FLOOR: Shape = Shape::Cuboid {
    half: [50.0, 1.0, 50.0],
};

fn floor() -> Body {
    Body::fixed(Vec3::new(0.0, -1.0, 0.0), FLOOR) // top face at y = 0
}

fn run(bodies: &mut [Body], ticks: usize) {
    let p = Params::default();
    for _ in 0..ticks {
        step(bodies, &p);
    }
}

#[test]
fn a_ball_dropped_on_a_floor_comes_to_rest_on_it() {
    let mut w = vec![
        floor(),
        Body::dynamic(Vec3::new(0.0, 3.0, 0.0), Shape::Sphere { radius: 0.5 }, 1.0),
    ];
    run(&mut w, 240);
    assert!((w[1].pos.y - 0.5).abs() < 0.03, "y = {}", w[1].pos.y);
    assert!(w[1].lin.length() < 0.05);
    assert!(w[1].asleep, "it should have gone to sleep");
    assert_eq!(w[0].pos, Vec3::new(0.0, -1.0, 0.0), "the floor never moves");
}

#[test]
fn a_bouncy_ball_bounces_and_a_dead_one_does_not() {
    let height = |e: f32| {
        let mut ball = Body::dynamic(Vec3::new(0.0, 4.0, 0.0), Shape::Sphere { radius: 0.5 }, 1.0);
        ball.restitution = e;
        let mut w = vec![floor(), ball];
        let p = Params::default();
        let (mut fell, mut peak) = (false, 0.0f32);
        for _ in 0..200 {
            step(&mut w, &p);
            if w[1].lin.y < 0.0 {
                fell = true;
            }
            if fell && w[1].lin.y > 0.0 {
                peak = peak.max(w[1].pos.y);
            }
        }
        peak
    };
    let bouncy = height(0.8);
    assert!(bouncy > 1.5, "bounced to {bouncy}");
    assert!(height(0.0) < 0.7, "a dead ball stays near the floor");
}

#[test]
fn a_box_on_a_slope_holds_with_friction_and_slides_without() {
    let tilt = Rot3::from_rotation_z(-0.3);
    let slope = |friction: f32| {
        let mut ramp = Body::fixed(
            Vec3::ZERO,
            Shape::Cuboid {
                half: [20.0, 1.0, 20.0],
            },
        );
        ramp.rot = tilt;
        ramp.friction = friction;
        let mut cube = Body::dynamic(
            Vec3::new(0.0, 1.6, 0.0),
            Shape::Cuboid {
                half: [0.5, 0.5, 0.5],
            },
            1.0,
        );
        cube.rot = tilt;
        cube.friction = friction;
        let mut w = vec![ramp, cube];
        run(&mut w, 120);
        w[1].pos.x
    };
    assert!(slope(1.0).abs() < 0.3, "grippy: {}", slope(1.0));
    assert!(slope(0.0) > 1.5, "slippery slid to {}", slope(0.0));
}

#[test]
fn a_tower_of_boxes_stands() {
    let mut w = vec![floor()];
    for i in 0..6 {
        w.push(Body::dynamic(
            Vec3::new(0.0, 0.5 + i as f32 * 1.0, 0.0),
            Shape::Cuboid { half: [0.5; 3] },
            1.0,
        ));
    }
    run(&mut w, 600);
    assert!(w[6].asleep, "the tower should settle and sleep");
    for (i, b) in w.iter().enumerate().skip(1) {
        assert!(
            b.pos.x.abs() < 0.1 && b.pos.z.abs() < 0.1,
            "box {i} drifted to {:?}",
            b.pos
        );
        assert!(
            (b.pos.y - (i as f32 - 0.5)).abs() < 0.1,
            "box {i} at y {}",
            b.pos.y
        );
    }
}

#[test]
fn a_sleeper_wakes_when_something_hits_it() {
    let mut w = vec![
        floor(),
        Body::dynamic(
            Vec3::new(0.0, 0.5, 0.0),
            Shape::Cuboid { half: [0.5; 3] },
            1.0,
        ),
        Body::dynamic(
            Vec3::new(10.0, 0.5, 0.0),
            Shape::Cuboid { half: [0.5; 3] },
            10.0,
        ),
    ];
    run(&mut w, 120);
    assert!(w[1].asleep && w[2].asleep);
    w[2].asleep = false;
    w[2].rest = 0;
    w[2].lin = Vec3::new(-14.0, 0.0, 0.0);
    let p = Params::default();
    let mut woke = false;
    for _ in 0..120 {
        step(&mut w, &p);
        woke |= !w[1].asleep;
    }
    assert!(woke, "the box never woke");
    assert!(w[1].pos.x < -0.3, "the box was not pushed: {}", w[1].pos.x);
}

#[test]
fn planar_bodies_stay_in_their_plane() {
    let mut ball = Body::dynamic(
        Vec3::new(-2.0, 3.0, 0.0),
        Shape::Sphere { radius: 0.5 },
        1.0,
    );
    ball.planar = true;
    ball.lin = Vec3::new(1.0, 0.0, 3.0);
    ball.ang = Vec3::new(2.0, 2.0, 1.0);
    let mut crate_ = Body::dynamic(
        Vec3::new(1.0, 0.6, 0.0),
        Shape::Cuboid { half: [0.5; 3] },
        1.0,
    );
    crate_.planar = true;
    let mut w = vec![floor(), ball, crate_];
    run(&mut w, 200);
    for b in &w[1..] {
        assert_eq!(b.pos.z, 0.0);
        assert!(b.ang.x == 0.0 && b.ang.y == 0.0);
    }
}

#[test]
fn a_fast_ball_does_not_tunnel_a_thick_floor() {
    let mut ball = Body::dynamic(Vec3::new(0.0, 5.0, 0.0), Shape::Sphere { radius: 0.5 }, 1.0);
    ball.lin = Vec3::new(0.0, -40.0, 0.0);
    let mut w = vec![floor(), ball];
    run(&mut w, 120);
    assert!(w[1].pos.y > 0.0, "fell through to {}", w[1].pos.y);
}

fn scene() -> Vec<Body> {
    let mut w = vec![floor()];
    for i in 0..12 {
        let f = i as f32;
        let shape = if i % 2 == 0 {
            Shape::Sphere { radius: 0.4 }
        } else {
            Shape::Cuboid {
                half: [0.4, 0.3, 0.5],
            }
        };
        let mut b = Body::dynamic(
            Vec3::new((f * 0.37).sin() * 2.0, 1.0 + f * 0.9, (f * 0.71).cos()),
            shape,
            1.0 + f * 0.1,
        );
        b.rot = Rot3::from_rotation_z(f * 0.3);
        b.restitution = 0.3;
        w.push(b);
    }
    w
}

#[test]
fn the_same_scene_gives_identical_bits_every_time_and_a_different_one_differs() {
    let (mut a, mut b) = (scene(), scene());
    run(&mut a, 400);
    run(&mut b, 400);
    assert_eq!(state_words(&a), state_words(&b));
    let mut c = scene();
    c[3].pos.x += 0.001;
    run(&mut c, 400);
    assert_ne!(state_words(&a), state_words(&c));
    // Copying the rows mid-run and continuing reproduces the rest of the run:
    // the solver keeps nothing between steps.
    let mut d = scene();
    run(&mut d, 150);
    let mut copy = d.clone();
    run(&mut d, 250);
    run(&mut copy, 250);
    assert_eq!(state_words(&d), state_words(&copy));
    assert_eq!(state_words(&d), state_words(&a));
}

mod view {
    use parry3d::math::Vec3;
    use sage_core::host::UiDraw;
    use sage_rigid::view::{Camera, frame};
    use sage_rigid::{Body, Shape};

    fn camera() -> Camera {
        Camera {
            eye: Vec3::new(0.0, 2.0, 8.0),
            target: Vec3::ZERO,
            fov_y: 1.0,
            size: [640.0, 360.0],
        }
    }

    #[test]
    fn the_point_looked_at_is_the_middle_of_the_frame_and_behind_is_nothing() {
        let c = camera();
        let (p, depth) = c.project(Vec3::ZERO).unwrap();
        assert!(
            (p[0] - 320.0).abs() < 0.01 && (p[1] - 180.0).abs() < 0.01,
            "{p:?}"
        );
        assert!(depth > 8.0);
        assert!(c.project(Vec3::new(0.0, 2.0, 20.0)).is_none());
        let (right, _) = c.project(Vec3::new(1.0, 0.0, 0.0)).unwrap();
        assert!(right[0] > 320.0, "world +x is to the right");
        let (up, _) = c.project(Vec3::new(0.0, 1.0, 0.0)).unwrap();
        assert!(up[1] < 180.0, "world +y is up (smaller y on screen)");
    }

    fn tris(f: &sage_core::host::UiFrame) -> Vec<[u8; 4]> {
        f.draws
            .iter()
            .filter_map(|d| match d {
                UiDraw::Triangle { colors, .. } => Some(colors[0]),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_box_shows_at_most_three_faces_a_sphere_is_a_mesh_and_near_is_drawn_last() {
        let cube = Body::fixed(Vec3::ZERO, Shape::Cuboid { half: [1.0; 3] });
        let f = frame(&[cube], &[0xff0000ff], &camera());
        let n = tris(&f).len();
        assert!(
            (2..=6).contains(&n),
            "{n} triangles from a box seen from one side"
        );

        let ball = Body::fixed(Vec3::ZERO, Shape::Sphere { radius: 1.0 });
        assert!(tris(&frame(&[ball], &[], &camera())).len() > 20);

        // A near red box in front of a far blue one: red triangles come last.
        let far = Body::fixed(Vec3::new(0.0, 0.0, -4.0), Shape::Cuboid { half: [1.0; 3] });
        let near = Body::fixed(Vec3::new(0.0, 0.0, 3.0), Shape::Cuboid { half: [1.0; 3] });
        let f = frame(&[far, near], &[0x0000ffff, 0xff0000ff], &camera());
        let t = tris(&f);
        assert!(
            t.last().unwrap()[0] > t.last().unwrap()[2],
            "the last is reddish"
        );
        assert!(t[0][2] > t[0][0], "the first is bluish");
    }

    #[test]
    fn a_floor_passing_under_the_camera_is_cut_at_the_near_plane_not_dropped() {
        let floor = Body::fixed(
            Vec3::new(0.0, -0.5, 0.0),
            Shape::Cuboid {
                half: [12.0, 0.5, 12.0],
            },
        );
        let cam = Camera {
            eye: Vec3::new(5.0, 4.5, 9.0),
            target: Vec3::new(0.0, 1.5, 0.0),
            ..camera()
        };
        let f = frame(&[floor], &[0x5a9a5aff], &cam);
        assert!(!tris(&f).is_empty(), "the floor's top face is visible");
        for d in &f.draws {
            if let UiDraw::Triangle { pts, .. } = d {
                assert!(pts.iter().flatten().all(|v| v.is_finite()));
            }
        }
    }
}
