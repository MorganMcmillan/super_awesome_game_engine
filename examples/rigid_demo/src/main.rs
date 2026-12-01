//! Rigid bodies falling and stacking.
//!
//! ```text
//! rigid_demo render --out FILE [--ticks N]   a PNG after N ticks (CPU render)
//! rigid_demo stats  [--ticks N]              where everything ended up
//! ```

use parry3d::math::{Rot3, Vec3};
use sage_app::cli::{self, Args};
use sage_platform::game_window::render_frame;
use sage_rigid::view::{Camera, frame};
use sage_rigid::{Body, Params, Shape, state_words, step};

/// A floor, a pyramid of boxes and balls dropped on it. Fixed numbers only.
fn scene() -> (Vec<Body>, Vec<u32>) {
    let mut bodies = vec![Body::fixed(
        Vec3::new(0.0, -0.5, 0.0),
        Shape::Cuboid {
            half: [12.0, 0.5, 12.0],
        },
    )];
    let mut colors = vec![0x5a9a5aff];
    for (row, count) in [4, 3, 2, 1].into_iter().enumerate() {
        for i in 0..count {
            let x = (i as f32 - (count as f32 - 1.0) / 2.0) * 1.05;
            bodies.push(Body::dynamic(
                Vec3::new(x, 0.5 + row as f32 * 1.02, 0.0),
                Shape::Cuboid { half: [0.5; 3] },
                1.0,
            ));
            colors.push(0xc8783cff);
        }
    }
    for i in 0..5 {
        let f = i as f32;
        let mut b = Body::dynamic(
            Vec3::new(-3.0 + f * 1.3, 5.0 + f * 1.6, 1.5 - f * 0.3),
            Shape::Sphere { radius: 0.45 },
            0.8,
        );
        b.restitution = 0.4;
        b.rot = Rot3::from_rotation_y(f);
        bodies.push(b);
        colors.push([0xdc3c3cff, 0x3c78dcff, 0xe6c828ff, 0x8c3cb4ff, 0x3cb48cff][i]);
    }
    (bodies, colors)
}

fn run() -> Result<(), String> {
    let a = Args::from_env("render", &["--out", "--ticks"], &[])?;
    let (mut bodies, colors) = scene();
    let params = Params::default();
    for _ in 0..a.get("--ticks", 240u64)? {
        step(&mut bodies, &params);
    }
    match a.cmd.as_str() {
        "render" => {
            let out = a.value("--out").ok_or("render needs --out FILE")?;
            let cam = Camera {
                eye: Vec3::new(5.0, 4.5, 9.0),
                target: Vec3::new(0.0, 1.5, 0.0),
                fov_y: 0.8,
                size: [640.0, 360.0],
            };
            let img = render_frame(&frame(&bodies, &colors, &cam), &[], [1280, 720]);
            cli::write_file(out, img.to_png_bytes()?)?;
            println!("{out}");
        }
        "stats" => {
            for (i, b) in bodies.iter().enumerate().skip(1) {
                println!(
                    "{i}: {:.2} {:.2} {:.2} asleep={}",
                    b.pos.x, b.pos.y, b.pos.z, b.asleep
                );
            }
            let h = state_words(&bodies)
                .iter()
                .fold(0xcbf29ce484222325u64, |h, w| {
                    (h ^ *w as u64).wrapping_mul(0x100000001b3)
                });
            println!("hash={h:#018x}");
        }
        other => return Err(format!("unknown command '{other}' (render, stats)")),
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    cli::exit(run())
}
